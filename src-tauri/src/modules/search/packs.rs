//! Local JSON catalogs. Only the existing search_add command may register a
//! source. Installing a pack never enables a driver, a schedule or a request.
use super::*;

const BUILTIN: &str = "career-agent";
const BUNDLED_VERSION: &str = "1.0.0";
const MAX_INPUT: usize = 512 * 1024;
const MAX_PACKS: usize = 64;
const CANDIDATES: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../extensions/sources/career-agent/reference/offline-candidates.json"
));

#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Pack {
    schema_version: u32,
    id: String,
    name: String,
    version: String,
    sources: Vec<Item>,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
struct Item {
    name: String,
    url: String,
    #[serde(default)]
    category: String,
    #[serde(default, deserialize_with = "tags")]
    tags: String,
}

fn tags<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Tags {
        Words(String),
        Array(Vec<String>),
    }
    Ok(match Tags::deserialize(d)? {
        Tags::Words(s) => s,
        Tags::Array(a) => a.join(" "),
    })
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Installed {
    current: Pack,
    previous: Option<Pack>,
    enabled: bool,
    revision: String,
}

fn version(s: &str) -> Res<[u32; 3]> {
    let invalid = "版本请使用三段数字，如 1.0.0";
    let mut parts = s.split('.');
    let mut out = [0; 3];
    for n in &mut out {
        let part = parts.next().ok_or(invalid)?;
        if !part.bytes().all(|b| b.is_ascii_digit()) || (part.len() > 1 && part.starts_with('0')) {
            return Err(invalid.into());
        }
        *n = part.parse().map_err(|_| invalid)?;
    }
    if parts.next().is_some() {
        return Err(invalid.into());
    }
    Ok(out)
}

