//! Public catalog (M02). A collector cannot write a Job or mutate a previous application.
use crate::{
    contracts::jobs_v1::{Coverage, Delta, ObservedPage},
    domain::*,
    feeds, handoff,
    vault::{Records, Vault},
};
use rusqlite::{params, OptionalExtension};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

#[path = "evidence.rs"]
pub(crate) mod evidence;
#[path = "screening.rs"]
mod screening;
#[cfg(test)]
#[path = "catalog_tests.rs"]
mod tests;

pub(crate) fn sql(_: rusqlite::Error) -> String {
    "搜索索引读写失败，已回滚本次操作".into()
}
pub(crate) fn init(tx: &Records) -> Res<()> {
    tx.db
        .execute_batch(
            "
    CREATE TABLE IF NOT EXISTS jobs_public_v1(
        id TEXT PRIMARY KEY,version INTEGER NOT NULL,stamp TEXT NOT NULL, status TEXT NOT NULL,
        incomplete INTEGER NOT NULL, last_seen TEXT NOT NULL, data BLOB NOT NULL);
    CREATE TABLE IF NOT EXISTS jobs_evidence_v1(
        source TEXT NOT NULL,id TEXT NOT NULL REFERENCES jobs_public_v1(id),run TEXT NOT NULL,
        misses INTEGER NOT NULL DEFAULT 0, original BLOB NOT NULL, PRIMARY KEY(source,id));
    CREATE INDEX IF NOT EXISTS jobs_source_v1 ON jobs_evidence_v1(id,misses);
    CREATE TABLE IF NOT EXISTS jobs_history_v1(
        id TEXT NOT NULL,version INTEGER NOT NULL,data BLOB NOT NULL,at TEXT NOT NULL,PRIMARY KEY(id,version));
    CREATE TABLE IF NOT EXISTS jobs_decisions_v1(
        id TEXT NOT NULL,version INTEGER NOT NULL,data BLOB NOT NULL,PRIMARY KEY(id,version),
        FOREIGN KEY(id,version) REFERENCES jobs_history_v1(id,version));
    ",
        )
        .map_err(sql)?;
    init_identities(tx)
}
fn key(id: &str, version: i64) -> String {
    format!("catalog:{id}:{version}")
}
// Keep job IDs, tenant names and fragment routes. Tracking parameters alone
// must not invalidate a decision or create a new job version.
fn clean_link(mut link: url::Url, legacy: bool) -> url::Url {
    let mut query = link
        .query_pairs()
        .filter(|(k, _)| {
            let key = k.to_ascii_lowercase();
            !key.starts_with("utm_") && !matches!(key.as_str(), "gclid" | "fbclid" | "msclkid")
        })
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect::<Vec<_>>();
    if !legacy {
        // Preserve the order of repeated values for the same parameter.
        query.sort_by(|a, b| a.0.cmp(&b.0));
        if link.path().len() > 1 && link.path().ends_with('/') {
            let path = link.path().trim_end_matches('/').to_owned();
            link.set_path(&path);
        }
    }
    link.set_query(None);
    if !query.is_empty() {
        link.query_pairs_mut().extend_pairs(query);
    }
    link
}
fn stable_link(link: url::Url) -> url::Url {
    clean_link(link, false)
}
fn company_name(item: &Value) -> Res<String> {
    Ok(get(item, "company")?
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect())
}
fn link_id(link: &url::Url, item: &Value, shared: bool, legacy: bool) -> Res<String> {
    let discriminator = if shared {
        let company = if legacy {
            get(item, "company")?.to_owned()
        } else {
            company_name(item)?
        };
        format!(
            "{}|{}|{}|{}",
            company,
            get(item, "title")?,
            item["city"],
            item["batch"]
        )
    } else {
        String::new()
    };
    Ok(hash(format!("{link}|{discriminator}").as_bytes()))
}

