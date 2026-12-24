//! Shared endpoint inventory, consent and page scheduling. No I/O with
//! recruiting sites here. All writes use the caller's encrypted transaction.
//! Session timer permissions never grant unattended daily access.
use super::{extensions, lifecycle, source_key, sources, Policy, Source};
use crate::{
    catalog::sql,
    contracts::source_v1::{Output, Request, VERSION},
    domain::{hash, normalize, Res},
    feeds, public_search,
    vault::Records,
};
use chrono::Local;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashSet};

mod coverage;
mod identity;
mod progress;
mod registry;
#[cfg(test)]
mod tests;

pub(super) use coverage::coverage;
pub(super) use identity::{aliases, blocked, company_id};
pub(super) use progress::{pause, record};
pub(super) use registry::presets;
use registry::{Entry, Registry};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Target {
    pub id: String,
    pub company_id: String,
    pub company: String,
    pub name: String,
    pub url: String,
    pub driver: String,
    pub page: u32,
    pub next: String,
    pub legacy: bool,
    pub enabled: bool,
    pub paused: bool,
    version: u64,
}

impl Target {
    pub fn request(&self) -> Request {
        Request {
            v: VERSION,
            name: self.company.clone(),
            url: self.url.clone(),
            page: self.page,
            next: self.next.clone(),
        }
    }
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct Cursor {
    page: u32,
    next: String,
    scope: String,
    total: u64,
    checked: u64,
    drifted: bool,
    visited: BTreeSet<String>,
    posts: BTreeSet<String>,
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct State {
    enabled: Option<bool>,
    version: u64,
    cursor: Cursor,
    stamp: String,
    last_daily: i64,
    last_timer: i64,
    retry_at: i64,
    failures: u32,
    paused: bool,
    unmatched: u32,
    status: String,
    reason: String,
    read: u64,
    attempted_page: u32,
    cycle_complete: bool,
}

fn init(tx: &Records) -> Res<()> {
    lifecycle::init(tx)?;
    extensions::init(tx)?;
    tx.db
        .execute_batch(
            "CREATE TABLE IF NOT EXISTS search_pool_v1(id TEXT PRIMARY KEY, data BLOB NOT NULL);",
        )
        .map_err(sql)
}

impl State {
    fn load(tx: &Records, id: &str) -> Res<Self> {
        let bytes: Option<Vec<u8>> = tx
            .db
            .query_row("SELECT data FROM search_pool_v1 WHERE id=?1", [id], |row| {
                row.get(0)
            })
            .optional()
            .map_err(sql)?;
        match bytes {
            None => Ok(Self::default()),
            Some(raw) => tx.read(&format!("search:pool:v1:{id}"), &raw),
        }
    }

    fn save(&self, tx: &Records, id: &str) -> Res<()> {
        let raw = tx.seal(&format!("search:pool:v1:{id}"), self)?;
        tx.db
            .execute(
                "INSERT INTO search_pool_v1(id,data) VALUES(?1,?2)
             ON CONFLICT(id) DO UPDATE SET data=excluded.data",
                params![id, raw],
            )
            .map_err(sql)?;
        Ok(())
    }

    fn change_access(&mut self, enabled: bool) -> Res<()> {
        self.version = self.version.checked_add(1).ok_or("入口授权版本异常")?;
        self.enabled = Some(enabled);
        if enabled {
            self.paused = false;
            self.failures = 0;
            self.reason.clear();
            self.retry_at = 0;
        } else {
            // Turning daily off must not clear a restriction that is also
            // protecting a separately armed session timer.
            self.cursor = Cursor::default();
            self.unmatched = 0;
            self.status.clear();
            self.read = 0;
            self.cycle_complete = false;
        }
        Ok(())
    }

    fn due(&self, entry: &Entry, book: &Registry, at: i64) -> bool {
        if self.paused || self.retry_at > at {
            return false;
        }
        let source = entry.registered.as_ref().unwrap_or(&entry.base);
        let hours = book.index.hours(source);
        // An in-flight session read or a recent session batch wins. Neither a
        // probe nor enabling the session timer alone constitutes a read.
        if matches!(
            source.state.as_str(),
            "ready" | "running" | "paused" | "candidate"
        ) || (self.last_timer > 0 && at < self.last_timer.saturating_add(hours * 3600))
        {
            return false;
        }
        if source.state == "failed" && source.due > at {
            return false;
        }
        // A normal 09:30 run should not slip a day due to clock drift. Honour
        // longer user intervals, observe/sleep rules and complete-list evidence.
        let quiet_days = match self.unmatched {
            0..=2 => 0,
            3..=5 => 2,
            _ => 7,
        };
        let gap = if hours > 24 { hours * 3600 } else { 0 };
        self.last_daily == 0 || at >= self.last_daily.saturating_add(gap.max(quiet_days * 86400))
    }
}

pub(super) fn targets(tx: &Records) -> Res<Vec<Target>> {
    let book = Registry::read(tx)?;
    let mut out = Vec::new();
    for (id, e) in &book.rows {
        if e.legacy || e.registered.is_some() {
            if let Some(t) = e.target(&book, &State::load(tx, id)?) {
                out.push(t);
            }
        }
    }
    out.sort_by(|a, b| b.legacy.cmp(&a.legacy).then(a.name.cmp(&b.name)));
    Ok(out)
}

pub(super) fn set_enabled(tx: &Records, name: &str, enabled: bool) -> Res<()> {
    let book = Registry::read(tx)?;
    let mut found = None;
    for (id, e) in &book.rows {
        if !e.legacy && e.registered.is_none() {
            continue;
        }
        if e.target(&book, &State::default())
            .is_some_and(|t| t.name == name)
        {
            if found.is_some() {
                return Err("来源名称有重叠，请刷新后核实".into());
            }
            found = Some((id, e));
        }
    }
    let (id, e) = found.ok_or("该入口不存在或尚未通过试采")?;
    if enabled && e.forbidden(&book) {
        return Err("来源已退出或被限制，请先核实来源与扩展".into());
    }
    let mut state = State::load(tx, id)?;
    state.change_access(enabled)?;
    state.save(tx, id)
}

// One list page per entrance per run. Reserve the existing daily employers.
// Rotate additional opted-in companies within the initial 30-employer budget.
// This budget is not a claim that the pilot has passed acceptance.
const EMPLOYERS_PER_RUN: usize = 30;

pub(super) fn plan(tx: &Records) -> Res<Vec<Target>> {
    let book = Registry::read(tx)?;
    let at = Local::now().timestamp();
    let mut groups: BTreeMap<(&str, &str), Vec<(i64, Target)>> = BTreeMap::new();
    let mut selected = HashSet::new();
    for (id, e) in &book.rows {
        if !e.legacy && e.registered.is_none() {
            continue;
        }
        let state = State::load(tx, id)?;
        let Some(t) = e.target(&book, &state) else {
            continue;
        };
        if !t.enabled || !state.due(e, &book, at) {
            continue;
        }
        let priority = state
            .last_daily
            .saturating_add(i64::from(state.unmatched.min(6)) * 3600);
        if t.legacy {
            selected.insert(t.company_id.clone());
        }
        let route = book.policy.authorize(&t.url)?;
        groups
            .entry((route, e.tier.as_str()))
            .or_default()
            .push((priority, t));
    }
    // Interleave strata before taking another page from the largest one.
    // Prefer an unseen company to an equally placed, recently read one.
    let mut queue: Vec<_> = groups
        .into_values()
        .flat_map(|mut group| {
            group.sort_by_key(|(at, _)| *at);
            group.into_iter().enumerate()
        })
        .collect();
    queue.sort_by_key(|(round, (at, _))| (*round, *at));
    let mut out = Vec::new();
    for (_, (_, t)) in queue {
        if selected.len() < EMPLOYERS_PER_RUN || selected.contains(&t.company_id) {
            selected.insert(t.company_id.clone());
            out.push(t);
        }
    }
    Ok(out)
}

pub(super) fn claim(tx: &Records, t: &Target, stamp: &str) -> Res<bool> {
    if stamp.is_empty() || stamp.len() > 96 {
        return Err("每日批次无效".into());
    }
    let book = Registry::read(tx)?;
    let Some(e) = book.rows.get(&t.id) else {
        return Ok(false);
    };
    let mut state = State::load(tx, &t.id)?;
    let at = Local::now().timestamp();
    if !t.enabled
        || state.stamp == stamp
        || !state.due(e, &book, at)
        || e.target(&book, &state).as_ref() != Some(t)
    {
        return Ok(false);
    }
    state.stamp = stamp.to_owned();
    state.last_daily = at;
    state.status = "reading".into();
    state.attempted_page = t.page;
    state.read = 0;
    state.cycle_complete = false;
    state.save(tx, &t.id)?;
    Ok(true)
}

pub(super) fn retain_scheduled(tx: &Records, list: &mut Vec<Source>) -> Res<()> {
    let book = Registry::read(tx)?;
    let at = Local::now().timestamp();
    let mut seen = HashSet::new();
    let mut allowed = Vec::new();
    for s in list.drain(..) {
        if !s.enabled
            || !s.verified
            || !s.auto()
            || s.due > at
            || matches!(s.state.as_str(), "blocked" | "running" | "ready")
        {
            continue;
        }
        let id = source_key(feeds::check_web_link(&s.url)?);
        if book.rows.get(&id).is_none_or(|e| {
            e.forbidden(&book)
                || e.registered.as_ref().is_none_or(|r| {
                    r.id != s.id || !r.enabled || !r.verified || r.due > at || !r.auto()
                })
        }) || !seen.insert(id.clone())
        {
            continue;
        }
        let mut state = State::load(tx, &id)?;
        let last = state.last_daily.max(state.last_timer);
        if state.paused
            || state.retry_at > at
            || (last > 0 && at < last.saturating_add(book.index.hours(&s) * 3600))
        {
            continue;
        }
        state.last_timer = at;
        state.save(tx, &id)?;
        allowed.push(s);
    }
    *list = allowed;
    Ok(())
}

fn revoke(tx: &Records, all: bool) -> Res<()> {
    let book = Registry::read(tx)?;
    let mut ids: HashSet<String> = book
        .rows
        .iter()
        .filter(|(_, e)| e.legacy)
        .map(|(id, _)| id.clone())
        .collect();
    let mut stmt = tx
        .db
        .prepare("SELECT id FROM search_pool_v1")
        .map_err(sql)?;
    for id in stmt.query_map([], |r| r.get::<_, String>(0)).map_err(sql)? {
        ids.insert(id.map_err(sql)?);
    }
    for id in ids {
        let entry = book.rows.get(&id);
        if all
            || entry.is_none_or(|e| {
                e.forbidden(&book)
                    || (!e.legacy
                        && !e
                            .registered
                            .as_ref()
                            .is_some_and(|s| s.verified && s.auto()))
            })
        {
            let mut state = State::load(tx, &id)?;
            state.change_access(false)?;
            state.save(tx, &id)?;
        }
    }
    Ok(())
}

pub(super) fn revoke_blocked(tx: &Records) -> Res<()> {
    revoke(tx, false)
}
pub(super) fn revoke_all(tx: &Records) -> Res<()> {
    revoke(tx, true)
}
