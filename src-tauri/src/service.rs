use crate::{
    core::resources::{self, Lane},
    documents,
    domain::*,
    feeds, mailbox, model, providers,
    task::{Signal, Task},
    vault::*,
};
use argon2::{
    password_hash::{rand_core::OsRng, SaltString},
    Argon2, PasswordHash, PasswordHasher, PasswordVerifier,
};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use serde_json::{json, Value};
use std::{
    fs::OpenOptions,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};

use rfd::{FileDialog, MessageButtons, MessageDialog, MessageDialogResult};

#[path = "modules/search/mod.rs"]
mod search;
pub use search::daily::{migrate as migrate_daily, run as run_daily};
#[cfg(test)]
#[path = "core/session_tests.rs"]
mod session_tests;
#[path = "workers.rs"]
mod workers;
pub struct Host {
    inner: Arc<Mutex<Shared>>,
    pub folder: PathBuf,
}
struct Shared {
    search: search::Runtime,
    observation: crate::core::observation::Session,
    preview: Option<(std::time::Instant, Value)>,
    session: Arc<()>,
    mail_request: Arc<()>,
    worker: Option<Arc<Signal>>,
    dsh_called: Option<(String, Instant)>,
    vault: Vault,
    mcp: crate::mcp::Hub,
    task: Option<Task>,
    locked: bool,
    failures: u32,
    retry: Option<Instant>,
}
impl Host {
    pub fn open(path: &Path) -> Res<Self> {
        let mut vault = Vault::open(path)?;
        // Refresh derived eligibility for unsent discoveries after rule updates.
        // No attachment, approval, application or persisted history is edited on open.
        let s = &mut vault.state;
        for j in s.jobs.iter_mut().filter(|j| {
            j.origin.starts_with("广撒网")
                && !j.archived
                && j.approval.is_empty()
                && j.pending.is_empty()
                && j.confirmed.is_empty()
        }) {
            j.refresh(&s.rules);
        }
        let locked = !vault.secret("pin")?.is_empty();
        Ok(Host {
            inner: Arc::new(Mutex::new(Shared {
                search: Default::default(),
                observation: Default::default(),
                preview: None,
                session: Arc::new(()),
                mail_request: Arc::new(()),
                worker: None,
                dsh_called: None,
                vault,
                mcp: Default::default(),
                task: None,
                locked,
                failures: 0,
                retry: None,
            })),
            folder: path.to_owned(),
        })
    }
    fn any(&self) -> Res<MutexGuard<'_, Shared>> {
        self.inner
            .lock()
            .map_err(|_| "资料已保护，请重启工作台".into())
    }
    fn access(&self) -> Res<MutexGuard<'_, Shared>> {
        let g = self.any()?;
        if g.locked {
            Err("工作台已锁定".into())
        } else {
            Ok(g)
        }
    }
    fn edit<T>(&self, f: impl FnOnce(&mut Workspace, &mut Blobs) -> Res<T>) -> Res<T> {
        self.access()?.vault.change(f)
    }
    fn same_session(&self, session: &Arc<()>) -> Res<MutexGuard<'_, Shared>> {
        let g = self.access()?;
        if !Arc::ptr_eq(session, &g.session) {
            return Err("工作台已重新锁定或恢复，请重新核对".into());
        }
        Ok(g)
    }
    fn mail_result(&self, session: &Arc<()>, request: &Arc<()>) -> Res<MutexGuard<'_, Shared>> {
        let g = self.same_session(session)?;
        if !Arc::ptr_eq(request, &g.mail_request) {
            return Err("收件请求已失效，请重新同步".into());
        }
        Ok(g)
    }
    // These commands may launch a local worker. It must run without the
    // shared lock. Both the unlocked session and the basis must still match.
    fn prepare_edit<T>(&self, f: impl FnOnce(&mut Workspace, &mut Blobs) -> Res<T>) -> Res<T> {
        let (session, mut state) = {
            let g = self.access()?;
            (g.session.clone(), g.vault.state.clone())
        };
        let mut blobs = Vec::new();
        let result = f(&mut state, &mut blobs)?;
        let mut g = self.access()?;
        if !Arc::ptr_eq(&session, &g.session) {
            return Err("工作台已重新锁定或恢复，未保存此次修改".into());
        }
        g.vault.commit(state, blobs)?;
        Ok(result)
    }
    fn read_document(&self, id: &str, style: bool) -> Res<Value> {
        let (session, kind, bytes) = {
            let g = self.access()?;
            (
                g.session.clone(),
                g.vault.state.doc(id)?.kind.clone(),
                g.vault.bytes(id)?,
            )
        };
        let result = match (style, kind.as_str()) {
            (true, "docx") => json!(documents::sample_style(&bytes)?),
            (true, _) => return Err("请选择 Word 文档".into()),
            (false, "docx") => json!({"kind":"docx","text":documents::docx_text(&bytes)?}),
            _ => json!({"kind":"pdf","data":B64.encode(bytes)}),
        };
        if !Arc::ptr_eq(&session, &self.access()?.session) {
            return Err("本次预览已失效，请重新打开".into());
        }
        Ok(result)
    }
    pub(crate) fn mcp_call(&self, req: &Value) -> Res<Value> {
        let mut g = self.access()?;
        let Shared { mcp, vault, .. } = &mut *g;
        mcp.relay(vault, req)
    }
    pub fn mcp_available(&self, on: bool) {
        if let Ok(mut g) = self.any() {
            g.mcp.available = on;
        }
    }
    pub fn snapshot(&self) -> Res<Value> {
        let mut g = self.any()?;
        if g.locked {
            return Ok(json!({"locked":true}));
        }
        let session = g.session.clone();
        let view = g.vault.state.clone();
        let exits = g.vault.records(|tx| search::formal_exits(tx, &view.jobs));
        let v = &g.vault;
        let s = &view;
        let mut out = serde_json::to_value(s).map_err(|_| "读取资料失败")?;
        out["scheduling"] = crate::queue::overview(s);
        out["scheduling"]["codex"] = json!(g.worker.is_some());
        out["lab"] = crate::lab::overview(s);
        if let Some(obj) = out.as_object_mut() {
            obj.remove("queue");
        }
        out["research"] =
            serde_json::to_value(crate::research::overview(s)).map_err(|_| "无法整理企业资料")?;
        out["locked"] = json!(false);
        out["mcp"] = g.mcp.snapshot();
        if let Some(t) = g.task.as_ref().filter(|t| t.active()) {
            out["task"] = t.info();
        }
        out["has_pin"] = json!(!v.secret("pin")?.is_empty());
        out["has_mail"] = json!(!v.secret("mail")?.is_empty());
        let mut all = Vec::new();
        let default = providers::pick(s, "")?;
        for p in providers::list(s) {
            let mut entry = json!(&p);
            entry["has_key"] =
                json!(p.kind == "compatible" && !v.secret(&providers::secret_name(&p))?.is_empty());
            if p.id == default.id {
                out["provider"] = entry.clone();
            }
            all.push(entry);
        }
        if let Some(obj) = out.as_object_mut() {
            obj.remove("profiles");
        }
        out["providers"] = json!(all);
        out["has_key"] = out["provider"]["has_key"].clone();
        out["search_profile"] = json!(providers::preferred(s));
        out["folder"] = json!(self.folder.to_string_lossy());
        out["db_version"] = json!(rusqlite::version());
        drop(g);
        out["learned"] = crate::learning::overview_with_exits(s, exits.as_ref().ok());
        let routes = s.simulate(out["has_mail"] == true);
        for (i, j) in s.jobs.iter().enumerate() {
            let dest = &mut out["jobs"][i];
            dest["risk"] = crate::risk::overview(s, j);
            dest["projection"] = json!(routes[i]);
            dest["sig"] = json!(s.signature(&j.id).unwrap_or_default());
            dest["blockers"] = json!(s.blockers(j));
            dest["approved"] = json!(s.can_dispatch(&j.id));
        }
        let current = self.any()?;
        if current.locked || !Arc::ptr_eq(&session, &current.session) {
            return Ok(json!({"locked":true}));
        }
        Ok(out)
    }
}
fn check_pin(g: &mut Shared, attempt: &str) -> Res<()> {
    if g.retry.is_some_and(|t| Instant::now() < t) {
        return Err("解锁次数过多，请稍后再试".into());
    }
    let code = g.vault.secret("pin")?;
    if !code.is_empty() {
        let hash = PasswordHash::new(&code).map_err(|_| "锁定信息不可用")?;
        if Argon2::default()
            .verify_password(attempt.as_bytes(), &hash)
            .is_err()
        {
            g.failures += 1;
            if g.failures >= 5 {
                g.retry = Some(Instant::now() + Duration::from_secs(30));
                g.failures = 0;
            }
            return Err("工作台口令不正确".into());
        }
    }
    g.failures = 0;
    g.retry = None;
    Ok(())
}
fn confirm_native(title: &str, desc: &str) -> bool {
    MessageDialog::new()
        .set_title(title)
        .set_description(desc)
        .set_buttons(MessageButtons::YesNo)
        .show()
        == MessageDialogResult::Yes
}
fn open_web(url: &str) -> Res<()> {
    let validated = feeds::check_web_link(url)?;
    use std::{os::windows::process::CommandExt, process::Command};
    Command::new(r"C:\Windows\explorer.exe")
        .creation_flags(0x08000000)
        .arg(validated.as_str())
        .spawn()
        .map_err(|_| "浏览器启动失败")?;
    Ok(())
}
fn read_limited(path: &Path, max: usize) -> Res<Vec<u8>> {
    let mut buf = vec![];
    let f = std::fs::File::open(path).map_err(|_| "文件不可读取")?;
    if !f.metadata().map_err(|_| "文件信息不可读取")?.is_file() {
        return Err("请选择文件".into());
    }
    f.take(max as u64 + 1)
        .read_to_end(&mut buf)
        .map_err(|_| "文件读取失败")?;
    if buf.is_empty() || buf.len() > max {
        return Err("文件为空或过大".into());
    }
    Ok(buf)
}
fn write_unique(path: &Path, buf: &[u8]) -> Res<()> {
    let mut f = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|_| "无法创建文件，请换一个未使用的文件名")?;
    f.write_all(buf)
        .and_then(|_| f.sync_all())
        .map_err(|_| "未能完整写入，请另存新文件".to_string())
}

