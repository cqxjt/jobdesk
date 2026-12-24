//! M01 public discovery. The encrypted source registry, checkpoints and
//! ledger are separate from Workspace, the legacy queue and model tasks.
use super::{Host, Shared};
use crate::{
    catalog::{self, sql},
    contracts::{
        jobs_v1::{Coverage, Delta, ObservedPage},
        source_v1::{Output, Request, VERSION},
    },
    domain::*,
    feeds,
    modules::jobs::{eligibility, quality},
    public_search,
    vault::Records,
};
use chrono::Local;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{HashSet, VecDeque},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, Weak,
    },
    time::{Duration, Instant},
};
pub(crate) mod announcement_evidence;
mod capture;
pub(super) use capture::formal_exits;
pub(crate) mod daily;
mod extensions;
mod lifecycle;
mod notices;
mod packs;
mod source_pool;
use extensions::{Batch, Policy};
#[cfg(test)]
mod tests;
#[cfg(test)]
mod upgrade_tests;

#[derive(Default)]
pub(super) struct Runtime {
    initialized: bool,
    active: Option<Arc<Batch>>,
    timer: Option<Arc<AtomicBool>>,
    error: String,
}
impl Drop for Runtime {
    fn drop(&mut self) {
        self.cancel();
    }
}
impl Runtime {
    fn disarm(&mut self) {
        if let Some(timer) = self.timer.take() {
            timer.store(true, Ordering::Release);
        }
    }
    fn cancel(&mut self) {
        self.disarm();
        if let Some(batch) = self.active.take() {
            batch.stop();
        }
    }
}