fn visible(s: &str) -> bool {
    !s.chars()
        .any(|c| c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
}

impl Pack {
    fn checked(&self) -> Res<Vec<Source>> {
        if self.schema_version != 1 {
            return Err("来源包仅支持 schemaVersion 1".into());
        }
        if !(1..=64).contains(&self.id.len())
            || !self.id.starts_with(|c: char| c.is_ascii_lowercase())
            || !self
                .id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._-".contains(&b))
        {
            return Err("包 ID 请用小写字母开头，可含数字、点、横线和下划线，最多 64 位".into());
        }
        version(&self.version)?;
        if self.name.trim().is_empty() || !visible(&self.name) || self.name.chars().count() > 80 {
            return Err("来源包名称应为 1 至 80 个可见字符".into());
        }
        if !(1..=500).contains(&self.sources.len()) {
            return Err("每包请提供 1 至 500 个公开入口".into());
        }
        let mut ids = HashSet::new();
        let mut rows = Vec::with_capacity(self.sources.len());
        for (index, item) in self.sources.iter().enumerate() {
            let line = index + 1;
            if ![&item.name, &item.url, &item.category, &item.tags]
                .iter()
                .all(|s| visible(s))
            {
                return Err(format!("第 {line} 项含控制字符"));
            }
            let category = match item.category.trim() {
                "" => "企业",
                "科技型中小企业" => "科技中小企业",
                other => other,
            };
            let row = Source::make(&json!({
                "name":item.name, "url":item.url, "category":category, "tags":item.tags
            }))
            .map_err(|e| format!("第 {line} 项，{e}"))?;
            if !ids.insert(row.id.clone()) {
                return Err(format!("第 {line} 项网址与包内其他入口重复"));
            }
            rows.push(row);
        }
        Ok(rows)
    }
}

fn bundled() -> Res<Pack> {
    #[derive(Deserialize)]
    struct Catalog {
        candidates: Vec<Candidate>,
    }
    #[derive(Deserialize)]
    struct Candidate {
        name: String,
        url: String,
        adapter: String,
        state: String,
    }
    let raw: Catalog = serde_json::from_str(CANDIDATES).map_err(|_| "内置候选目录格式无效")?;
    let mut items = Vec::new();
    for candidate in raw.candidates {
        if candidate.state != "candidate" {
            return Err("内置候选状态异常".into());
        }
        // These are literal name/path clues, not claims about ownership or SME status.
        let mut labels = vec![match candidate.adapter.as_str() {
            "beisen" => "北森",
            "feishu" => "飞书",
            _ => return Err("内置候选类型无效".into()),
        }];
        if candidate.url.contains("/campus") {
            labels.push("校招");
        }
        for word in [
            "机器人",
            "科技",
            "汽车",
            "通信",
            "微电子",
            "半导体",
            "医疗",
            "研究院",
            "智能",
        ] {
            if candidate.name.contains(word) {
                labels.push(word);
            }
        }
        items.push(Item {
            name: candidate.name,
            url: candidate.url,
            category: "企业".into(),
            tags: labels.join(" "),
        });
    }
    Ok(Pack {
        schema_version: 1,
        id: BUILTIN.into(),
        name: "Career-Agent · 企业招聘入口".into(),
        version: BUNDLED_VERSION.into(),
        sources: items,
    })
}

fn input(v: &Value) -> Res<Pack> {
    if v.get("pack").is_none() && v["id"] == BUILTIN {
        return bundled();
    }
    let raw = v.get("pack").ok_or("请提供 JSON 来源包")?;
    let owned;
    let text = if let Some(text) = raw.as_str() {
        text.trim_start_matches('\u{feff}')
    } else {
        owned = raw.to_string();
        &owned
    };
    if text.len() > MAX_INPUT {
        return Err("来源包不能超过 512 KiB".into());
    }
    let pack: Pack = serde_json::from_str(text).map_err(|e| {
        format!(
            "来源包格式错误，请对照示例核对字段及类型（第 {} 行，第 {} 列）",
            e.line(),
            e.column()
        )
    })?;
    if pack.id == BUILTIN
        || v.get("id")
            .is_some_and(|id| id.as_str() != Some(pack.id.as_str()))
    {
        return Err("包 ID 与目标不符或占用了内置标识".into());
    }
    Ok(pack)
}

pub(super) fn init(tx: &Records) -> Res<()> {
    tx.db
        .execute_batch(
            "CREATE TABLE IF NOT EXISTS search_packs_v1(id TEXT PRIMARY KEY, data BLOB NOT NULL)",
        )
        .map_err(sql)
}

fn installed(tx: &Records) -> Res<Vec<Installed>> {
    let mut stmt = tx
        .db
        .prepare("SELECT id,data FROM search_packs_v1 ORDER BY rowid")
        .map_err(sql)?;
    let mut rows = stmt.query([]).map_err(sql)?;
    let mut packs = Vec::new();
    while let Some(row) = rows.next().map_err(sql)? {
        let id: String = row.get(0).map_err(sql)?;
        let bytes: Vec<u8> = row.get(1).map_err(sql)?;
        let p: Installed = tx.read(&format!("search:pack:{id}"), &bytes)?;
        if hash(p.current.id.as_bytes()) != id
            || p.previous
                .as_ref()
                .is_some_and(|old| old.id != p.current.id)
        {
            return Err("来源包标识与存档不符".into());
        }
        packs.push(p);
    }
    Ok(packs)
}

fn save(tx: &Records, p: &Installed) -> Res<()> {
    let id = hash(p.current.id.as_bytes());
    let blob = tx.seal(&format!("search:pack:{id}"), p)?;
    tx.db.execute(
        "INSERT INTO search_packs_v1(id,data) VALUES(?,?) ON CONFLICT(id) DO UPDATE SET data=excluded.data",
        params![id, blob],
    ).map_err(sql)?;
    Ok(())
}

fn summary(p: &Pack, saved: Option<&Installed>) -> Value {
    json!({
        "id":p.id, "name":p.name, "version":p.version, "count":p.sources.len(),
        "builtin":p.id==BUILTIN, "installed":saved.is_some(), "enabled":saved.is_some_and(|s| s.enabled),
        "revision":saved.map(|s| &s.revision), "previousVersion":saved.and_then(|s| s.previous.as_ref()).map(|s| &s.version),
        "currentVersion":saved.map(|s| &s.current.version),
        "bundledVersion":(p.id==BUILTIN).then_some(BUNDLED_VERSION),
    })
}

fn entries(tx: &Records, rows: Vec<Source>) -> Res<Vec<Value>> {
    let known: HashSet<_> = sources(tx)?.into_iter().map(|s| s.id).collect();
    let index = lifecycle::Index::read(tx)?;
    Ok(rows.into_iter().map(|s| json!({
        "id":s.id,"name":s.name,"category":s.category,"tags":s.tags,"url":s.url,
        "adapter":s.adapter,"known":known.contains(&s.id),"state":"candidate","verified":false,
        "blocked":index.blocked(&s.name, &s.url)
    })).collect())
}

fn list(tx: &Records, packs: &[Installed], id: &str) -> Res<Value> {
    let available = bundled()?;
    let builtin = packs.iter().find(|s| s.current.id == BUILTIN);
    let mut catalog = vec![summary(builtin.map_or(&available, |s| &s.current), builtin)];
    catalog.extend(
        packs
            .iter()
            .filter(|s| s.current.id != BUILTIN)
            .map(|s| summary(&s.current, Some(s))),
    );
    let selected = packs.iter().find(|s| s.current.id == id);
    if selected.is_none() && id != BUILTIN {
        return Err("来源包已移除，请刷新目录".into());
    }
    let p = selected.map_or(&available, |s| &s.current);
    Ok(json!({"packs":catalog,"id":id,"items":entries(tx,p.checked()?)?}))
}

fn check_revision(p: &Installed, v: &Value) -> Res<()> {
    if get(v, "revision")? != p.revision {
        return Err("来源包已变更，请刷新后重新选择".into());
    }
    Ok(())
}

// Resolve only the exact IDs selected in the reviewed revision. Return plain
// registration fields, never status, driver configuration or executable data.
fn select(tx: &Records, p: &Installed, v: &Value) -> Res<Value> {
    if !p.enabled {
        return Err("来源包已停用".into());
    }
    let ids: Vec<String> = load(v, "ids")?;
    if !(1..=100).contains(&ids.len()) {
        return Err("每批请选择 1 至 100 个入口".into());
    }
    let count = ids.len();
    let mut wanted: HashSet<_> = ids.into_iter().collect();
    let known: HashSet<_> = sources(tx)?.into_iter().map(|s| s.id).collect();
    let index = lifecycle::Index::read(tx)?;
    let mut items = Vec::new();
    for s in p.current.checked()? {
        if wanted.remove(&s.id) && !known.contains(&s.id) {
            if index.blocked(&s.name, &s.url) {
                return Err("选中企业已暂停或退出，请刷新目录后核对".into());
            }
            items.push(json!({"name":s.name, "category":s.category, "tags":s.tags, "url":s.url}));
        }
    }
    if items.len() != count {
        return Err("选择含重复、已登记或不属于此包的入口，请刷新后重新勾选".into());
    }
    Ok(json!({"items":items}))
}

pub(super) fn handle(tx: &Records, v: &Value) -> Res<Value> {
    if get(v, "op")? != "search_packs" {
        return Err("来源包命令无效".into());
    }
    let action = get(v, "action")?;
    let mut all = installed(tx)?;
    match action {
        "list" => list(tx, &all, v["id"].as_str().unwrap_or(BUILTIN)),
        "preview" | "install" | "update" => {
            let pack = input(v)?;
            let rows = pack.checked()?;
            let existing = all.iter_mut().find(|p| p.current.id == pack.id);
            if action == "preview" {
                return Ok(
                    json!({"pack":summary(&pack,existing.as_deref()),"items":entries(tx,rows)?}),
                );
            }
            let id = pack.id.clone();
            match (action, existing) {
                ("install", None) => {
                    if all.len() >= MAX_PACKS {
                        return Err("最多安装 64 个来源包".into());
                    }
                    let p = Installed {
                        current: pack,
                        previous: None,
                        enabled: true,
                        revision: uid(),
                    };
                    save(tx, &p)?;
                    all.push(p);
                }
                ("update", Some(p)) => {
                    check_revision(p, v)?;
                    if version(&pack.version)? <= version(&p.current.version)? {
                        return Err("更新需使用更高版本号，恢复旧版请用回滚".into());
                    }
                    p.previous = Some(std::mem::replace(&mut p.current, pack));
                    p.revision = uid();
                    save(tx, p)?;
                }
                _ => return Err("安装状态已变化，请核对包 ID 后重新预览".into()),
            }
            list(tx, &all, &id)
        }
        "select" | "disable" | "enable" | "rollback" | "remove" => {
            let id = get(v, "id")?;
            let index = all
                .iter()
                .position(|p| p.current.id == id)
                .ok_or("来源包未安装")?;
            let p = &mut all[index];
            check_revision(p, v)?;
            match action {
                "select" => return select(tx, p, v),
                "remove" => {
                    tx.db
                        .execute(
                            "DELETE FROM search_packs_v1 WHERE id=?",
                            [hash(id.as_bytes())],
                        )
                        .map_err(sql)?;
                    all.remove(index);
                    return list(tx, &all, BUILTIN);
                }
                "rollback" => p.current = p.previous.take().ok_or("没有可回滚的上个版本")?,
                "disable" | "enable" => p.enabled = action == "enable",
                _ => unreachable!(),
            }
            p.revision = uid();
            save(tx, p)?;
            list(tx, &all, id)
        }
        _ => Err("未知来源包操作".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::Vault;

    fn example() -> Value {
        serde_json::from_str(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../extensions/source-packs/example.json"
        )))
        .unwrap()
    }

    fn request(tx: &Records, mut v: Value) -> Res<Value> {
        v["op"] = json!("search_packs");
        handle(tx, &v)
    }

    #[test]
    fn bundled_catalog_and_selected_rows_never_register_or_start_sources() {
        let dir = tempfile::tempdir().unwrap();
        let mut vault = Vault::open(dir.path()).unwrap();
        vault
            .records(|tx| {
                super::super::init(tx)?;
                let before = json!(sources(tx)?);
                let initial = request(tx, json!({"action":"list"}))?;
                assert_eq!(initial["packs"][0]["installed"], false);
                let rows = initial["items"].as_array().unwrap();
                assert_eq!(rows.len(), 147);
                assert!(rows
                    .iter()
                    .all(|r| r["verified"] == false && r["state"] == "candidate"));
                let installed = request(tx, json!({"action":"install","id":BUILTIN}))?;
                let row = rows.iter().find(|s| s["known"] == false).unwrap();
                let mut select = json!({"action":"select","id":BUILTIN,
                "revision":installed["packs"][0]["revision"],"ids":[row["id"]]});
                let out = request(tx, select.clone())?;
                assert_eq!(out["items"][0]["url"], row["url"]);
                assert_eq!(out["items"][0].as_object().unwrap().len(), 4);
                select["ids"] = json!([row["id"], row["id"]]);
                assert!(request(tx, select.clone()).is_err());
                select["ids"] = json!(["not-in-pack"]);
                assert!(request(tx, select).is_err());
                assert_eq!(before, json!(sources(tx)?));
                Ok(())
            })
            .unwrap();
    }

    #[test]
    fn local_json_rejects_code_bad_links_duplicate_urls_and_impersonation() {
        let p = example();
        let rows = input(&json!({"pack":p.to_string()}))
            .unwrap()
            .checked()
            .unwrap();
        assert_eq!(
            rows.iter().map(|s| s.category.as_str()).collect::<Vec<_>>(),
            ["企业", "国资委", "央国企", "科技中小企业"]
        );
        assert_eq!(rows[0].tags, "机器人 校园招聘");
        for field in ["script", "enabled", "adapter", "verified"] {
            let mut bad = p.clone();
            bad["sources"][0][field] = json!(true);
            assert!(input(&json!({"pack":bad})).is_err());
        }
        for url in [
            "file:///sample",
            "https://example.org/jobs?token=sample",
            "https://example.org/careers/",
            "https://example.org/#app",
        ] {
            let mut bad = p.clone();
            bad["sources"][1]["url"] = json!(url);
            assert!(input(&json!({"pack":bad})).unwrap().checked().is_err());
        }
        let mut bad = p;
        bad["id"] = json!(BUILTIN);
        assert!(input(&json!({"pack":bad})).is_err());
    }

    #[test]
    fn local_update_preserves_disabled_state_and_rollback_survives_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let mut vault = Vault::open(dir.path()).unwrap();
        let mut p = example();
        let id = p["id"].clone();
        let rev = vault
            .records(|tx| {
                super::super::init(tx)?;
                let preview = request(tx, json!({"action":"preview","pack":p}))?;
                assert_eq!(preview["pack"]["installed"], false);
                assert!(installed(tx)?.is_empty());
                let first = request(tx, json!({"action":"install","pack":p}))?;
                let stale = &first["packs"][1]["revision"];
                let disabled = request(tx, json!({"action":"disable","id":id,"revision":stale}))?;
                let current = &disabled["packs"][1]["revision"];
                assert!(request(tx, json!({"action":"enable","id":id,"revision":stale})).is_err());
                assert!(
                    request(tx, json!({"action":"update","revision":current,"pack":p})).is_err()
                );
                p["version"] = json!("1.1.0");
                p["sources"][0]["name"] = json!("示例新名称");
                let next = request(tx, json!({"action":"update","revision":current,"pack":p}))?;
                assert_eq!(next["packs"][1]["previousVersion"], "1.0.0");
                assert_eq!(next["packs"][1]["enabled"], false);
                assert_eq!(next["items"][0]["name"], "示例新名称");
                let rev = &next["packs"][1]["revision"];
                assert!(request(
                    tx,
                    json!({"action":"select","id":id,"revision":rev,
                "ids":[next["items"][0]["id"]]})
                )
                .is_err());
                Ok(rev.clone())
            })
            .unwrap();
        drop(vault);
        let mut vault = Vault::open(dir.path()).unwrap();
        vault
            .records(|tx| {
                let restored = request(tx, json!({"action":"rollback","id":id,"revision":rev}))?;
                let pack = &restored["packs"][1];
                assert_eq!(pack["enabled"], false);
                assert_eq!(pack["version"], "1.0.0");
                assert_eq!(restored["items"][0]["name"], "示例企业");
                assert!(pack["previousVersion"].is_null());
                let active = request(
                    tx,
                    json!({"action":"enable","id":id,"revision":pack["revision"]}),
                )?;
                assert_eq!(active["packs"][1]["enabled"], true);
                request(
                    tx,
                    json!({"action":"remove","id":id,"revision":active["packs"][1]["revision"]}),
                )?;
                assert!(installed(tx)?.is_empty());
                Ok(())
            })
            .unwrap();
    }
}