fn picker(host: &Host, v: &Value, mail: bool) -> Res<Value> {
    let job = v["id"].as_str().unwrap_or("");
    let dialog = if mail {
        FileDialog::new().add_filter("邮件", &["eml"])
    } else {
        FileDialog::new().add_filter("简历", &["pdf", "docx"])
    };
    let Some(paths) = dialog.pick_files() else {
        return Ok(json!({"cancelled":true}));
    };
    if paths.len() > 48 || (!job.is_empty() && paths.len() > 1) {
        return Err("打开单个岗位时请选一份简历，批量导入请进入简历库（最多 48 份）".into());
    }
    let mut payload = vec![];
    let mut total = 0;
    for path in paths {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or("无效文件名")?
            .to_string();
        let data = read_limited(&path, if mail { 8 * 1024 * 1024 } else { FILE_LIMIT })?;
        total += data.len();
        if total > 120 * 1024 * 1024 {
            return Err("请分批导入较大的文件".into());
        }
        payload.push((name, data));
    }
    host.prepare_edit(|s, b| {
        let mut ids = vec![];
        let mut count = 0;
        for (name, data) in payload {
            if mail {
                let m = mailbox::parse_message(&data, "EML 导入")?;
                if s.add_message(m)? {
                    count += 1
                }
            } else {
                let n = s.files.len();
                if name.to_lowercase().ends_with(".docx") {
                    documents::docx_text(&data)?;
                }
                let id = s.stage_file(b, &name, data, "手工导入", job, "")?;
                if s.files.len() != n {
                    count += 1
                }
                if !job.is_empty() {
                    s.bind(job, &id)?
                }
                ids.push(id)
            }
        }
        s.event(
            job,
            if mail { "导入邮件" } else { "导入简历" },
            &format!("新增 {count} 份"),
            "",
        );
        Ok(json!({"count":count,"ids":ids}))
    })
}