// Backfill once inside the caller's transaction. The original ID is also the
// AAD for history, evidence and decisions, so never rename or rewrite it.
fn init_identities(tx: &Records) -> Res<()> {
    let ready: bool = tx.db.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='jobs_identity_v2')",
        [], |r| r.get(0),
    ).map_err(sql)?;
    if ready {
        return Ok(());
    }
    tx.db.execute("CREATE TABLE jobs_identity_v2(canonical TEXT PRIMARY KEY NOT NULL, data BLOB NOT NULL)", []).map_err(sql)?;
    let mut history = tx
        .db
        .prepare(
            "SELECT h.id,h.version,h.data FROM jobs_history_v1 h
         JOIN (SELECT id,MAX(version) AS version FROM jobs_history_v1 GROUP BY id) last
           ON h.id=last.id AND h.version=last.version
         LEFT JOIN jobs_decisions_v1 d ON d.id=h.id AND d.version=h.version
         ORDER BY (d.id IS NOT NULL) DESC,h.id",
        )
        .map_err(sql)?;
    let mut insert = tx
        .db
        .prepare(
            "INSERT OR IGNORE INTO jobs_identity_v2(canonical,data)
         SELECT ?1,?2 WHERE NOT EXISTS(SELECT 1 FROM jobs_history_v1 WHERE id=?1)",
        )
        .map_err(sql)?;
    let mut rows = history.query([]).map_err(sql)?;
    while let Some(row) = rows.next().map_err(sql)? {
        let id: String = row.get(0).map_err(sql)?;
        let version: i64 = row.get(1).map_err(sql)?;
        let raw: Vec<u8> = row.get(2).map_err(sql)?;
        let item: Value = tx.read(&key(&id, version), &raw)?;
        if item["external_id"].is_string() {
            continue;
        }
        let url = feeds::check_web_link(get(&item, "source")?)?;
        let previous = clean_link(url.clone(), true);
        // A historical row lacks the original listing base. Verify the old
        // formula before deciding whether the link represented a shared page.
        let shared = link_id(&previous, &item, true, true)? == id;
        if !shared && link_id(&previous, &item, false, true)? != id {
            continue;
        }
        let canonical = link_id(&stable_link(url), &item, shared, false)?;
        if canonical != id {
            let data = tx.seal(&format!("catalog:identity:v2:{canonical}"), &id)?;
            insert.execute(params![canonical, data]).map_err(sql)?;
        }
    }
    Ok(())
}

