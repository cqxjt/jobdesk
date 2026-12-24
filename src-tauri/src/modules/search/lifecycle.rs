//! Company-wide choices and per-source observations. All writes participate in
//! the caller's transaction. A choice here never grants collection permission.
use super::*;
use rusqlite::OptionalExtension;
use std::collections::{BTreeMap, HashMap};

const DAY: i64 = 86_400;

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Phase {
    Priority,
    Active,
    Observe,
    Sleep,
    Cooldown,
    Excluded,
    Blocked,
    Archive,
    Delete,
}

impl Phase {
    fn interval(self) -> Option<i64> {
        match self {
            Self::Priority => Some(6),
            Self::Active => Some(24),
            Self::Observe => Some(168),
            Self::Sleep => Some(720),
            _ => None,
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Rule {
    name: String,
    phase: Phase,
    reason: String,
    until: i64,
    // Source IDs are canonical URL hashes, also protecting against relabeling.
    ids: Vec<String>,
}

impl Rule {
    fn expired(&self, at: i64) -> bool {
        self.phase == Phase::Cooldown && self.until <= at
    }
}

#[derive(Serialize, Deserialize, Default)]
struct Activity {
    first: i64,
    last: i64,
    last_job: i64,
    last_match: i64,
}

impl Activity {
    fn note(&mut self, at: i64, active_jobs: bool, matched: bool) {
        if self.first == 0 {
            self.first = at;
        }
        self.last = at;
        if active_jobs || matched {
            self.last_job = at;
        }
        if matched {
            self.last_match = at;
        }
    }

    // Outages, partial pages and the mere passage of time cannot lower frequency.
    fn minimum(&self) -> i64 {
        if self.last.saturating_sub(self.last_job.max(self.first)) >= 90 * DAY {
            720
        } else if self.last.saturating_sub(self.last_match.max(self.first)) >= 30 * DAY {
            168
        } else {
            0
        }
    }
}

#[derive(Serialize, Deserialize)]
enum Entry {
    Company(Rule),
    Observation(Activity),
    // Replace all source metadata with the URL hash and, for the last
    // entrance only, the normalized company hash. Never retain name or reason.
    Removed {
        company: Option<String>,
        // Pre-0.6 sources may have hashed an unnormalized tracking URL.
        canonical: Option<String>,
    },
}

pub(super) fn init(tx: &Records) -> Res<()> {
    tx.db
        .execute_batch(
            "CREATE TABLE IF NOT EXISTS search_lifecycle_v1(
            id TEXT PRIMARY KEY NOT NULL, data BLOB NOT NULL);",
        )
        .map_err(sql)
}

fn company_key(name: &str) -> String {
    format!("company:{}", hash(normalize(name).as_bytes()))
}

fn canonical_id(s: &Source) -> Res<String> {
    Ok(source_key(feeds::check_web_link(&s.url)?))
}

fn aad(key: &str) -> String {
    format!("search:lifecycle:v1:{key}")
}

fn put(tx: &Records, key: &str, entry: Entry) -> Res<()> {
    tx.db
        .execute(
            "INSERT INTO search_lifecycle_v1(id,data) VALUES(?1,?2)
         ON CONFLICT(id) DO UPDATE SET data=excluded.data",
            params![key, tx.seal(&aad(key), &entry)?],
        )
        .map_err(sql)?;
    Ok(())
}

fn clear(tx: &Records, key: &str) -> Res<()> {
    tx.db
        .execute("DELETE FROM search_lifecycle_v1 WHERE id=?1", [key])
        .map_err(sql)?;
    Ok(())
}

#[derive(Default)]
pub(super) struct Index {
    rules: HashMap<String, Rule>,
    activity: HashMap<String, Activity>,
    removed: HashSet<String>,
    denied_names: HashSet<String>,
    denied_urls: HashSet<String>,
}

impl Index {
    pub(super) fn read(tx: &Records) -> Res<Self> {
        let mut index = Self::default();
        let at = Local::now().timestamp();
        let mut stmt = tx
            .db
            .prepare("SELECT id,data FROM search_lifecycle_v1")
            .map_err(sql)?;
        let mut rows = stmt.query([]).map_err(sql)?;
        while let Some(row) = rows.next().map_err(sql)? {
            let key: String = row.get(0).map_err(sql)?;
            let raw: Vec<u8> = row.get(1).map_err(sql)?;
            match tx.read::<Entry>(&aad(&key), &raw)? {
                Entry::Company(rule) if key == company_key(&rule.name) => {
                    if rule.phase.interval().is_none() && !rule.expired(at) {
                        index.denied_names.insert(key.clone());
                        index.denied_urls.extend(rule.ids.iter().cloned());
                    }
                    index.rules.insert(key, rule);
                }
                Entry::Observation(activity) if key.len() == 64 => {
                    index.activity.insert(key, activity);
                }
                Entry::Removed { company, canonical } if key.len() == 64 => {
                    index.denied_names.extend(company);
                    index.denied_urls.extend(canonical);
                    index.denied_urls.insert(key.clone());
                    index.removed.insert(key);
                }
                _ => return Err("企业管理记录不一致，请重新核对".into()),
            }
        }
        Ok(index)
    }

    pub(super) fn blocked(&self, name: &str, url: &str) -> bool {
        if !self.denied_names.is_empty()
            && source_pool::aliases(name, url)
                .iter()
                .any(|n| self.denied_names.contains(&company_key(n)))
        {
            return true;
        }
        if self.denied_urls.is_empty() || url.is_empty() {
            return false;
        }
        // Keep this equivalent to Source::make, without resolving any driver.
        url::Url::parse(url.trim()).is_ok_and(|link| self.denied_urls.contains(&source_key(link)))
    }

    pub(super) fn hours(&self, s: &Source) -> i64 {
        let base = self
            .rules
            .get(&company_key(&s.name))
            .and_then(|rule| rule.phase.interval())
            .unwrap_or(if s.hours > 0 { s.hours } else { 24 });
        base.max(self.activity.get(&s.id).map_or(0, Activity::minimum))
    }
}

// Called only by the final, successful complete-listing branch of commit.
// Source.state still describes the preceding page at this point.
pub(super) fn record(tx: &Records, s: &Source, active_jobs: bool, matched: bool) -> Res<()> {
    let raw: Option<Vec<u8>> = tx
        .db
        .query_row(
            "SELECT data FROM search_lifecycle_v1 WHERE id=?1",
            [&s.id],
            |row| row.get(0),
        )
        .optional()
        .map_err(sql)?;
    let mut activity = match raw {
        None => Activity::default(),
        Some(data) => match tx.read::<Entry>(&aad(&s.id), &data)? {
            Entry::Observation(a) => a,
            _ => return Err("该来源已移除，不能更新采集记录".into()),
        },
    };
    activity.note(Local::now().timestamp(), active_jobs, matched);
    put(tx, &s.id, Entry::Observation(activity))
}

fn date(at: i64) -> String {
    chrono::DateTime::from_timestamp(at, 0)
        .filter(|_| at > 0)
        .map(|d| d.with_timezone(&Local).format("%Y-%m-%d %H:%M").to_string())
        .unwrap_or_default()
}

fn companies(tx: &Records, index: &Index, list: Vec<Source>) -> Res<Value> {
    let mut counts = HashMap::new();
    let mut stmt = tx
        .db
        .prepare(
            "SELECT e.source,COUNT(*),SUM(NOT EXISTS(
             SELECT 1 FROM jobs_evidence_v1 x WHERE x.id=e.id AND x.source<>e.source))
         FROM jobs_evidence_v1 e GROUP BY e.source",
        )
        .map_err(sql)?;
    let mut rows = stmt.query([]).map_err(sql)?;
    while let Some(row) = rows.next().map_err(sql)? {
        let id: String = row.get(0).map_err(sql)?;
        counts.insert(
            id,
            (
                row.get::<_, i64>(1).map_err(sql)?,
                row.get::<_, i64>(2).map_err(sql)?,
            ),
        );
    }
    let mut groups: BTreeMap<String, Vec<Source>> = BTreeMap::new();
    for s in list {
        groups.entry(company_key(&s.name)).or_default().push(s);
    }
    for key in index.rules.keys() {
        groups.entry(key.clone()).or_default();
    }
    let at = Local::now().timestamp();
    let mut items = Vec::new();
    for (key, group) in groups {
        let rule = index.rules.get(&key);
        let first = group.first();
        let name = first
            .map(|s| s.name.as_str())
            .or_else(|| rule.map(|r| r.name.as_str()))
            .ok_or("缺少企业名称")?;
        let mut entries = Vec::new();
        for s in &group {
            let a = index.activity.get(&s.id);
            let (jobs, exclusive) = counts.get(&s.id).copied().unwrap_or_default();
            entries.push(json!({
                "id":s.id, "url":s.url, "adapter":s.adapter, "category":s.category,
                "state":s.state, "enabled":s.enabled, "verified":s.verified,
                "hours":index.hours(s), "minimum":a.map_or(0,Activity::minimum),
                "lastComplete":date(a.map_or(0,|a|a.last)),
                "lastJob":date(a.map_or(0,|a|a.last_job)),
                "lastMatch":date(a.map_or(0,|a|a.last_match)),
                "jobs":jobs, "exclusive":exclusive
            }));
        }
        items.push(json!({
            "id":first.map_or("",|s|s.id.as_str()), "name":name,
            "phase":rule.map_or(Phase::Active,|r|r.phase),
            "reason":rule.map_or("",|r|r.reason.as_str()),
            "until":date(rule.map_or(0,|r|r.until)),
            "expired":rule.is_some_and(|r|r.expired(at)),
            "sources":entries
        }));
    }
    let mut removed = index.removed.iter().collect::<Vec<_>>();
    removed.sort_unstable();
    Ok(json!({"total":items.len(),"items":items,"removed":removed}))
}