#[derive(Debug, Serialize, Deserialize, Clone, Default)]
#[serde(default)]
struct Source {
    id: String,
    name: String,
    category: String,
    tags: String,
    url: String,
    adapter: String,
    state: String,
    last_success: String,
    error: String,
    next_at: String,
    enabled: bool,
    hours: i64,
    page: u32,
    checked: u64,
    total: u64,
    failures: u32,
    verified: bool,
    run: String,
    next: String,
    visited: Vec<String>,
    scope: String,
    last_complete_scope: String,
    matched: bool,
    due: i64,
}
// URL identity ignores advertising tags. The stored link remains the exact
// public URL the user reviewed, including any necessary tenant or job IDs.
fn source_key(mut link: url::Url) -> String {
    link.set_fragment(None);
    let mut query = link
        .query_pairs()
        .filter(|(k, _)| {
            let key = k.to_ascii_lowercase();
            !key.starts_with("utm_") && !matches!(key.as_str(), "fbclid" | "gclid" | "msclkid")
        })
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect::<Vec<_>>();
    query.sort();
    link.set_query(None);
    if !query.is_empty() {
        link.query_pairs_mut().extend_pairs(query);
    }
    let raw = if link.query().is_none() {
        link.as_str().trim_end_matches('/')
    } else {
        link.as_str()
    };
    hash(raw.as_bytes())
}
impl Source {
    fn make(v: &Value) -> Res<Self> {
        let name = get(v, "name")?.trim();
        let category = v["category"].as_str().unwrap_or("其他").trim();
        let tags = v["tags"].as_str().unwrap_or_default().trim();
        for (field, n) in [(name, 96), (category, 24), (tags, 260)] {
            text_check(field, n)?;
            if field.contains(['\n', '\r', '@']) {
                return Err("仅填写企业公开信息".into());
            }
        }
        if normalize(name).is_empty() {
            return Err("请填写公开来源名称".into());
        }
        let link = feeds::check_web_link(get(v, "url")?.trim())?;
        if link.fragment().is_some() {
            return Err("请使用不含 # 的公开招聘入口。动态页面路径需人工核对".into());
        }
        let url = link.to_string();
        Ok(Self {
            id: source_key(link),
            name: name.into(),
            category: category.into(),
            tags: tags.into(),
            adapter: public_search::adapter(&url).into(),
            url,
            state: "idle".into(),
            page: 1,
            hours: 24,
            ..Default::default()
        })
    }
    fn save(&self, tx: &Records) -> Res<()> {
        tx.db.execute("INSERT INTO search_sources_v1 VALUES(?,?) ON CONFLICT(id) DO UPDATE SET data=excluded.data",
        params![self.id,tx.seal(&format!("source:{}",self.id),self)?]).map_err(sql)?;
        Ok(())
    }
    fn reset(&mut self) {
        self.run = uid();
        self.checked = 0;
        self.matched = false;
        self.page = 1;
        self.total = 0;
        self.visited.clear();
        self.scope.clear();
        self.next.clear();
        self.error.clear();
    }
    fn schedule(&mut self, seconds: i64) {
        self.due = Local::now().timestamp() + seconds;
        self.next_at = if self.enabled {
            chrono::DateTime::from_timestamp(self.due, 0)
                .map(|t| {
                    t.with_timezone(&Local)
                        .format("%Y-%m-%d %H:%M:%S")
                        .to_string()
                })
                .unwrap_or_default()
        } else {
            String::new()
        };
    }
    fn request(&self, probe: bool) -> Request {
        Request {
            v: VERSION,
            name: self.name.clone(),
            url: self.url.clone(),
            page: if probe { 1 } else { self.page },
            next: if probe {
                String::new()
            } else {
                self.next.clone()
            },
        }
    }
    fn auto(&self) -> bool {
        self.state != "candidate" && public_search::automatic(&self.url)
    }
}
fn sources(tx: &Records) -> Res<Vec<Source>> {
    let mut stmt = tx
        .db
        .prepare("SELECT id,data FROM search_sources_v1 ORDER BY rowid")
        .map_err(sql)?;
    let mut rows = stmt.query([]).map_err(sql)?;
    let mut list = vec![];
    while let Some(r) = rows.next().map_err(sql)? {
        let id: String = r.get(0).map_err(sql)?;
        let raw: Vec<u8> = r.get(1).map_err(sql)?;
        let mut s: Source = tx.read(&format!("source:{id}"), &raw)?;
        if s.id != id {
            return Err("来源数据不一致".into());
        }
        s.adapter = public_search::adapter(&s.url).into();
        list.push(s)
    }
    Ok(list)
}
fn init(tx: &Records) -> Res<()> {
    extensions::init(tx)?;
    tx.db.execute_batch("CREATE TABLE IF NOT EXISTS search_sources_v1(id TEXT PRIMARY KEY,data BLOB NOT NULL);
      CREATE TABLE IF NOT EXISTS search_strategies_v1(id TEXT PRIMARY KEY,data BLOB NOT NULL);
      CREATE TABLE IF NOT EXISTS search_log_v1(id INTEGER PRIMARY KEY AUTOINCREMENT,data BLOB NOT NULL);").map_err(sql)?;
    catalog::init(tx)?;
    lifecycle::init(tx)?;
    packs::init(tx)?;
    tx.db
        .execute_batch("CREATE TABLE IF NOT EXISTS search_seed_v1 (id INTEGER PRIMARY KEY)")
        .map_err(sql)?;
    let first = tx
        .db
        .execute("INSERT OR IGNORE INTO search_seed_v1 VALUES(1)", [])
        .map_err(sql)?
        == 1;
    let list = sources(tx)?;
    if first && list.is_empty() {
        let mut rows = source_pool::presets()?;
        rows.sort_by_key(|s| matches!(s.adapter.as_str(), "结构化页面" | "人工核查"));
        for x in rows {
            x.save(tx)?;
        }
    } else {
        interrupt(tx)?;
    }
    Ok(())
}
fn interrupt(tx: &Records) -> Res<()> {
    for mut x in sources(tx)? {
        if matches!(x.state.as_str(), "running" | "ready") {
            x.state = "paused".into();
            x.save(tx)?;
        }
    }
    Ok(())
}
fn log(tx: &Records, v: Value) -> Res<()> {
    tx.db
        .execute(
            "INSERT INTO search_log_v1(data) VALUES(?)",
            [tx.seal("search:log", &v)?],
        )
        .map_err(sql)?;
    tx.db
        .execute(
            "DELETE FROM search_log_v1 WHERE id<=(SELECT max(id)-1500 FROM search_log_v1)",
            [],
        )
        .map_err(sql)?;
    Ok(())
}
fn status(tx: &Records) -> Res<Value> {
    let mut stmt = tx
        .db
        .prepare("SELECT data FROM search_log_v1 ORDER BY id DESC LIMIT 100")
        .map_err(sql)?;
    let mut logs = vec![];
    let mut rows = stmt.query([]).map_err(sql)?;
    while let Some(r) = rows.next().map_err(sql)? {
        let raw: Vec<u8> = r.get(0).map_err(sql)?;
        logs.push(tx.read::<Value>("search:log", &raw)?);
    }
    let (total, changed, missing) = catalog::totals(tx)?;
    let policy = Policy::read(tx)?;
    let index = lifecycle::Index::read(tx)?;
    let mut list = json!(sources(tx)?
        .into_iter()
        .filter(|s| !index.blocked(&s.name, &s.url))
        .map(|mut s| {
            s.hours = index.hours(&s);
            s
        })
        .collect::<Vec<_>>());
    for s in list.as_array_mut().unwrap() {
        let url = get(s, "url")?;
        let route = public_search::inventory().route(url).ok();
        let allowed = policy.authorize(url).is_ok();
        s["extensionId"] = json!(route);
        s["extensionEnabled"] = json!(allowed);
        for k in [
            "matched",
            "visited",
            "run",
            "due",
            "next",
            "scope",
            "last_complete_scope",
        ] {
            s.as_object_mut().unwrap().remove(k);
        }
    }
    let mut stmt = tx
        .db
        .prepare("SELECT id,data FROM search_strategies_v1 ORDER BY rowid DESC")
        .map_err(sql)?;
    let mut rows = stmt.query([]).map_err(sql)?;
    let mut strategies = vec![];
    while let Some(r) = rows.next().map_err(sql)? {
        let id: String = r.get(0).map_err(sql)?;
        let raw: Vec<u8> = r.get(1).map_err(sql)?;
        strategies.push(tx.read::<Value>(&format!("strategy:{id}"), &raw)?);
    }
    let coverage = source_pool::coverage(tx, "")?;
    Ok(
        json!({"total":total,"changed":changed,"missing":missing,"sources":list,"logs":logs,"strategies":strategies,
            "extensions":policy.describe(),"coverage":coverage}),
    )
}
fn strategy(tx: &Records, v: &Value) -> Res<Value> {
    if v["op"] == "search_remove_strategy" {
        tx.db
            .execute(
                "DELETE FROM search_strategies_v1 WHERE id=?",
                [get(v, "id")?],
            )
            .map_err(sql)?;
    } else {
        let name = get(v, "name")?.trim();
        let query = get(v, "query")?.trim();
        let source = get(v, "source")?;
        let filter = get(v, "filter")?;
        text_check(name, 40)?;
        text_check(query, 240)?;
        if name.is_empty()
            || name.contains(['\r', '\n'])
            || !catalog::valid_filter(filter)
            || (source.is_empty() && query.is_empty() && filter.is_empty())
            || (!source.is_empty()
                && !sources(tx)?
                    .iter()
                    .any(|s| s.id == source && s.state != "candidate"))
        {
            return Err("请核对策略名称、关键词和筛选条件".into());
        }
        let id = hash(name.as_bytes());
        let data = tx.seal(
            &format!("strategy:{id}"),
            &json!({"id":id,"name":name,"query":query,"source":source,"filter":filter}),
        )?;
        tx.db.execute("INSERT INTO search_strategies_v1 VALUES(?,?) ON CONFLICT(id) DO UPDATE SET data=excluded.data",params![id,data]).map_err(sql)?;
    }
    Ok(json!({"ok":true}))
}
fn pick(tx: &Records, v: &Value) -> Res<Vec<Source>> {
    let mut ids: HashSet<String> = load(v, "ids")?;
    let index = lifecycle::Index::read(tx)?;
    let list = sources(tx)?
        .into_iter()
        .filter(|x| !index.blocked(&x.name, &x.url) && x.auto() && ids.remove(&x.id))
        .collect::<Vec<_>>();
    if list.is_empty() || !ids.is_empty() {
        return Err("请选择可采集且已核对的来源".into());
    }
    let policy = Policy::read(tx)?;
    for s in &list {
        policy.authorize(&s.url)?;
    }
    Ok(list)
}
fn scheduled(tx: &Records) -> Res<Vec<Source>> {
    let policy = Policy::read(tx)?;
    let index = lifecycle::Index::read(tx)?;
    Ok(sources(tx)?
        .into_iter()
        .filter(|s| {
            !index.blocked(&s.name, &s.url)
                && s.enabled
                && s.verified
                && s.auto()
                && policy.authorize(&s.url).is_ok()
        })
        .collect())
}

// Legacy online run (including its scheduler) starts independently of M01.
// Call under the host lock before handing the feed snapshot to the worker.
pub(super) fn ensure_feeds_allowed(tx: &Records, list: &[Feed]) -> Res<()> {
    extensions::init(tx)?;
    let policy = Policy::read(tx)?;
    lifecycle::init(tx)?;
    let index = lifecycle::Index::read(tx)?;
    for feed in list.iter().filter(|f| f.active).take(10) {
        if index.blocked(&feed.name, &feed.url) {
            return Err("该企业已暂停或退出，请取消旧版来源后再试".into());
        }
        policy.authorize(&feed.url)?;
    }
    Ok(())
}
fn configure(tx: &Records, v: &Value) -> Res<Value> {
    match get(v, "op")? {
        "search_add" => {
            let items: Vec<Value> = load(v, "items")?;
            if !(1..=100).contains(&items.len()) {
                return Err("每批登记 1 至 100 个入口".into());
            }
            let mut known = sources(tx)?
                .into_iter()
                .map(|s| s.id)
                .collect::<HashSet<_>>();
            let mut added = 0;
            let mut skipped = 0;
            let index = lifecycle::Index::read(tx)?;
            for entry in items {
                let s = Source::make(&entry)?;
                if index.blocked(&s.name, &s.url) {
                    skipped += 1;
                    continue;
                }
                if known.insert(s.id.clone()) {
                    s.save(tx)?;
                    added += 1;
                }
            }
            if added == 0 && skipped > 0 {
                return Err("企业已退出或暂停，需先在企业管理中恢复".into());
            }
            if added == 0 {
                return Err("这些入口都已登记或在待核列表中".into());
            }
            return Ok(json!({"ok":true,"added":added,"skipped":skipped}));
        }
        "search_accept_batch" => {
            let mut ids: HashSet<String> = load(v, "ids")?;
            if !(1..=100).contains(&ids.len()) || v["consent"] != true {
                return Err("请核对并确认 1 至 100 个候选入口".into());
            }
            let index = lifecycle::Index::read(tx)?;
            let added = ids.len();
            for mut row in sources(tx)? {
                if row.state == "candidate"
                    && !index.blocked(&row.name, &row.url)
                    && ids.remove(&row.id)
                {
                    row.state = "idle".into();
                    row.save(tx)?;
                }
            }
            if !ids.is_empty() {
                return Err("有候选已处理或已退出，请刷新后重新核对".into());
            }
            return Ok(json!({"ok":true,"added":added}));
        }
        "search_accept" => {
            let mut row = sources(tx)?
                .into_iter()
                .find(|x| x.id == v["id"] && x.state == "candidate")
                .ok_or("候选来源已处理")?;
            if lifecycle::Index::read(tx)?.blocked(&row.name, &row.url) {
                return Err("该来源已退出".into());
            }
            if let Some(confirmed) = v.get("name") {
                let checked = Source::make(&json!({"name":confirmed,"url":row.url}))?;
                if lifecycle::Index::read(tx)?.blocked(&checked.name, &checked.url) {
                    return Err("该企业已退出或暂停".into());
                }
                row.name = checked.name;
            }
            row.state = "idle".into();
            row.save(tx)?;
        }
        "search_config" => {
            let hours: i64 = load(v, "hours")?;
            let enabled: bool = load(v, "enabled")?;
            if !(2..=720).contains(&hours) {
                return Err("间隔为 2 至 720 小时".into());
            }
            for mut s in pick(tx, v)? {
                if enabled && !s.verified {
                    return Err("请先试采，验证通过后才能定时".into());
                }
                s.hours = hours;
                s.enabled = enabled;
                s.schedule(lifecycle::Index::read(tx)?.hours(&s) * 3600);
                s.save(tx)?;
            }
        }
        _ => return Err("无效的搜索操作".into()),
    }
    Ok(json!({"ok":true}))
}
pub(super) fn stop(g: &mut Shared) {
    g.search.cancel();
    if g.search.initialized {
        if let Err(e) = g.vault.records(interrupt) {
            g.search.error = e;
            g.search.initialized = false;
        }
    }
}
// Restoring a legacy archive keeps local discovery data. An old schedule
// must be explicitly selected and authorized again after a profile change.
pub(super) fn disable_plans(tx: &Records) -> Res<()> {
    source_pool::revoke_all(tx)?;
    let present: bool = tx.db.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='search_sources_v1')",
        [], |row| row.get(0)
    ).map_err(sql)?;
    if present {
        for mut s in sources(tx)? {
            if s.enabled {
                s.enabled = false;
                s.next_at.clear();
                s.due = 0;
                s.save(tx)?;
            }
        }
    }
    Ok(())
}
// Keep the legacy search_provider operation on its own route.
pub(super) fn handles(name: &str) -> bool {
    matches!(
        name,
        "search_status"
            | "search_results"
            | "search_capture"
            | "search_companies"
            | "search_lifecycle"
            | "search_packs"
            | "search_decision"
            | "search_employers"
            | "search_notice_parse"
            | "search_notice_evidence"
            | "search_import"
            | "search_arm"
            | "search_pause"
            | "search_start"
            | "search_add"
            | "search_config"
            | "search_accept"
            | "search_accept_batch"
            | "search_history"
            | "search_save_strategy"
            | "search_remove_strategy"
            | "search_extension_set"
            | "search_extension_restore"
    )
}