fn identity(item: &Value, base: &str) -> Res<String> {
    let link = feeds::check_web_link(get(item, "source")?)?;
    if let Some(native) = item["external_id"].as_str() {
        text_check(native, 96)?;
        if native.is_empty() {
            return Err("职位编号缺失".into());
        }
        return Ok(hash(
            format!(
                "{}|{native}",
                feeds::check_web_link(base)?.origin().ascii_serialization()
            )
            .as_bytes(),
        ));
    }
    let link = stable_link(link);
    let shared = link == stable_link(feeds::check_web_link(base)?)
        || link.path() == "/" && link.query().is_none();
    link_id(&link, item, shared, false)
}
fn fingerprint(item: &Value) -> Res<String> {
    let mut content = item.clone();
    let metadata = content
        .as_object_mut()
        .ok_or("岗位字段无效")?
        .remove("_proof");
    if let Some(proof) = metadata {
        for key in ["code", "common_requirements", "jd"] {
            // A promoted raw row without edits contains the same text twice.
            if key == "jd" && proof["notice"][key] == item[key] {
                continue;
            }
            if let Some(raw) = proof["notice"][key].as_str().filter(|s| !s.is_empty()) {
                content[format!("notice_{key}")] = json!(raw);
            }
        }
    }
    content["company"] = json!(company_name(item)?);
    for key in ["notes", "pay", "source_date", "deadline", "batch", "city"] {
        if content[key] == "" {
            content.as_object_mut().unwrap().remove(key);
        }
    }
    if item["external_id"].is_string() {
        content
            .as_object_mut()
            .ok_or("岗位字段无效")?
            .remove("source");
    } else {
        content["source"] =
            json!(stable_link(feeds::check_web_link(get(item, "source")?)?).as_str());
    }
    Ok(hash(content.to_string().as_bytes()))
}
fn validate(item: &Value) -> Res<Job> {
    let mut public = item.clone();
    if let Some(obj) = public.as_object_mut() {
        obj.remove("external_id");
    }
    let date = public
        .as_object_mut()
        .ok_or("岗位字段不完整")?
        .remove("deadline");
    let mut job = handoff::pasted(&json!([public]).to_string())?.remove(0);
    if let Some(date) = date
        .and_then(|x| x.as_str().map(str::to_owned))
        .filter(|s| !s.is_empty())
    {
        let parsed = chrono::NaiveDateTime::parse_from_str(&date, "%Y-%m-%d %H:%M:%S")
            .map_err(|_| "截止日期无效")?;
        job.deadline = parsed.format("%Y-%m-%d %H:%M:%S").to_string();
    }
    Ok(job)
}
fn redact(text: &str) -> String {
    use std::sync::LazyLock;
    static CONTACT: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"(?i)[a-z0-9_.+-]+@[a-z0-9.-]+|\b1[3-9][0-9]{9}\b").unwrap()
    });
    CONTACT
        .replace_all(text, "［联系方式略］")
        .replace('@', "＠")
        .trim()
        .to_owned()
}
pub(crate) fn sanitize(items: &mut [Value]) -> Res<()> {
    for item in items {
        for (k, v) in item.as_object_mut().ok_or("岗位格式无效")? {
            if k == "external_id" {
                let id = v.as_str().ok_or("职位编号无效")?;
                if id.is_empty()
                    || id.len() > 96
                    || !id
                        .bytes()
                        .all(|x| x.is_ascii_alphanumeric() || matches!(x, b'-' | b'_'))
                {
                    return Err("职位编号格式异常".into());
                }
            } else if k != "source" {
                let text = v.as_str().ok_or("非文本字段")?;
                *v = json!(redact(text));
            }
        }
        validate(item)?;
    }
    Ok(())
}
// Source removal deliberately retains history. Reattach the latest version
// before comparing so a repeated observation neither resets a decision nor
// collides with a previously stored (id, version).
fn reattach(tx: &Records, id: &str) -> Res<Option<(i64, String, bool)>> {
    let archived: Option<(i64, Vec<u8>)> = tx
        .db
        .query_row(
            "SELECT version,data FROM jobs_history_v1 WHERE id=? ORDER BY version DESC LIMIT 1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(sql)?;
    let Some((version, raw)) = archived else {
        return Ok(None);
    };
    let previous: Value = tx.read(&key(id, version), &raw)?;
    let stamp = fingerprint(&previous)?;
    let partial = evidence::partial(&previous);
    tx.db
        .execute(
            "INSERT INTO jobs_public_v1 VALUES(?1,?2,?3,'unchanged',?4,?5,?6)",
            params![id, version, stamp, partial, now(), raw],
        )
        .map_err(sql)?;
    Ok(Some((version, stamp, partial)))
}
#[allow(dead_code)] // Legacy adapters and local regression fixtures.
pub(crate) fn ingest(tx: &Records, page: ObservedPage<'_>) -> Res<Delta> {
    evidence::ingest(tx, page, evidence::Level::Listing)
}
pub(crate) fn totals(tx: &Records) -> Res<(i64, i64, i64)> {
    tx.db.query_row("SELECT COUNT(*),COUNT(*) FILTER(WHERE status='changed'),COUNT(*) FILTER(WHERE status='missing') FROM jobs_public_v1",[],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).map_err(sql)
}
/// A daily observation may not bring back a dismissed catalog item.
pub(crate) fn daily_exits(tx: &Records) -> Res<HashSet<String>> {
    let mut links = HashSet::new();
    if !tx.db.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='jobs_decisions_v1')",[],|r|r.get::<_,bool>(0)).map_err(sql)?{return Ok(links)}
    let mut stmt=tx.db.prepare("SELECT j.id,j.version,j.data FROM jobs_public_v1 j WHERE j.status='missing' OR EXISTS (SELECT 1 FROM jobs_decisions_v1 d WHERE d.id=j.id AND d.version=j.version)").map_err(sql)?;
    let mut rows = stmt.query([]).map_err(sql)?;
    while let Some(row) = rows.next().map_err(sql)? {
        let id: String = row.get(0).map_err(sql)?;
        let v: i64 = row.get(1).map_err(sql)?;
        let bytes: Vec<u8> = row.get(2).map_err(sql)?;
        let item: Value = tx.read(&key(&id, v), &bytes)?;
        for observed in std::iter::once(&item).chain(evidence::sources(tx, &id)?.iter()) {
            if let Some(s) = observed["source"].as_str() {
                links.insert(s.to_owned());
                links.insert(evidence::canonical_url(s)?);
            }
        }
    }
    Ok(links)
}
fn decision_key(id: &str, version: i64) -> String {
    format!("catalog:decision:{id}:{version}")
}

