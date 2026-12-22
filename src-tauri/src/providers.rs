//! Saved local connections. The workspace stores public metadata only.
//! A key belongs to one stable profile id, never to a host, model id or default slot.
use crate::{domain::*, model, vault::Blobs};
use serde_json::Value;

const CODEX: &str = "codex";
const LEGACY: &str = "legacy";
const LIMIT: usize = 12;
const MISSING: &str = "未找到此模型配置，请刷新后重新选择";

fn canonical(mut p: Provider) -> Provider {
    if p.kind == CODEX {
        p.id = CODEX.into();
        p.name = "Codex".into();
        p.web_search = true;
        p.base.clear();
    } else if p.kind == "compatible" && p.id.is_empty() {
        // Existing 0.1.1 databases have no profile id. Keep the key in place.
        p.id = LEGACY.into();
    }
    p
}

pub fn list(s: &Workspace) -> Vec<Provider> {
    let mut choices: Vec<_> = std::iter::once(&s.provider)
        .chain(&s.profiles)
        .cloned()
        .map(canonical)
        .collect();
    if !choices.iter().any(|p| p.kind == CODEX) {
        choices.push(Workspace::default().provider);
    }
    choices.sort_by_key(|p| p.kind != CODEX);
    choices
}

pub fn pick(s: &Workspace, profile: &str) -> Res<Provider> {
    let p = if profile.is_empty() {
        canonical(s.provider.clone())
    } else {
        list(s)
            .into_iter()
            .find(|p| p.id == profile)
            .ok_or(MISSING)?
    };
    model::validate(&p)?;
    Ok(p)
}

pub fn preferred(s: &Workspace) -> String {
    list(s)
        .into_iter()
        .find(|p| p.id == s.search_profile && p.web_search)
        .map(|p| p.id)
        .unwrap_or_else(|| CODEX.into())
}

pub fn secret_name(p: &Provider) -> String {
    if p.kind == "compatible" && (p.id == LEGACY || p.id.is_empty()) {
        "provider".into()
    } else {
        format!("provider:{}", p.id)
    }
}

fn require_profile(v: &Value) -> Res<&str> {
    let id = get(v, "profile")?;
    if id.is_empty() {
        return Err(MISSING.into());
    }
    Ok(id)
}

fn store_choices(s: &mut Workspace, mut choices: Vec<Provider>, default: &str) -> Res<()> {
    let index = choices
        .iter()
        .position(|p| p.id == default)
        .ok_or(MISSING)?;
    s.provider = choices.remove(index);
    s.profiles = choices;
    if !s.search_profile.is_empty() && preferred(s) != s.search_profile {
        s.search_profile.clear();
    }
    Ok(())
}

pub fn set_status(s: &mut Workspace, id: &str, message: &str) -> Res<()> {
    let mut choices = list(s);
    let p = choices.iter_mut().find(|p| p.id == id).ok_or(MISSING)?;
    p.status = message.to_owned();
    p.last = now();
    let default = canonical(s.provider.clone()).id;
    store_choices(s, choices, &default)
}

pub fn update(s: &mut Workspace, b: &mut Blobs, v: &Value) -> Res<String> {
    let mut choices = list(s);
    let mut default = canonical(s.provider.clone()).id;
    let (id, action, detail) = match get(v, "op")? {
        "provider_default" => {
            let selected = require_profile(v)?;
            default = pick(s, selected)?.id;
            (
                default.clone(),
                "更改默认模型",
                "用于岗位评估和简历改稿，搜岗首选保持不变",
            )
        }
        "search_provider" => {
            let selected = pick(s, require_profile(v)?)?;
            if !selected.web_search {
                return Err("该模型未启用联网搜索，无法设为搜岗首选".into());
            }
            s.search_profile = selected.id.clone();
            (
                selected.id,
                "更改搜岗首选",
                "只影响后续搜岗选择，未发送请求",
            )
        }
        "remove_provider" => {
            let id = require_profile(v)?;
            if id == CODEX {
                return Err("内置 Codex 无法移除".into());
            }
            if id == default {
                return Err("请先选择其他默认模型".into());
            }
            let pos = choices.iter().position(|p| p.id == id).ok_or(MISSING)?;
            let removed = choices.remove(pos);
            b.push((format!("secret:{}", secret_name(&removed)), Vec::new()));
            (removed.id, "移除模型配置", "已清除该配置的本机密钥")
        }
        "provider" => {
            let mut p: Provider = load(v, "provider")?;
            let legacy_request =
                v["provider"].get("id").is_none() && v.get("make_default").is_none();
            let set_default = match v.get("make_default") {
                None => legacy_request,
                Some(flag) => flag.as_bool().ok_or("默认模型选项无效")?,
            };
            let key = match v.get("key") {
                Some(value) => value.as_str().ok_or("密钥格式不正确")?,
                None => "",
            };
            if key.len() > 4096 || !key.bytes().all(|v| v.is_ascii_graphic()) {
                return Err("密钥格式不正确，不能包含空格或控制字符".into());
            }
            if p.name
                .chars()
                .chain(p.model.chars())
                .chain(p.base.chars())
                .any(char::is_control)
            {
                return Err("名称、地址和模型 ID 不能含控制字符".into());
            }
            p.model = p.model.trim().to_owned();
            p.name = p.name.trim().to_owned();
            p.base = p.base.trim().to_owned();
            p.status.clear();
            p.last.clear();
            if p.kind == CODEX {
                if !key.is_empty() || (!p.id.is_empty() && p.id != CODEX) {
                    return Err("本机 Codex 使用已有登录，不能绑定其他模型的配置或密钥".into());
                }
                p = canonical(p);
            } else if legacy_request && s.provider.kind == "compatible" {
                p.id = default.clone();
            }
            model::validate(&p)?;
            let index = if p.id.is_empty() {
                if choices.len() >= LIMIT {
                    return Err(format!("最多保存 {LIMIT} 项模型配置，请先移除不用的配置"));
                }
                p.id = uid();
                None
            } else {
                Some(
                    choices
                        .iter()
                        .position(|old| old.id == p.id && old.kind == p.kind)
                        .ok_or(MISSING)?,
                )
            };
            if p.kind == "compatible" {
                let clear = match v.get("clear") {
                    None => false,
                    Some(flag) => flag.as_bool().ok_or("清除密钥选项无效")?,
                };
                if clear && !key.is_empty() {
                    return Err("请分别操作设置密钥和清除密钥".into());
                }
                if clear || !key.is_empty() || index.is_some_and(|i| choices[i].base != p.base) {
                    b.push((
                        format!("secret:{}", secret_name(&p)),
                        key.as_bytes().to_vec(),
                    ));
                }
            }
            let id = p.id.clone();
            if let Some(i) = index {
                choices[i] = p
            } else {
                choices.push(p)
            }
            if set_default {
                default = id.clone()
            }
            (id, "更新模型接入", "仅保存本机配置，各模型密钥独立")
        }
        _ => return Err("未知模型配置操作".into()),
    };
    store_choices(s, choices, &default)?;
    s.event("", action, detail, "");
    Ok(id)
}

#[cfg(test)]
#[path = "provider_tests.rs"]
mod tests;