pub(super) fn dispatch(host: &Host, v: &Value) -> Res<Value> {
    let mut g = host.access()?;
    let op = get(v, "op")?;
    // Preview is read-only, even before the first search. Decode attachments
    // outside the vault lock and discard the result if the session changed.
    if matches!(op, "search_notice_parse" | "search_notice_evidence") {
        let session = g.session.clone();
        drop(g);
        let preview = if op == "search_notice_parse" {
            notices::handle(v)
        } else {
            announcement_evidence::handle(v)
        }?;
        drop(host.same_session(&session)?);
        return Ok(preview);
    }
    let rows = if op == "search_capture" && v["kind"] == "notice" {
        let session = g.session.clone();
        drop(g);
        let rows = capture::notice_rows(v)?;
        g = host.same_session(&session)?;
        Some(rows)
    } else {
        None
    };
    if !g.search.initialized {
        g.vault.records(init)?;
        g.search.initialized = true;
    }
    match op {
        "search_status" => {
            let mut snap = g.vault.records(status)?;
            snap["armed"] = json!(g.search.timer.is_some());
            snap["running"] = json!(g.search.active.is_some());
            snap["error"] = json!(g.search.error);
            return Ok(snap);
        }
        "search_results" => {
            let closed = capture::Closed::read(&g.vault.state);
            let rules = g.vault.state.rules.clone();
            let mut page = g.vault.records(|tx| {
                let index = lifecycle::Index::read(tx)?;
                let ignored = capture::daily_ignored(tx)?;
                catalog::list_with_rules(
                    tx,
                    v,
                    &|name, url, item| {
                        index.blocked(name, url)
                            || closed.contains(name, url, item)
                            || !ignored.is_empty() && ignored.contains(&hash(url.as_bytes()))
                    },
                    &rules,
                )
            })?;
            for item in page["items"].as_array_mut().ok_or("岗位列表无效")? {
                quality::catalog(item, &g.vault.state);
            }
            return Ok(page);
        }
        "search_decision" => return g.vault.records(|tx| catalog::decision(tx, v)),
        "search_packs" => return g.vault.records(|tx| packs::handle(tx, v)),
        "search_employers" => {
            let closed = capture::Closed::read(&g.vault.state);
            return g.vault.records(|tx| capture::employers(tx, &closed));
        }
        "search_companies" => return g.vault.records(|tx| lifecycle::handle(tx, v)),
        "search_lifecycle" => {
            if g.task
                .as_ref()
                .is_some_and(|t| t.active() && t.info()["kind"] == "feeds")
            {
                return Err("请先停止旧版公开来源采集，再调整企业范围".into());
            }
            let result = g.vault.records(|tx| {
                let result = lifecycle::handle(tx, v)?;
                source_pool::revoke_blocked(tx)?;
                Ok(result)
            })?;
            if g.search.active.is_some() {
                stop(&mut g);
            } else {
                g.search.disarm();
            }
            return Ok(result);
        }
        "search_capture" => return capture::save(&mut g, v, rows),
        "search_history" => return g.vault.records(|tx| catalog::history(tx, get(v, "id")?)),
        "search_save_strategy" | "search_remove_strategy" => {
            return g.vault.records(|tx| strategy(tx, v))
        }
        "search_import" => {
            let closed = capture::Closed::read(&g.vault.state);
            g.vault.records(|tx| {
                let index = lifecycle::Index::read(tx)?;
                let ignored = capture::daily_ignored(tx)?;
                catalog::check_import(tx, v, &|name, url, item| {
                    index.blocked(name, url)
                        || closed.contains(name, url, item)
                        || !ignored.is_empty() && ignored.contains(&hash(url.as_bytes()))
                })
            })?;
            return catalog::import(&mut g.vault, v);
        }
        "search_pause" => stop(&mut g),
        "search_extension_set" | "search_extension_restore" => {
            let id = get(v, "id")?;
            if g.task
                .as_ref()
                .is_some_and(|task| task.active() && task.info()["kind"] == "feeds")
            {
                return Err("请先停止旧版公开来源采集，再变更扩展配置".into());
            }
            let change = g.vault.records(|tx| {
                let change = extensions::update(tx, v)?;
                if !change.enabled {
                    source_pool::revoke_blocked(tx)?;
                }
                Ok(change)
            })?;
            if !change.enabled {
                if let Some(batch) = &g.search.active {
                    batch.cancel(id);
                }
            }
            let disarmed = change.disarm && g.search.timer.is_some();
            if disarmed {
                g.search.disarm();
            }
            return Ok(
                json!({"ok":true,"id":id,"enabled":change.enabled,"revision":change.revision,"disarmed":disarmed}),
            );
        }
        "search_arm" => {
            if v["armed"] == false {
                g.search.disarm();
            } else {
                if v["armed"] != true || v["consent"] != true {
                    return Err("请先确认本次解锁期间的定时范围".into());
                }
                if g.vault.records(scheduled)?.is_empty() {
                    return Err("还没有可定时检查的来源".into());
                }
                if g.search.timer.is_none() {
                    let timer = Arc::new(AtomicBool::new(false));
                    let weak = Arc::downgrade(&host.inner);
                    let flag = timer.clone();
                    std::thread::Builder::new()
                        .name("jobdesk-schedule".into())
                        .spawn(move || clock(weak, flag))
                        .map_err(|_| "定时器未启动")?;
                    g.search.timer = Some(timer);
                }
            }
        }
        _ if g.search.active.is_some() => return Err("请等待本轮结束或先暂停采集".into()),
        "search_start" => {
            if v["consent"] != true {
                return Err("请先核对本轮公开入口".into());
            }
            if !matches!(get(v, "mode")?, "probe" | "resume" | "full") {
                return Err("请核对采集方式".into());
            }
            let list = g.vault.records(|tx| pick(tx, v))?;
            launch(&mut g, Arc::downgrade(&host.inner), list, get(v, "mode")?)?;
        }
        _ => {
            let out = g.vault.records(|tx| configure(tx, v))?;
            if op == "search_config" {
                g.search.disarm();
            }
            return Ok(out);
        }
    }
    Ok(json!({"ok":true}))
}
type WeakHost = Weak<Mutex<Shared>>;
fn clock(weak: WeakHost, timer: Arc<AtomicBool>) {
    while !timer.load(Ordering::Acquire) {
        {
            let Some(inner) = weak.upgrade() else { return };
            let Ok(mut g) = inner.lock() else { return };
            if g.locked || timer.load(Ordering::Acquire) {
                return;
            }
            if g.search.active.is_none() {
                let result = g.vault.records(scheduled).and_then(|sources| {
                    let now = Local::now().timestamp();
                    let due = sources
                        .into_iter()
                        .filter(|s| s.due <= now)
                        .collect::<Vec<_>>();
                    if !due.is_empty() {
                        launch(&mut g, weak.clone(), due, "scheduled")?;
                    }
                    Ok(())
                });
                if let Err(e) = result {
                    g.search.error = e;
                    g.search.timer = None;
                    return;
                }
            }
        }
        for _ in 0..30 {
            if timer.load(Ordering::Acquire) {
                return;
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    }
}

fn launch(g: &mut Shared, weak: WeakHost, mut list: Vec<Source>, mode: &str) -> Res<()> {
    if !matches!(mode, "full" | "resume" | "probe" | "scheduled") {
        return Err("请选择采集方式".into());
    }
    let probe = mode == "probe";
    let signal = g.vault.records(|tx| {
        if mode == "scheduled" {
            source_pool::retain_scheduled(tx, &mut list)?;
            if list.is_empty() {
                return Ok(None);
            }
        }
        let batch = Batch::authorize(tx, &list)?;
        for s in &mut list {
            let resumable = matches!(
                s.state.as_str(),
                "paused" | "blocked" | "failed" | "ready" | "partial"
            );
            if mode == "resume" && !resumable {
                return Err("此来源没有可接续的断点".into());
            }
            if !probe
                && (mode == "full"
                    || !resumable
                    || s.run.is_empty()
                    || (s.total > 0 && s.checked >= s.total)
                    || (s.state == "partial" && s.next.is_empty()))
            {
                s.reset();
            }
            let mut staged = s.clone();
            staged.state = "ready".into();
            staged.save(tx)?;
        }
        Ok(Some(Arc::new(batch)))
    })?;
    let Some(signal) = signal else {
        return Ok(());
    };
    let flag = signal.clone();
    let res = std::thread::Builder::new()
        .name("jobdesk-discovery".into())
        .spawn(move || {
            let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                cycle(&weak, &flag, list, probe)
            }))
            .unwrap_or_else(|_| Err("本轮采集意外停止，已保存上次断点".into()));
            if let Some(inner) = weak.upgrade() {
                if let Ok(mut g) = inner.lock() {
                    if g.search
                        .active
                        .as_ref()
                        .is_some_and(|a| Arc::ptr_eq(a, &flag))
                    {
                        g.search.active = None;
                        if let Err(message) = run {
                            stop(&mut g);
                            g.search.error = message;
                        }
                    }
                }
            }
        });
    if res.is_err() {
        g.vault.records(interrupt)?;
        return Err("无法启动后台搜岗".into());
    }
    g.search.active = Some(signal);
    g.search.error.clear();
    Ok(())
}
fn cycle(weak: &WeakHost, batch: &Batch, list: Vec<Source>, probe: bool) -> Res<()> {
    let mut queue = VecDeque::from(list);
    while !queue.is_empty() {
        // Two distinct hosts at once. A single origin never receives parallel requests.
        let mut group = vec![queue.pop_front().ok_or("来源队列为空")?];
        let first = feeds::check_web_link(&group[0].url)?;
        if let Some(i) = queue
            .iter()
            .position(|x| feeds::check_web_link(&x.url).is_ok_and(|u| u.origin() != first.origin()))
        {
            group.push(queue.remove(i).unwrap());
        }
        let group = {
            let Some(inner) = weak.upgrade() else {
                return Ok(());
            };
            let mut g = inner.lock().map_err(|_| "资料已保护")?;
            if g.locked {
                return Ok(());
            }
            let mut pending = Vec::new();
            for s in group {
                let stop = batch.token(&s)?;
                if !stop.load(Ordering::Acquire) {
                    pending.push((s, stop));
                }
            }
            if pending.is_empty() {
                continue;
            }
            g.vault.records(|tx| {
                for (s, _) in &pending {
                    let mut busy = s.clone();
                    busy.state = "running".into();
                    busy.save(tx)?;
                }
                Ok(())
            })?;
            pending
        };
        let next = std::thread::scope(|scope| {
            let tasks = group
                .into_iter()
                .map(|(source, stop)| {
                    scope.spawn(move || -> Res<Option<Source>> {
                        let start = Instant::now();
                        let result = public_search::read_page(&source.request(probe), stop);
                        let seconds = start.elapsed().as_secs();
                        let Some(inner) = weak.upgrade() else {
                            return Ok(None);
                        };
                        let mut g = inner.lock().map_err(|_| "资料已保护")?;
                        if g.locked || stop.load(Ordering::Acquire) {
                            return Ok(None);
                        }
                        let page = result.and_then(|out| {
                            let rules = g.vault.state.rules.clone();
                            g.vault.records(|tx| {
                                commit_with_rules(tx, source.clone(), out, probe, seconds, &rules)
                            })
                        });
                        match page {
                            Ok(s) => Ok(s),
                            Err(msg) => {
                                g.vault.records(|tx| fail(tx, source, &msg, seconds))?;
                                Ok(None)
                            }
                        }
                    })
                })
                .collect::<Vec<_>>();
            tasks
                .into_iter()
                .map(|h| h.join().map_err(|_| "采集线程中断")?)
                .collect::<Res<Vec<_>>>()
        })?;
        queue.extend(next.into_iter().flatten());
        if !queue.is_empty() {
            std::thread::sleep(Duration::from_millis(650));
        }
    }
    Ok(())
}
fn fail(tx: &Records, mut s: Source, msg: &str, seconds: u64) -> Res<()> {
    s.error = msg.chars().take(220).collect();
    let blocked = has(
        msg,
        &[
            "401",
            "403",
            "405",
            "429",
            "登录",
            "验证",
            "权限",
            "受限",
            "受阻",
            "拒绝",
            "拦截",
            "访问限制",
        ],
    );
    s.state = if blocked { "blocked" } else { "failed" }.into();
    s.failures = s.failures.saturating_add(1);
    if blocked || s.failures >= 3 {
        s.enabled = false;
        s.verified = false;
    }
    s.schedule(lifecycle::Index::read(tx)?.hours(&s) * 3600 * (1 << s.failures.min(3)));
    s.save(tx)?;
    if blocked || s.failures >= 3 {
        source_pool::revoke_blocked(tx)?;
    }
    log(
        tx,
        json!({"at":now(),"source":format!("{} · {}",s.name,s.adapter),"page":s.page,"read":0,"added":0,"changed":0,"duplicate":0,"state":s.state,"note":s.error,"seconds":seconds}),
    )
}
#[cfg(test)]
fn commit(tx: &Records, s: Source, out: Output, probe: bool, seconds: u64) -> Res<Option<Source>> {
    commit_with_rules(tx, s, out, probe, seconds, &Rules::default())
}