fn set_model(host: &Host, v: &Value) -> Res<Value> {
    let mut g = host.access()?;
    if g.task.as_ref().is_some_and(Task::active) {
        return Err("请先停止正在运行的任务，再修改模型连接。".into());
    }
    let id = g.vault.change(|s, b| providers::update(s, b, v))?;
    Ok(json!({"id":id}))
}
fn requested_model(s: &Workspace, v: &Value) -> Res<Provider> {
    let profile = match v.get("profile") {
        Some(val) => val
            .as_str()
            .filter(|id| !id.is_empty())
            .ok_or("请选择有效的模型配置")?,
        None => "",
    };
    providers::pick(s, profile)
}
fn import_pasted(host: &Host, v: &Value) -> Res<Value> {
    let text = get(v, "text")?;
    let items = crate::handoff::pasted(text)?;
    let digest = hash(text.as_bytes());
    if v["op"] == "lead_preview" {
        let rows = items
            .iter()
            .map(|j| json!({"company":j.company,"title":j.title,"city":j.city,"source":j.source}))
            .collect::<Vec<_>>();
        return Ok(json!({"rows":rows,"sig":digest}));
    }
    if get(v, "sig")? != digest {
        return Err("内容已改变，请重新查看岗位列表".into());
    }
    host.prepare_edit(|s, b| {
        let mut run = Run {
            id: uid(),
            at: now(),
            text: "手动粘贴岗位。".into(),
            ..Default::default()
        };
        feeds::merge_jobs(s, items, &mut run, false);
        let result = feeds::finish_round(s, b, run, vec![], true)?;
        Ok(json!({"run":result}))
    })
}