// Select only the target's evidence. Check for remaining owners after removal
// and never sweep unrelated orphan rows, formal jobs, logs or version history.
fn remove_source(
    tx: &Records,
    source: &Source,
    key: &str,
    mut index: Index,
    siblings: usize,
) -> Res<Value> {
    let id = source.id.as_str();
    let canonical = canonical_id(source)?;
    let targets = {
        let mut stmt = tx
            .db
            .prepare("SELECT id FROM jobs_evidence_v1 WHERE source=?1")
            .map_err(sql)?;
        let rows = stmt
            .query_map([id], |r| r.get::<_, String>(0))
            .map_err(sql)?;
        rows.collect::<rusqlite::Result<Vec<_>>>().map_err(sql)?
    };
    let evidence = tx
        .db
        .execute("DELETE FROM jobs_evidence_v1 WHERE source=?1", [id])
        .map_err(sql)?;
    if evidence != targets.len() {
        return Err("来源证据已变化，请重新核对".into());
    }
    let mut delete = tx
        .db
        .prepare(
            "DELETE FROM jobs_public_v1 WHERE id=?1 AND NOT EXISTS(
            SELECT 1 FROM jobs_evidence_v1 WHERE id=?1)",
        )
        .map_err(sql)?;
    let mut removed = 0;
    for job in targets {
        removed += delete.execute([job]).map_err(sql)?;
    }
    if tx
        .db
        .execute("DELETE FROM search_sources_v1 WHERE id=?1", [id])
        .map_err(sql)?
        != 1
    {
        return Err("来源已变化，请刷新后再试".into());
    }
    if siblings == 0 {
        clear(tx, key)?;
    } else if let Some(mut rule) = index.rules.remove(key) {
        rule.ids.retain(|other| other != &canonical);
        put(tx, key, Entry::Company(rule))?;
    }
    put(
        tx,
        id,
        Entry::Removed {
            company: (siblings == 0).then(|| key.to_owned()),
            canonical: (canonical != id).then_some(canonical),
        },
    )?;
    if evidence > 0 {
        crate::core::events::emit(tx, "catalog_changed", &["M02"], None)?;
    }
    Ok(json!({"ok":true,"removedJobs":removed,"affected":1}))
}