pub(crate) fn decision(tx: &Records, v: &Value) -> Res<Value> {
    let id = get(v, "id")?;
    let version: i64 = load(v, "version")?;
    let action = get(v, "action")?;
    let current: Option<i64> = tx
        .db
        .query_row(
            "SELECT version FROM jobs_public_v1 WHERE id=?",
            [id],
            |row| row.get(0),
        )
        .optional()
        .map_err(sql)?;
    if current != Some(version) || version < 1 {
        return Err("岗位已更新或不存在，请刷新后再操作".into());
    }
    let decision = match action {
        "dismiss" | "reject" => {
            let data = tx.seal(&decision_key(id, version), &action)?;
            tx.db
                .execute(
                    "INSERT INTO jobs_decisions_v1(id,version,data) VALUES(?1,?2,?3)
                ON CONFLICT(id,version) DO UPDATE SET data=excluded.data",
                    params![id, version, data],
                )
                .map_err(sql)?;
            action
        }
        "restore" => {
            if tx
                .db
                .execute(
                    "DELETE FROM jobs_decisions_v1 WHERE id=? AND version=?",
                    params![id, version],
                )
                .map_err(sql)?
                != 1
            {
                return Err("该岗位已恢复，请刷新列表".into());
            }
            ""
        }
        _ => return Err("不支持的单岗操作".into()),
    };
    crate::core::events::emit(tx, "catalog_changed", &["M02"], None)?;
    Ok(json!({"ok":true,"id":id,"version":version,"decision":decision}))
}

fn expired(item: &Value, as_of: chrono::NaiveDateTime) -> bool {
    let Some(deadline) = item["deadline"].as_str().filter(|d| !d.is_empty()) else {
        return false;
    };
    chrono::NaiveDateTime::parse_from_str(deadline, "%Y-%m-%d %H:%M:%S")
        .ok()
        .is_none_or(|date| date < as_of)
}

// Called on raw observations as well as enriched results. An incomplete
// posting is never evidence of an explicit disqualification.
pub(crate) fn potential(item: &Value) -> bool {
    item["status"] != "missing"
        && item["expired"] != true
        && !expired(item, chrono::Local::now().naive_local())
        && !matches!(item["decision"].as_str(), Some("dismiss" | "reject"))
        && screening::inspect(item).level == "potential"
}

pub(crate) fn valid_filter(filter: &str) -> bool {
    matches!(
        filter,
        "" | "new"
            | "changed"
            | "missing"
            | "incomplete"
            | "unchanged"
            | "potential"
            | "review"
            | "hard"
            | "salary"
            | "expired"
            | "exited"
            | "dismissed"
            | "rejected"
    )
}

#[allow(dead_code)] // Compatibility entry point for local callers without a company policy.
pub(crate) fn list(tx: &Records, v: &Value) -> Res<Value> {
    list_for(tx, v, &|_, _, _| false)
}

pub(crate) fn list_for(
    tx: &Records,
    v: &Value,
    blocked: &dyn Fn(&str, &str, &Value) -> bool,
) -> Res<Value> {
    list_impl(tx, v, blocked, None)
}

pub(crate) fn list_with_rules(
    tx: &Records,
    v: &Value,
    blocked: &dyn Fn(&str, &str, &Value) -> bool,
    rules: &Rules,
) -> Res<Value> {
    list_impl(tx, v, blocked, Some(rules))
}