// Workers receive copies of the approved input and can only return a commit closure.
// Cancellation, lock, restore, and the final identity check share a short critical section.
type Commit = Box<dyn FnOnce(&mut Workspace, &mut Blobs) -> Res<Value> + Send>;
fn launch(
    host: &Host,
    g: &mut Shared,
    kind: &str,
    work: impl FnOnce(&Signal) -> Res<Commit> + Send + 'static,
) -> Res<Value> {
    if g.task.as_ref().is_some_and(Task::active) {
        return Err("已有后台任务，完成或停止后可重试。".into());
    }
    let task = Task::new(kind);
    let id = task.id.clone();
    let signal = task.signal.clone();
    let weak = Arc::downgrade(&host.inner);
    let started = json!({"task":task.info()});
    std::thread::Builder::new()
        .name("jobdesk-request".into())
        .spawn(move || {
            crate::task::bind_request(signal.clone());
            let answer = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                signal.check()?;
                let prepare = work(&signal)?;
                signal.check()?;
                let mut state = {
                    let shared = weak.upgrade().ok_or("工作台已关闭")?;
                    let g = shared.lock().map_err(|_| "工作台已锁定")?;
                    if g.locked || !g.task.as_ref().is_some_and(|t| t.id == id && t.active()) {
                        return Err("任务已失效".into());
                    }
                    g.vault.state.clone()
                };
                let mut blobs = Vec::new();
                let value = prepare(&mut state, &mut blobs)?;
                signal.check()?;
                Ok((state, blobs, value))
            }))
            .unwrap_or_else(|_| Err("远程任务中断，请重试。".into()));
            let Some(inner) = weak.upgrade() else { return };
            let Ok(mut g) = inner.lock() else { return };
            let Shared {
                vault,
                task,
                locked,
                ..
            } = &mut *g;
            let Some(task) = task.as_mut() else { return };
            if *locked || task.id != id || !task.active() {
                return;
            }
            let result = answer
                .and_then(|(state, blobs, value)| {
                    vault.commit(state, blobs)?;
                    Ok(value)
                })
                .and_then(|result| match result["error"].as_str() {
                    Some(e) => Err(e.to_string()),
                    None => Ok(result),
                });
            task.finish(result);
        })
        .map_err(|_| "无法启动后台任务，请重试")?;
    g.task = Some(task);
    Ok(started)
}
fn model_call(host: &Host, v: &Value, test: bool) -> Res<Value> {
    let id = v["id"].as_str().unwrap_or("").to_owned();
    let kind = if test { "test" } else { get(v, "kind")? };
    let selection = v["text"].as_str().unwrap_or("").to_owned();
    let mut g = host.access()?;
    let s = &g.vault.state;
    let p = requested_model(s, v)?;
    let key = if p.kind == "compatible" {
        g.vault.secret(&providers::secret_name(&p))?
    } else {
        Default::default()
    };
    if test {
        return launch(host, &mut g, "test", move |signal| {
            let _slot = resources::reserve(Lane::Model, || signal.check())?;
            let result = model::test_with(&p, &key, signal);
            Ok(Box::new(move |s, _| {
                providers::set_status(
                    s,
                    &p.id,
                    match &result {
                        Ok(t) | Err(t) => t,
                    },
                )?;
                Ok(match result {
                    Ok(text) => json!({"text":text}),
                    Err(e) => json!({"error":e}),
                })
            }))
        });
    }
    let prompt = model::build_for(s, &p, &id, kind, &selection)?;
    if prompt.signature != get(v, "sig")? || v["consent"] != true {
        return Err("发送内容发生变化，请重新确认".into());
    }
    let origin = s.job(&id).ok().map(|j| (j.version, j.doc.clone()));
    launch(host, &mut g, kind, move |signal| {
        let answer = {
            let _slot = resources::reserve(Lane::Model, || signal.check())?;
            model::ask(&p, &key, &prompt, signal)?
        };
        let items = if prompt.purpose == "search" {
            Some(model::candidates(&answer, &p)?)
        } else {
            None
        };
        Ok(Box::new(move |s, b| {
            let saved = providers::pick(s, &p.id)?;
            if model::build_for(s, &saved, &id, &prompt.purpose, &selection)?.signature
                != prompt.signature
            {
                return Err("等待期间岗位或偏好已改变，未采用结果。请重新预览请求。".into());
            }
            if prompt.purpose == "research" {
                return crate::research::results(s, &id, &answer, &p);
            }
            if let Some(items) = items {
                let mut run = Run {
                    id: uid(),
                    at: now(),
                    text: format!("{} 搜岗，链接待核实。", model::display_name(&p)),
                    ..Default::default()
                };
                feeds::merge_jobs(s, items, &mut run, false);
                let result = feeds::finish_round(s, b, run, vec![], true)?;
                return Ok(json!({"run":result}));
            }
            let j = s.job(&id)?;
            if Some((j.version, j.doc.clone())) != origin || j.archived {
                return Err("材料已更换或岗位已归档，未采用本次建议".into());
            }
            let item = CandidateDraft {
                id: uid(),
                job: id.clone(),
                at: now(),
                source: model::display_name(&p),
                basis: j.doc.clone(),
                job_version: Some(j.version),
                original: model::mask_credentials(&selection),
                proposed: answer,
                comment: prompt.purpose,
                resolved: false,
            };
            let info = json!({"proposal":{"id":item.id}});
            s.proposals.insert(0, item);
            s.event(&id, "收到模型建议", "仅建议，没有修改文件或投递", "");
            Ok(info)
        }))
    })
}
fn finish_filter(
    s: &mut Workspace,
    b: &mut Blobs,
    folder: &Path,
    local: bool,
    fetches: feeds::Fetches,
) -> Res<Value> {
    let mut report = Run {
        id: uid(),
        at: now(),
        ..Default::default()
    };
    if local {
        crate::handoff::ingest(folder, s, &mut report);
    }
    let run = feeds::finish_round(s, b, report, fetches, true)?;
    Ok(json!({"run":run}))
}
fn dispatch(host: &Host, v: &Value, id: &str) -> Res<Value> {
    let channel = get(v, "channel")?;
    let sig = get(v, "sig")?;
    let (j, d, user, bytes, key, session) = {
        let g = host.access()?;
        let s = &g.vault.state;
        let j = s.job(id)?;
        if !s.can_dispatch(id) || s.signature(id)? != sig || j.channel != channel {
            return Err("请先审核当前版本或核实先前结果".into());
        }
        (
            j.clone(),
            s.doc(&j.doc)?.clone(),
            s.mailbox.clone(),
            g.vault.bytes(&j.doc)?,
            g.vault.secret("mail")?,
            g.session.clone(),
        )
    };
    let web = channel == "web";
    if web {
        feeds::check_web_link(&j.source)?;
    } else if !mailbox::qq(&user) || key.is_empty() {
        return Err("请先连接发送邮箱".into());
    }
    let target = if web { &j.source } else { &j.recipient };
    let warning = if web {
        "将在默认浏览器中打开岗位，需在官网完成最终提交。本次记为待核实。".to_string()
    } else {
        format!(
            "即将用 {user} 发送已审核的邮件及唯一附件。发送后不能撤回。\n邮件主题　{}",
            j.subject
        )
    };
    let desc = format!(
        "{}　{}\n目标　{}\n附件　{}\n摘要　{}\n\n{}\n\n是否继续？",
        j.company,
        j.title,
        target,
        d.name,
        &sig[..12],
        warning
    );
    if !confirm_native(
        if web {
            "打开官网并开始网申"
        } else {
            "最终确认发送"
        },
        &desc,
    ) {
        return Ok(json!({"cancelled":true}));
    }
    let packet = host
        .same_session(&session)?
        .vault
        .change(|s, _| s.begin_dispatch(id, channel, sig))?;
    let result = if web {
        open_web(&j.source)
            .map(|_| "已请求打开官网。请在官网完成申请，再回工作台核实回执。".to_string())
    } else {
        mailbox::compose(&user, &packet, &d, bytes)
            .and_then(|m| mailbox::submit_authorized(&user, &key, &m))
    };
    let outcome = match result {
        Ok(s) => s,
        Err(e) => format!("{e}。状态保持待核实，请勿重复发送。"),
    };
    host.same_session(&session)?.vault.change(|s, _| {
        s.event(id, "渠道反馈", &outcome, sig);
        Ok(())
    })?;
    Ok(json!({"text":outcome}))
}