pub(super) fn handle(tx: &Records, v: &Value) -> Res<Value> {
    let index = Index::read(tx)?;
    let list = sources(tx)?;
    match get(v, "op")? {
        "search_companies" => return companies(tx, &index, list),
        "search_lifecycle" => {}
        _ => return Err("未知企业管理操作".into()),
    }
    let phase: Phase = load(v, "phase")?;
    let id = v
        .get("id")
        .map(|_| get(v, "id"))
        .transpose()?
        .unwrap_or_default();
    if phase == Phase::Active && index.removed.contains(id) {
        clear(tx, id)?;
        return Ok(json!({"ok":true,"affected":0,"released":true}));
    }
    let name = if id.is_empty() {
        get(v, "name")?.trim().to_owned()
    } else {
        list.iter()
            .find(|s| s.id == id)
            .ok_or("来源不存在，请刷新后重试")?
            .name
            .clone()
    };
    text_check(&name, 120)?;
    if normalize(&name).is_empty() || name.contains('@') || name.chars().any(char::is_control) {
        return Err("请输入有效的企业名称".into());
    }
    let key = company_key(&name);
    // Keep separate source records and decisions. On exit, also clear timers
    // for verified aliases so that restoring this company never re-arms them.
    if phase.interval().is_none() && phase != Phase::Delete {
        for s in &list {
            if s.enabled
                && company_key(&s.name) != key
                && source_pool::aliases(&s.name, &s.url)
                    .iter()
                    .any(|n| company_key(n) == key)
            {
                let mut disabled = s.clone();
                disabled.enabled = false;
                disabled.due = 0;
                disabled.next_at.clear();
                disabled.save(tx)?;
            }
        }
    }
    let mut group: Vec<_> = list
        .into_iter()
        .filter(|s| company_key(&s.name) == key)
        .collect();
    if phase == Phase::Delete {
        if id.is_empty() || v["confirm"].as_bool() != Some(true) {
            return Err("删除前请再次确认指定的来源及其独有搜索缓存".into());
        }
        let source = group
            .iter()
            .find(|s| s.id == id)
            .ok_or("来源已变化，请刷新后再试")?;
        return remove_source(tx, source, &key, index, group.len() - 1);
    }
    if group.is_empty() && phase.interval().is_some() {
        if phase != Phase::Active || !index.rules.contains_key(&key) {
            return Err("该企业没有独立来源，请先登记入口".into());
        }
        clear(tx, &key)?;
        return Ok(json!({"ok":true,"affected":0}));
    }
    let reason = v
        .get("reason")
        .map(|_| get(v, "reason"))
        .transpose()?
        .unwrap_or_default()
        .trim();
    text_check(reason, 240)?;
    if reason.chars().any(char::is_control) {
        return Err("原因请使用单行文本".into());
    }
    let until = if phase == Phase::Cooldown {
        let days = if v.get("days").is_some() {
            load::<i64>(v, "days")?
        } else {
            90
        };
        if !(1..=3650).contains(&days) {
            return Err("冷却期请填写 1 至 3650 天".into());
        }
        Local::now().timestamp() + days * DAY
    } else {
        0
    };
    let restoring = index
        .rules
        .get(&key)
        .is_some_and(|r| r.phase.interval().is_none());
    for s in &mut group {
        if let Some(hours) = phase.interval() {
            s.hours = hours;
        }
        if restoring || phase.interval().is_none() {
            s.enabled = false;
        }
        if s.enabled {
            let floor = index.activity.get(&s.id).map_or(0, Activity::minimum);
            s.schedule(s.hours.max(floor) * 3600);
        } else {
            s.due = 0;
            s.next_at.clear();
        }
        s.save(tx)?;
    }
    if phase == Phase::Active && reason.is_empty() {
        // A restored default must not override later per-source plan changes.
        clear(tx, &key)?;
    } else {
        let ids = group.iter().map(canonical_id).collect::<Res<Vec<_>>>()?;
        put(
            tx,
            &key,
            Entry::Company(Rule {
                name,
                phase,
                reason: reason.into(),
                until,
                ids,
            }),
        )?;
    }
    Ok(json!({"ok":true,"affected":group.len(),"until":date(until)}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_complete_observations_advance_the_frequency_window() {
        let mut activity = Activity::default();
        activity.note(DAY, false, false);
        activity.note(30 * DAY, false, false);
        assert_eq!(activity.minimum(), 0);
        activity.note(31 * DAY, false, false);
        assert_eq!(activity.minimum(), 168);
        activity.note(91 * DAY, false, false);
        assert_eq!(activity.minimum(), 720);
        activity.note(92 * DAY, true, false);
        assert_eq!(activity.minimum(), 168);
        activity.note(93 * DAY, true, true);
        assert_eq!(activity.minimum(), 0);
    }

    #[cfg(windows)]
    #[test]
    fn restrictions_reach_siblings_and_never_rearm_plans() {
        let dir = tempfile::tempdir().unwrap();
        let mut vault = crate::vault::Vault::open(dir.path()).unwrap();
        vault
            .records(|tx| {
                super::super::init(tx)?;
                let mut a = Source::make(&json!({"name":"测试甲","url":"https://a.example.org/"}))?;
                let mut b =
                    Source::make(&json!({"name":"测试 甲","url":"https://b.example.org/"}))?;
                for s in [&mut a, &mut b] {
                    s.enabled = true;
                    s.verified = true;
                    s.schedule(300);
                    s.save(tx)?;
                }
                for (phase, hours) in [
                    ("priority", 6),
                    ("active", 24),
                    ("observe", 168),
                    ("sleep", 720),
                ] {
                    handle(
                        tx,
                        &json!({"op":"search_lifecycle","id":a.id,"phase":phase}),
                    )?;
                    assert_eq!(Index::read(tx)?.hours(&b), hours);
                }
                for phase in ["cooldown", "excluded", "blocked", "archive"] {
                    handle(
                        tx,
                        &json!({"op":"search_lifecycle","id":a.id,"phase":phase}),
                    )?;
                    let index = Index::read(tx)?;
                    assert!(index.blocked("测试 甲", "https://other.example.org/"));
                    assert!(index.blocked("别名", "https://b.example.org"));
                    assert!(index.blocked("别名", "https://b.example.org/?utm_medium=demo"));
                    assert!(!index.blocked("测试甲分公司", "https://other.example.org/"));
                    handle(
                        tx,
                        &json!({"op":"search_lifecycle","id":b.id,"phase":"active"}),
                    )?;
                    assert!(!Index::read(tx)?.blocked(&a.name, &a.url));
                    for s in sources(tx)?.iter().filter(|s| s.id == a.id || s.id == b.id) {
                        assert!(!s.enabled && s.next_at.is_empty() && s.due == 0);
                    }
                }
                handle(
                    tx,
                    &json!({"op":"search_lifecycle","name":"平台雇主","phase":"excluded"}),
                )?;
                assert!(Index::read(tx)?.blocked("平台雇主", ""));
                handle(
                    tx,
                    &json!({"op":"search_lifecycle","name":"平台雇主","phase":"active"}),
                )?;
                assert!(!Index::read(tx)?.blocked("平台雇主", ""));
                Ok(())
            })
            .unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn cooldown_expiry_unhides_the_company_but_keeps_the_plan_off() {
        let dir = tempfile::tempdir().unwrap();
        let mut vault = crate::vault::Vault::open(dir.path()).unwrap();
        vault
            .records(|tx| {
                super::super::init(tx)?;
                let mut s =
                    Source::make(&json!({"name":"冷却测试","url":"https://cool.example.org/"}))?;
                s.enabled = true;
                s.verified = true;
                s.save(tx)?;
                let before = Local::now().timestamp();
                handle(
                    tx,
                    &json!({"op":"search_lifecycle","id":s.id,"phase":"cooldown"}),
                )?;
                let key = company_key(&s.name);
                let mut rule = Index::read(tx)?.rules.remove(&key).unwrap();
                assert!(
                    (before + 90 * DAY..=Local::now().timestamp() + 90 * DAY).contains(&rule.until)
                );
                rule.until = before - 1;
                put(tx, &key, Entry::Company(rule))?;
                assert!(!Index::read(tx)?.blocked(&s.name, &s.url));
                let snapshot = handle(tx, &json!({"op":"search_companies"}))?;
                let row = snapshot["items"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|entry| entry["id"] == s.id)
                    .unwrap();
                assert_eq!(row["expired"], true);
                assert_eq!(row["sources"][0]["enabled"], false);
                Ok(())
            })
            .unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn deletion_keeps_shared_jobs_and_all_history() {
        let dir = tempfile::tempdir().unwrap();
        let mut vault = crate::vault::Vault::open(dir.path()).unwrap();
        vault
            .records(|tx| {
                super::super::init(tx)?;
                let s = Source::make(&json!({"name":"合成甲","url":"https://test.example.org/"}))?;
                s.save(tx)?;
                let items = [1, 2].map(|i| {
                    json!({"company":"合成甲","title":"示例职位",
                "source":format!("https://test.example.org/jobs/{i}"),"jd":"合成测试岗位"})
                });
                for (source, n) in [(s.id.as_str(), 2), ("second", 1)] {
                    catalog::ingest(
                        tx,
                        ObservedPage {
                            source,
                            base: &s.url,
                            run: "demo",
                            items: &items[..n],
                            coverage: Coverage::Observations,
                        },
                    )?;
                }
                let mut cmd = json!({"op":"search_lifecycle","id":s.id,"phase":"delete"});
                assert!(handle(tx, &cmd).is_err());
                assert_eq!(catalog::totals(tx)?.0, 2);
                let snapshot = handle(tx, &json!({"op":"search_companies"}))?;
                let row = snapshot["items"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|entry| entry["id"] == s.id)
                    .unwrap();
                assert_eq!(row["sources"][0]["jobs"], 2);
                assert_eq!(row["sources"][0]["exclusive"], 1);
                cmd["confirm"] = json!(true);
                assert_eq!(handle(tx, &cmd)?["removedJobs"], 1);
                assert_eq!(catalog::totals(tx)?.0, 1);
                let count: i64 = tx
                    .db
                    .query_row("SELECT COUNT(*) FROM jobs_history_v1", [], |r| r.get(0))
                    .map_err(sql)?;
                assert_eq!(count, 2);
                let index = Index::read(tx)?;
                assert!(index.blocked(&s.name, ""));
                assert!(index.blocked("其他", &s.url));
                handle(
                    tx,
                    &json!({"op":"search_lifecycle","id":s.id,"phase":"active"}),
                )?;
                assert!(!Index::read(tx)?.blocked(&s.name, &s.url));
                assert!(sources(tx)?.iter().all(|row| row.id != s.id));
                // An explicitly registered source can reattach the old version.
                s.save(tx)?;
                catalog::ingest(
                    tx,
                    ObservedPage {
                        source: &s.id,
                        base: &s.url,
                        run: "new",
                        items: &items,
                        coverage: Coverage::Observations,
                    },
                )?;
                assert_eq!(catalog::totals(tx)?.0, 2);
                let versions: i64 = tx
                    .db
                    .query_row("SELECT COUNT(*) FROM jobs_history_v1", [], |r| r.get(0))
                    .map_err(sql)?;
                assert_eq!(versions, 2);
                Ok(())
            })
            .unwrap();
    }
}