fn list_impl(
    tx: &Records,
    v: &Value,
    blocked: &dyn Fn(&str, &str, &Value) -> bool,
    rules: Option<&Rules>,
) -> Res<Value> {
    let filter = v["filter"].as_str().unwrap_or("");
    if !valid_filter(filter) {
        return Err("无效状态".into());
    }
    let state = match filter {
        "new" | "changed" | "missing" | "unchanged" => filter,
        _ => "",
    };
    let exits = matches!(filter, "exited" | "dismissed" | "rejected");
    let as_of = chrono::Local::now().naive_local();
    let offset = v["offset"].as_i64().unwrap_or(0).max(0);
    let source = v["source"].as_str().unwrap_or("");
    let search = v["query"].as_str().unwrap_or("").to_lowercase();
    text_check(&search, 240)?;
    let (required, alternatives): (Vec<_>, Vec<_>) = search
        .split([' ', '，', ',', '、', '\n', '\t', '　'])
        .filter(|w| !w.is_empty())
        .partition(|w| w.starts_with('+') && w.len() > 1);
    let has_words = !(required.is_empty() && alternatives.is_empty());
    let mut stmt = tx.db.prepare(
        "SELECT j.id,j.version,j.last_seen,j.status,j.incomplete,j.data,
           (SELECT source FROM jobs_evidence_v1 e WHERE e.id=j.id AND (?2='' OR e.source=?2) ORDER BY e.misses,e.source LIMIT 1),
           d.data
         FROM jobs_public_v1 j
         LEFT JOIN jobs_decisions_v1 d ON d.id=j.id AND d.version=j.version
         WHERE (?1='' OR j.status=?1)
           AND (?2='' OR EXISTS (SELECT 1 FROM jobs_evidence_v1 e WHERE e.id=j.id AND e.source=?2))
           AND (d.id IS NOT NULL)=?3
         ORDER BY j.last_seen DESC,j.rowid DESC"
    ).map_err(sql)?;
    let mut rows = stmt.query(params![state, source, exits]).map_err(sql)?;
    let mut items = vec![];
    let mut total = 0;
    while let Some(row) = rows.next().map_err(sql)? {
        let id: String = row.get(0).map_err(sql)?;
        let version: i64 = row.get(1).map_err(sql)?;
        let decision = if exits {
            let data: Vec<u8> = row.get(7).map_err(sql)?;
            let action: String = tx.read(&decision_key(&id, version), &data)?;
            if !matches!(action.as_str(), "dismiss" | "reject") {
                return Err("单岗决定无效，请核对搜索记录".into());
            }
            if (filter == "dismissed" && action != "dismiss")
                || (filter == "rejected" && action != "reject")
            {
                continue;
            }
            action
        } else {
            String::new()
        };
        let raw: Vec<u8> = row.get(5).map_err(sql)?;
        let mut item: Value = tx.read(&key(&id, version), &raw)?;
        if blocked(get(&item, "company")?, get(&item, "source")?, &item) {
            continue;
        }
        evidence::expose_notice(&mut item);
        if has_words {
            let mut text = String::new();
            for field in [
                "company",
                "title",
                "city",
                "batch",
                "pay",
                "jd",
                "notes",
                "common_requirements",
                "code",
                "source_date",
                "deadline",
            ] {
                if let Some(value) = item[field].as_str() {
                    text.push_str(value);
                    text.push('\n');
                }
            }
            let text = text.to_lowercase();
            if required.iter().any(|word| !text.contains(&word[1..]))
                || (!alternatives.is_empty()
                    && !alternatives.iter().any(|word| text.contains(word)))
            {
                continue;
            }
        }
        let status: String = row.get(3).map_err(sql)?;
        let show = total >= offset && items.len() < 20;
        let by_screen = matches!(filter, "potential" | "review" | "hard" | "salary");
        if show || by_screen || matches!(filter, "expired" | "incomplete") {
            item["id"] = json!(id);
            item["version"] = json!(version);
            item["last_seen"] = json!(row.get::<_, String>(2).map_err(sql)?);
            item["status"] = json!(status);
            item["source_id"] = json!(row.get::<_, String>(6).map_err(sql)?);
            item["incomplete"] = json!(row.get::<_, bool>(4).map_err(sql)?);
            item["decision"] = json!(decision);
            let notice = evidence::enrich(tx, &id, &mut item, as_of)?;
            if filter == "incomplete"
                && item["incomplete"] != true
                && item["quality"]["needsDetail"] != true
            {
                continue;
            }
            if filter == "expired" && item["expired"] != true {
                continue;
            }
            if by_screen && item["importable"] != true {
                continue;
            }
            if !show && !by_screen {
                total += 1;
                continue;
            }
            // quality::catalog consumes this same verified row after screening
            // and removes it before returning search_results to the client.
            if let (Some(_), Some(notice)) = (rules, notice) {
                item["notice"] = notice;
            }
            let mut screen = match rules {
                Some(rules) => screening::inspect_with(&item, rules),
                None => screening::inspect(&item),
            };
            if by_screen
                && !(filter == screen.level
                    || filter == "salary" && screen.salary.kind != "unknown")
            {
                continue;
            }
            if show {
                if item["expired"] == true {
                    screen.label = "已截止"
                } else if item["quality"]["availability"] == "closed" {
                    screen.label = "官方已关闭"
                } else if status == "missing" {
                    screen.label = "在招待核"
                }
                item["screening"] = json!(screen);
                items.push(item);
            }
        }
        total += 1;
    }
    Ok(json!({"items":items,"total":total}))
}
pub(crate) fn history(tx: &Records, id: &str) -> Res<Value> {
    let mut stmt = tx
        .db
        .prepare(
            "SELECT version,data,at FROM jobs_history_v1 WHERE id=? ORDER BY version DESC LIMIT 10",
        )
        .map_err(sql)?;
    let mut rows = stmt.query([id]).map_err(sql)?;
    let mut items = vec![];
    while let Some(r) = rows.next().map_err(sql)? {
        let version: i64 = r.get(0).map_err(sql)?;
        let raw: Vec<u8> = r.get(1).map_err(sql)?;
        let mut item: Value = tx.read(&key(id, version), &raw)?;
        item["version"] = json!(version);
        item["at"] = json!(r.get::<_, String>(2).map_err(sql)?);
        evidence::present(&mut item);
        items.push(item);
    }
    let mut sources = evidence::sources(tx, id)?;
    for item in &mut sources {
        evidence::present(item)
    }
    Ok(json!({"items":items,"sources":sources}))
}
// Both preflight and import read the stored version and evidence. Client-side
// status, employer, deadlines or prior selection cannot override these checks.
fn selected(
    tx: &Records,
    v: &Value,
    blocked: &dyn Fn(&str, &str, &Value) -> bool,
) -> Res<Vec<Job>> {
    let ids: Vec<String> = load(v, "ids")?;
    if v["consent"] != true
        || ids.is_empty()
        || ids.len() > 40
        || ids.iter().collect::<HashSet<_>>().len() != ids.len()
    {
        return Err("请核对勾选的 1 至 40 条公开岗位".into());
    }
    let as_of = chrono::Local::now().naive_local();
    let mut stmt = tx.db.prepare(
        "SELECT j.version,j.data,j.status,EXISTS(SELECT 1 FROM jobs_decisions_v1 d WHERE d.id=j.id AND d.version=j.version)
         FROM jobs_public_v1 j WHERE j.id=?"
    ).map_err(sql)?;
    ids.iter()
        .map(|id| {
            let (version, raw, status, exited): (i64, Vec<u8>, String, bool) = stmt
                .query_row([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
                .optional()
                .map_err(sql)?
                .ok_or("岗位已不存在，请重新核对")?;
            if v["versions"][id] != version || status == "missing" {
                return Err("岗位已更新或疑似下架，请重新核对".into());
            }
            if exited {
                return Err("勾选中有已退出岗位，请先恢复或取消勾选".into());
            }
            let item: Value = tx.read(&key(id, version), &raw)?;
            let effective_deadline = evidence::checked_deadline(tx, id, &item, as_of)?;
            if blocked(get(&item, "company")?, get(&item, "source")?, &item) {
                return Err("勾选中有已退出企业或已结束流程的岗位，请重新核对".into());
            }
            let mut public = item.clone();
            public
                .as_object_mut()
                .ok_or("岗位字段不完整")?
                .remove("_proof");
            let mut j = validate(&public)?;
            j.deadline = effective_deadline;
            if let Some(text) = item["_proof"]["notice"]["common_requirements"]
                .as_str()
                .filter(|t| !t.is_empty())
            {
                j.jd.push_str("\n\n公告公共要求：\n");
                j.jd.push_str(text);
                text_check(&j.jd, 18000)?;
            }
            j.origin = evidence::formal_origin(&item);
            Ok(j)
        })
        .collect()
}

pub(crate) fn check_import(
    tx: &Records,
    v: &Value,
    blocked: &dyn Fn(&str, &str, &Value) -> bool,
) -> Res<()> {
    selected(tx, v, blocked).map(|_| ())
}

pub(crate) fn import(vault: &mut Vault, v: &Value) -> Res<Value> {
    let selected = vault.records(|tx| selected(tx, v, &|_, _, _| false))?;
    let count = selected.len();
    vault.change(|s, _| {
        let mut added = 0;
        for j in selected {
            if !s.jobs.iter().any(|old| old.duplicate(&j)) {
                s.add_job(j)?;
                added += 1;
            }
        }
        s.event(
            "",
            "搜索中心入库",
            &format!("核对后新增 {added} 岗，未备稿或投递"),
            "",
        );
        Ok(json!({"ok":true,"added":added,"duplicate":count-added}))
    })
}