fn commit_with_rules(
    tx: &Records,
    mut s: Source,
    mut out: Output,
    probe: bool,
    seconds: u64,
    rules: &Rules,
) -> Res<Option<Source>> {
    let listing = public_search::inventory().validate_coverage(&s.url, &out)?;
    let p = &mut out.page;
    let page = if probe { 1 } else { s.page };
    let n = p.jobs.len() as u64;
    text_check(&p.scope, 180)?;
    if p.scope.is_empty() || p.jobs.len() > 500 || p.missing > p.jobs.len() {
        return Err("采集器返回了异常字段".into());
    }
    catalog::sanitize(&mut p.jobs)?;
    let index = lifecycle::Index::read(tx)?;
    if index.blocked(&s.name, &s.url) {
        return Err("企业已暂停或退出".into());
    }
    p.jobs.retain(|j| {
        !index.blocked(
            j["company"].as_str().unwrap_or_default(),
            j["source"].as_str().unwrap_or_default(),
        )
    });
    let mut more = false;
    let mut note;
    let mut d = Delta::default();
    if listing {
        if !s.last_complete_scope.is_empty() && s.last_complete_scope != p.scope {
            return Err("官网招聘栏目已改变，请核实并登记对应栏目地址。未标记下架".into());
        }
        if p.offset != if probe { 0 } else { s.checked }
            || p.total < p.offset.saturating_add(n)
            || (n == 0 && p.total != 0)
            || (!probe && s.page > 1 && (s.total != p.total || s.scope != p.scope))
        {
            return Err("清单总数、范围或页码有变化，已停止。请重新全量核对".into());
        }
        more = p.total > p.offset + n;
    } else if !out.next.is_empty() {
        let u = feeds::check_web_link(&out.next)?;
        if u.origin() != feeds::check_web_link(&s.url)?.origin()
            || u.fragment().is_some()
            || s.url == out.next
            || s.next == out.next
            || s.visited.contains(&hash(out.next.as_bytes()))
        {
            return Err("无效或重复的续页地址，已保留断点".into());
        }
        more = true;
    }
    let discovered_only = n == 0 && !listing && !out.discovered.is_empty();
    if probe && n != 0 && p.jobs.is_empty() {
        return Err("首页岗位均属于已暂停或退出企业，未通过试采".into());
    }
    if discovered_only {
        s.state = "partial".into();
        s.verified = false;
        s.enabled = false;
        s.error = "只发现候选入口，请到新发现核对".into();
        note = s.error.clone();
        more = false;
    } else if probe {
        if n == 0 {
            return Err("试采未取得有效岗位，需核对入口".into());
        }
        let sample = p
            .jobs
            .iter()
            .take(3)
            .filter_map(|j| j["title"].as_str())
            .collect::<Vec<_>>()
            .join("、");
        note = format!("首页试采通过，未入库。样例 {sample}");
        if s.run.is_empty() {
            s.state = "idle".into();
        } else if matches!(s.state.as_str(), "failed" | "blocked") {
            s.state = "paused".into();
        }
    } else {
        let complete = listing && !more;
        if complete {
            s.last_complete_scope = p.scope.clone();
        }
        d = catalog::ingest(
            tx,
            ObservedPage {
                source: &s.id,
                base: &s.url,
                run: &s.run,
                items: &p.jobs,
                coverage: if complete {
                    Coverage::CompleteListing
                } else {
                    Coverage::Observations
                },
            },
        )?;
        s.checked += n;
        s.matched |= p
            .jobs
            .iter()
            .any(|item| eligibility::evaluate_item(item, rules).recommend);
        if complete {
            lifecycle::record(tx, &s, s.checked > 0, s.matched)?;
        }
        s.total = if listing { p.total } else { 0 };
        s.scope = p.scope.clone();
        if !s.next.is_empty() {
            s.visited.push(hash(s.next.as_bytes()));
        }
        s.next = out.next;
        s.state = if more {
            "ready"
        } else if complete {
            "complete"
        } else {
            "partial"
        }
        .into();
        note = if listing {
            format!("{}，已查 {} / {}。", s.scope, s.checked, s.total)
        } else {
            format!("已读取 {}，仅统计当前公开页面，未确认全站覆盖。", s.scope)
        };
        if more {
            s.page = s.page.checked_add(1).ok_or("页码异常")?;
        }
    }
    if p.missing > 0 {
        note += &format!(" 其中 {} 条详情待核。", p.missing);
    }
    if !out.discovered.is_empty() {
        let mut known = sources(tx)?
            .into_iter()
            .map(|x| x.id)
            .collect::<HashSet<_>>();
        for (name, url) in out.discovered.into_iter().take(10) {
            if let Ok(mut found) = Source::make(
                &json!({"url":url,"name":s.name,"category":s.category,"tags":format!("入口 · {name}")}),
            ) {
                if !index.blocked(&found.name, &found.url) && known.insert(found.id.clone()) {
                    found.state = "candidate".into();
                    found.save(tx)?;
                }
            }
        }
    }
    if probe || !more {
        if !discovered_only && (probe || listing) {
            s.verified = true;
        }
        if n > 0 || listing {
            s.last_success = now();
        }
        s.failures = 0;
        if !discovered_only {
            s.error.clear();
        }
        s.schedule(lifecycle::Index::read(tx)?.hours(&s) * 3600);
    }
    s.save(tx)?;
    log(
        tx,
        json!({"at":now(),"source":format!("{} · {}",s.name,s.adapter),"page":page,"read":n,"added":d.added,"changed":d.changed,"duplicate":d.duplicate,"state":if probe&&!discovered_only{"complete"}else{&s.state},"note":note,"seconds":seconds}),
    )?;
    Ok((more && !probe).then_some(s))
}