pub fn handle(host: &Host, v: Value) -> Res<Value> {
    let op = get(&v, "op")?;
    let id = v["id"].as_str().unwrap_or("");
    if op == "state" {
        return host.snapshot();
    }
    if op == "unlock" {
        let mut g = host.any()?;
        check_pin(&mut g, get(&v, "pin")?)?;
        g.locked = false;
        return Ok(Value::Null);
    }
    drop(host.access()?);
    match op {
        "observation_begin" => {
            let mut g = host.access()?;
            g.preview = None;
            return g.observation.begin(&v);
        }
        "observation_cancel" => {
            let mut g = host.access()?;
            g.observation = Default::default();
            g.preview = None;
            return Ok(Value::Null);
        }
        "observation_preview" => {
            let ticket = host.access()?.observation.consume()?;
            let preview = ticket.preview(&v["reply"])?;
            let mut g = host.access()?;
            ticket.check()?;
            if preview["preview"]["op"] == "jobs.observed" && preview["url"].is_string() {
                g.preview = Some((std::time::Instant::now(), preview.clone()));
            }
            return Ok(preview);
        }
        "module_status" => {
            let after = v
                .get("after")
                .map(|n| n.as_i64().ok_or("变更位置无效"))
                .transpose()?;
            let g = host.access()?;
            return Ok(
                json!({"storage":crate::core::storage::VERSION,"revision":g.vault.state.revision,
                "feed":g.vault.events(after)?,"workers":resources::status()}),
            );
        }
        name if name.starts_with("daily_") => return search::daily::handle(host, &v),
        name if search::handles(name) => return search::dispatch(host, &v),
        "bench_status" => return crate::bench::status(&v),
        "learn_rotate" => {
            return host.prepare_edit(|s, _| {
                let exits = host
                    .access()?
                    .vault
                    .records(|tx| search::formal_exits(tx, &s.jobs))?;
                crate::learning::rotate_view(s, v["original"] == true, &exits)?;
                Ok(json!({}))
            })
        }
        name if name.starts_with("learn_") => {
            return host.prepare_edit(|s, _| crate::learning::handle(s, &v))
        }
        name if name.starts_with("risk_") => return host.edit(|s, _| crate::risk::handle(s, &v)),
        "worker_codex" | "worker_dsh" => return workers::start(host, &v),
        name if name.starts_with("queue_") => {
            let mut g = host.access()?;
            let reply = g.vault.change(|s, b| crate::queue::handle(s, b, &v))?;
            if crate::queue::current(&g.vault.state).is_none_or(|r| r.paused || r.closed) {
                if let Some(worker) = g.worker.take() {
                    worker.stop()
                }
            }
            return Ok(reply);
        }
        name if name.starts_with("lab_") => {
            let mut g = host.access()?;
            let client = crate::lab::client(&g.vault.state, id);
            let result = g.vault.change(|s, b| {
                let out = crate::lab::handle(s, &v)?;
                if name == "lab_reject" {
                    let tasks = crate::queue::current(s)
                        .into_iter()
                        .flat_map(|r| {
                            r.tasks
                                .iter()
                                .filter(|t| t.status == "running" && t.client == client)
                                .map(|t| json!({"op":"queue_retry","round":r.id,"id":t.id}))
                        })
                        .collect::<Vec<_>>();
                    for task in tasks {
                        crate::queue::handle(s, b, &task)?;
                    }
                }
                Ok(out)
            })?;
            if name == "lab_reject" {
                g.mcp.demote(&client)
            }
            return Ok(result);
        }
        "mcp_status" => {
            let mut g = host.access()?;
            let revision = g.vault.state.revision;
            return Ok(g.mcp.status(revision));
        }
        "mcp_grant" => {
            let mut g = host.access()?;
            let access = get(&v, "access")?;
            if g.mcp.training(id)
                && matches!(access, "read" | "preferences" | "write")
                && !crate::lab::permitted(&g.vault.state, &id[..8])
            {
                return Err("该训练连接须先完成盲测与试跑核验".into());
            }
            g.mcp.grant(id, access)?;
        }
        "pin" => {
            let mut g = host.access()?;
            check_pin(&mut g, get(&v, "old")?)?;
            let pin = get(&v, "pin")?;
            let bytes = if pin.is_empty() {
                vec![]
            } else {
                if pin.trim().chars().count() < 8 || pin.len() > 512 {
                    return Err("使用至少 8 个字符的独立口令".into());
                }
                Argon2::default()
                    .hash_password(pin.as_bytes(), &SaltString::generate(&mut OsRng))
                    .map_err(|_| "无法设置工作台口令")?
                    .to_string()
                    .into_bytes()
            };
            g.vault.change(|s, b| {
                b.push(("secret:pin".into(), bytes));
                s.event("", "修改工作台锁定", "本机用户操作", "");
                Ok(())
            })?;
        }
        "lock" => {
            let mut g = host.access()?;
            if g.vault.secret("pin")?.is_empty() {
                return Err("请先在数据安全页设置工作台口令".into());
            }
            g.task = None;
            g.observation = Default::default();
            g.preview = None;
            g.session = Arc::new(());
            search::stop(&mut g);
            g.mcp.reset();
            if let Some(worker) = g.worker.take() {
                worker.stop()
            }
            g.locked = true
        }
        "verify" => {
            let n = host.access()?.vault.verify_files()?;
            return Ok(json!({"count":n}));
        }
        "preview" => return host.read_document(id, false),
        "export" => {
            let (file, bytes) = {
                let g = host.access()?;
                (g.vault.state.doc(id)?.clone(), g.vault.bytes(id)?)
            };
            let mut base = documents::safe_name(&file.name);
            if !base.to_lowercase().ends_with(&format!(".{}", file.kind)) {
                base.push_str(&format!(".{}", file.kind))
            }
            let path = FileDialog::new()
                .set_title("导出未加密的简历副本")
                .set_file_name(base)
                .add_filter("简历", &[&file.kind])
                .save_file();
            if let Some(mut path) = path {
                path.set_extension(&file.kind);
                drop(host.access()?);
                write_unique(&path, &bytes)?
            } else {
                return Ok(json!({"cancelled":true}));
            }
        }
        "import" => return picker(host, &v, false),
        "import_eml" => return picker(host, &v, true),
        "research_add" | "research_remove" => {
            return host.edit(|s, _| crate::research::handle(s, &v))
        }
        "research_open" => {
            let url = crate::research::link(&host.access()?.vault.state, id)?;
            open_web(&url)?;
        }
        "tailor_analyze" => return crate::tailoring::analyze(&host.access()?.vault.state, id),
        "tailor_save" => return host.prepare_edit(|s, b| crate::tailoring::save(s, b, &v)),
        "tailor_template" => return host.read_document(id, true),
        "draft_text" => {
            let g = host.access()?;
            let s = &g.vault.state;
            if crate::risk::suspended(s, s.job(id)?) {
                return Err("风险待核，暂缓备稿".into());
            }
            return Ok(json!({"text":documents::draft_text(&s.owner,s.job(id)?)}));
        }
        "save_draft" => {
            let text = get(&v, "text")?;
            let doc = host.prepare_edit(|s, b| {
                if s.job(id)?.version != v["version"].as_u64().ok_or("岗位版本错误")? {
                    return Err("材料已变更，请重新查看".into());
                }
                let proposal = v["proposal"].as_str().unwrap_or("");
                let basis = s.job(id)?.doc.clone();
                let current_version = s.job(id)?.version;
                if !proposal.is_empty() {
                    let suggest = s
                        .proposals
                        .iter_mut()
                        .find(|p| {
                            p.id == proposal
                                && p.job == id
                                && p.comment == "rewrite"
                                && p.basis == basis
                                && p.job_version.is_none_or(|v| v == current_version)
                                && !p.resolved
                        })
                        .ok_or("此建议已处理，或版本不符")?;
                    suggest.resolved = true;
                }
                documents::save_draft(s, b, id, text, "个人修订 · 待审阅")
            })?;
            return Ok(json!({"doc":doc}));
        }
        "backup" => {
            let pass = get(&v, "password")?;
            let bytes = host.access()?.vault.backup(pass)?;
            let Some(mut path) = FileDialog::new()
                .set_title("保存带附件的加密备份")
                .set_file_name(format!(
                    "求职工作台-{}.jdbak",
                    chrono::Local::now().format("%Y%m%d-%H%M%S")
                ))
                .add_filter("工作台加密备份", &["jdbak"])
                .save_file()
            else {
                return Ok(json!({"cancelled":true}));
            };
            path.set_extension("jdbak");
            drop(host.access()?);
            write_unique(&path, &bytes)?;
            let (s, docs) = decode_backup(&read_limited(&path, BACKUP_LIMIT)?, pass)?;
            return Ok(json!({"files":docs.len(),"jobs":s.jobs.len()}));
        }
        "restore" | "test_backup" => {
            let Some(path) = FileDialog::new()
                .set_title("选择本地加密备份")
                .add_filter("工作台加密备份", &["jdbak"])
                .pick_file()
            else {
                return Ok(json!({"cancelled":true}));
            };
            let pass = get(&v, "password")?;
            let (s, docs) = decode_backup(&read_limited(&path, BACKUP_LIMIT)?, pass)?;
            let info = format!(
                "{} 个岗位，{} 份材料，{} 条消息",
                s.jobs.len(),
                docs.len(),
                s.messages.len()
            );
            if op == "test_backup" {
                return Ok(json!({"text":format!("已验证备份，{info}。现有资料未改变。")}));
            }
            if !confirm_native("确认替换当前资料",&format!("备份有{info}。将用刚才的备份口令保存一份当前库的回退副本，替换后需要重设模型、邮箱和工作台口令。本机搜索缓存会保留，登记来源的定时授权会撤销。是否恢复？")){return Ok(json!({"cancelled":true}))}
            let mut g = host.access()?;
            g.task = None;
            g.observation = Default::default();
            g.preview = None;
            g.session = Arc::new(());
            let recovery = g.vault.backup(pass)?;
            let dest = host.folder.join(format!("rollback-{}.jdbak", uid()));
            write_unique(&dest, &recovery)?;
            decode_backup(&read_limited(&dest, BACKUP_LIMIT)?, pass)?;
            if let Some(w) = g.worker.take() {
                w.stop()
            }
            search::stop(&mut g);
            g.vault.restore(s, docs)?;
            g.mcp.reset();
            let warning = if g.vault.records(search::disable_plans).is_err() {
                "定时授权已撤销，未能重置来源配置。下次开启前请核对。"
            } else {
                ""
            };
            return Ok(
                json!({"text":format!("已恢复。{warning}请重新配置口令与连接。回退备份保存在 {}",dest.display())}),
            );
        }
        "task_status" | "cancel_task" => {
            let g = host.access()?;
            let task = g
                .task
                .as_ref()
                .filter(|t| t.id == id)
                .ok_or("任务已结束或已替换")?;
            if op == "cancel_task" {
                task.cancel()
            }
            return Ok(task.info());
        }
        "run" => {
            let local = v["local"] != false;
            if v["online"] == true {
                let mut g = host.access()?;
                let list = g.vault.state.feeds.clone();
                g.vault
                    .records(|tx| search::ensure_feeds_allowed(tx, &list))?;
                let scheduled = v.get("scheduled_sources").is_some();
                if scheduled {
                    let requested: Vec<(String, String)> = load(&v, "scheduled_sources")?;
                    let active = list
                        .iter()
                        .filter(|f| f.active)
                        .map(|f| (f.id.clone(), f.url.clone()))
                        .collect::<Vec<_>>();
                    if requested.is_empty() || requested != active || local || requested.len() > 10
                    {
                        return Err("请重新核对定时搜岗的来源".into());
                    }
                }
                let dir = host.folder.clone();
                return launch(host, &mut g, "feeds", move |signal| {
                    let _slot = resources::reserve(Lane::Search, || signal.check())?;
                    let fetches = feeds::snapshot_sources(&list, signal)?;
                    Ok(Box::new(move |s, b| {
                        if scheduled {
                            let run = Run {
                                id: uid(),
                                at: now(),
                                text: "定时检查公开岗位。".into(),
                                ..Default::default()
                            };
                            return Ok(json!({"run":feeds::finish_round(s,b,run,fetches,false)?}));
                        }
                        finish_filter(s, b, &dir, local, fetches)
                    }))
                });
            }
            return host.prepare_edit(|s, b| finish_filter(s, b, &host.folder, local, vec![]));
        }
        "leads_folder" => {
            use std::os::windows::process::CommandExt;
            let folder = crate::handoff::folder(&host.folder)?;
            std::process::Command::new(r"C:\Windows\explorer.exe")
                .creation_flags(0x08000000)
                .arg(folder)
                .spawn()
                .map_err(|_| "未能打开线索目录")?;
        }
        "source" | "timeline" => {
            let url = {
                let g = host.access()?;
                let j = g.vault.state.job(id)?;
                if op == "source" {
                    j.source.clone()
                } else {
                    j.progress_url.clone()
                }
            };
            open_web(&url)?
        }
        "provider" | "provider_default" | "search_provider" | "remove_provider" => {
            return set_model(host, &v)
        }
        "lead_preview" | "lead_import" => return import_pasted(host, &v),
        "handoff_prompt" => {
            let g = host.access()?;
            let s = &g.vault.state;
            let task = model::build_for(s, &providers::pick(s, "codex")?, "", "search", "")?;
            return Ok(
                json!({"text":format!("只使用公开信息，不执行投递、注册、登录或发信。\n{}",task.user)}),
            );
        }
        "test_model" => return model_call(host, &v, true),
        "model_preview" => {
            let g = host.access()?;
            let s = &g.vault.state;
            let p = model::build_for(
                s,
                &requested_model(s, &v)?,
                id,
                get(&v, "kind")?,
                get(&v, "text")?,
            )?;
            return Ok(json!(p));
        }
        "ask" => return model_call(host, &v, false),
        "mail_settings" => {
            let user = get(&v, "mailbox")?.trim().to_lowercase();
            let token = get(&v, "key")?.trim();
            if !user.is_empty() && !mailbox::qq(&user) {
                return Err("仅支持个人 QQ 邮箱或 foxmail.com 邮箱".into());
            }
            if token.len() > 256 || token.contains(['\n', '\r']) {
                return Err("授权码格式无效".into());
            }
            let mut g = host.access()?;
            g.vault.change(|s, b| {
                if user.is_empty() || s.mailbox != user || !token.is_empty() {
                    b.push((
                        "secret:mail".to_string(),
                        if user.is_empty() {
                            vec![]
                        } else {
                            token.as_bytes().to_vec()
                        },
                    ));
                    s.clear_approvals()
                }
                s.mailbox = user;
                s.mail_ok.clear();
                s.mail_status.clear();
                s.event("", "更新邮箱", "授权码不进入备份", "");
                Ok(())
            })?;
            g.mail_request = Arc::new(());
        }
        "sync_mail" => {
            let (user, key, names, session, request) = {
                let mut g = host.access()?;
                g.mail_request = Arc::new(());
                let s = &g.vault.state;
                (
                    s.mailbox.clone(),
                    g.vault.secret("mail")?,
                    s.jobs.iter().map(|j| j.company.clone()).collect::<Vec<_>>(),
                    g.session.clone(),
                    g.mail_request.clone(),
                )
            };
            let cursor: Option<mailbox::MailCursor> = if v["cursor"].is_null() {
                None
            } else {
                Some(load(&v, "cursor")?)
            };
            let history = cursor.is_some();
            let result = mailbox::read_qq_page(&user, &key, &names, cursor);
            let mut g = host.mail_result(&session, &request)?;
            if let Err(e) = result {
                if history {
                    return Err(e);
                }
                g.vault.change(|s, _| {
                    if s.mailbox == user {
                        s.mail_status = e.clone()
                    }
                    Ok(())
                })?;
                return Err(e);
            }
            let mailbox::MailPage {
                entries: hits,
                next,
                checked,
            } = result?;
            let count = g.vault.change(|s, _| {
                if user != s.mailbox {
                    return Err("邮箱已修改，请重新同步".into());
                }
                let mut n = 0;
                for m in hits {
                    if s.add_message(m)? {
                        n += 1;
                    }
                }
                if !history {
                    s.mail_ok = now();
                    s.mail_status = format!("最近 {checked} 封中新增 {n} 条相关标题");
                }
                s.event(
                    "",
                    if history {
                        "补查更早邮件"
                    } else {
                        "只读收件检查"
                    },
                    &format!("检查 {checked} 封，新增或补充 {n} 条待确认消息"),
                    "",
                );
                Ok(n)
            })?;
            return Ok(json!({"count":count,"next":next,"checked":checked}));
        }
        "dispatch" => return dispatch(host, &v, id),
        "create" => {
            let id = host.edit(|s, _| {
                let id = s.add_manual_job(load(&v, "job")?)?;
                s.event(&id, "新建岗位", "手工登记", "");
                Ok(id)
            })?;
            return Ok(json!({"id":id}));
        }
        "approve_many" => {
            let entries: Vec<(String, String)> = load(&v, "items")?;
            if entries.is_empty() || entries.len() > 60 {
                return Err("每次可批审 1 到 60 个岗位".into());
            }
            host.edit(|s, _| {
                for (id, sig) in entries {
                    s.approve(&id, &sig)?;
                }
                Ok(())
            })?;
        }
        _ => {
            host.edit(|s, _| s.apply(v))?;
        }
    }
    Ok(Value::Null)
}
