//! Multiple independently collected public observations for one catalog identity.
//! Trust comes from the in-process adapter. User JSON cannot set a level or time.
use super::{self as catalog, *};
use chrono::{Local, NaiveDateTime};
use serde::{Deserialize, Serialize};

#[path = "evidence/fields.rs"]
mod fields;
#[path = "evidence/identity.rs"]
mod scoped;
#[cfg(test)]
#[path = "evidence/tests.rs"]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Level {
    Lead,
    Platform,
    Listing,
    Detail,
    ReadFailed,
    Notice,
    OfficialOpen,
    OfficialClosed,
}
impl Level {
    fn official(self) -> bool {
        matches!(self, Self::OfficialOpen | Self::OfficialClosed)
    }
    fn weight(self) -> u8 {
        match self {
            Self::OfficialOpen | Self::OfficialClosed => 5,
            Self::Detail | Self::Notice => 4,
            Self::Listing => 3,
            Self::Platform => 2,
            Self::Lead => 1,
            Self::ReadFailed => 0,
        }
    }
}
fn string<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or("").trim()
}
fn level(item: &Value) -> Level {
    serde_json::from_value(item["_proof"]["level"].clone()).unwrap_or(Level::Listing)
}
pub(crate) fn canonical_url(url: &str) -> Res<String> {
    Ok(stable_link(feeds::check_web_link(url)?).to_string())
}
pub(crate) fn ingest(tx: &Records, page: ObservedPage<'_>, level: Level) -> Res<Delta> {
    write(tx, page, level, None)
}
pub(crate) fn ingest_notice(tx: &Records, page: ObservedPage<'_>, rows: &[Value]) -> Res<Delta> {
    if rows.len() != page.items.len() || !matches!(page.coverage, Coverage::Observations) {
        return Err("公告证据与已勾选岗位未一一对应".into());
    }
    write(tx, page, Level::Notice, Some(rows))
}

fn notice_for(item: &Value, row: &Value) -> Res<Value> {
    if !row.is_object() {
        return Err("公告原文证据无效".into());
    }
    let mut out = json!({"complete":row["complete"]==true,"evidence":[],"fields":{}});
    for (key, limit) in [
        ("common_requirements", 18000),
        ("jd", 18000),
        ("edited_jd", 18000),
        ("code", 96),
        ("title", 160),
        ("company", 120),
        ("version", 160),
        ("captured_at", 64),
    ] {
        let value = string(row, key);
        text_check(value, limit)?;
        out[key] = json!(redact(value));
    }
    if string(row, "code").chars().any(char::is_control)
        || string(row, "code") != string(&out, "code")
    {
        return Err("公告行编号无效，请核对岗位原文".into());
    }
    if let Some(reasons) = row["reasons"].as_array() {
        let mut safe = Vec::new();
        for reason in reasons.iter().filter_map(Value::as_str).take(24) {
            text_check(reason, 1000)?;
            safe.push(redact(reason));
        }
        out["reasons"] = json!(safe);
    }
    let source = string(row, "source");
    if !source.is_empty() && canonical_url(source)? != canonical_url(get(item, "source")?)? {
        return Err("公告证据来源与已选链接不符".into());
    }
    for key in ["title", "company"] {
        if !string(row, key).is_empty()
            && normalize(string(row, key)) != normalize(string(item, key))
        {
            return Err("公告证据与已选岗位不符".into());
        }
    }
    if let Some(fields) = row["fields"].as_object() {
        for (key, status) in fields {
            if key.len() > 48
                || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                || !matches!(
                    status.as_str(),
                    Some("extracted" | "unrestricted" | "not_stated" | "read_failed" | "conflict")
                )
            {
                return Err("公告字段状态无效".into());
            }
            out["fields"][key] = status.clone();
        }
    }
    if let Some(proofs) = row["evidence"].as_array() {
        if proofs.len() > 128 {
            return Err("单岗公告证据过多，请分批核实".into());
        }
        let mut list = Vec::with_capacity(proofs.len());
        for p in proofs {
            let mut fact = json!({});
            for key in [
                "field",
                "text",
                "source",
                "version",
                "sheet",
                "status",
                "checkedAt",
                "scope",
                "label",
            ] {
                let value = string(p, key);
                if value.is_empty() {
                    continue;
                }
                text_check(value, if key == "text" { 18000 } else { 2500 })?;
                fact[key] = if key == "source" {
                    feeds::check_web_link(value)?;
                    json!(value)
                } else {
                    json!(redact(value))
                };
            }
            for key in ["attachment", "page", "row", "row_end", "column"] {
                if let Some(n) = p[key].as_u64() {
                    fact[key] = json!(n)
                }
            }
            list.push(fact);
        }
        out["evidence"] = json!(list);
    }
    if out.to_string().len() > 256 * 1024 {
        return Err("单岗公告证据过大".into());
    }
    Ok(out)
}

pub(super) fn partial(item: &Value) -> bool {
    screening::incomplete(item)
        || level(item) == Level::ReadFailed
        || item["_proof"]["notice"]["complete"] == false
}
fn choose_prior(tx: &Records, id: &str, prior: &Value, item: &Value) -> Res<bool> {
    if !partial(prior) && partial(item) {
        return Ok(true);
    }
    if partial(prior) && !partial(item) && !matches!(level(item), Level::Lead | Level::Platform) {
        return Ok(false);
    }
    let old = level(prior).weight();
    let new = level(item).weight();
    if old != new {
        return Ok(old > new);
    }
    // Equal-strength conflicting sources stay side by side. A removed
    // primary cannot suppress subsequent revisions from a surviving source.
    let origin = string(&prior["_proof"], "origin");
    if origin.is_empty() || origin == string(&item["_proof"], "origin") {
        return Ok(false);
    }
    tx.db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM jobs_evidence_v1 WHERE source=?1 AND id=?2 AND misses<2)",
            params![origin, id],
            |r| r.get(0),
        )
        .map_err(sql)
}
fn previous(tx: &Records, source: &str, id: &str) -> Res<Option<Value>> {
    let old: Option<Vec<u8>> = tx
        .db
        .query_row(
            "SELECT original FROM jobs_evidence_v1 WHERE source=?1 AND id=?2",
            params![source, id],
            |r| r.get(0),
        )
        .optional()
        .map_err(sql)?;
    old.map(|data| tx.read(&format!("evidence:{source}:{id}"), &data))
        .transpose()
}

fn write(
    tx: &Records,
    page: ObservedPage<'_>,
    kind: Level,
    notices: Option<&[Value]>,
) -> Res<Delta> {
    let ObservedPage {
        source,
        base,
        run,
        items,
        coverage,
    } = page;
    if source.is_empty() || run.is_empty() {
        return Err("采集入口或轮次缺失".into());
    }
    if matches!(coverage, Coverage::CompleteListing) && kind != Level::Listing {
        return Err("只有完整的自动清单可以核对缺失岗位".into());
    }
    let entry = feeds::check_web_link(base)?;
    let mut delta = Delta::default();
    let mut seen = HashMap::new();
    let mut reattached = false;
    let at = now();
    for (n, input) in items.iter().enumerate() {
        let mut item = input.clone();
        sanitize(std::slice::from_mut(&mut item))?;
        scoped::infer(&mut item, base)?;
        let link = feeds::check_web_link(get(&item, "source")?)?;
        if kind.official()
            && (entry.origin() != link.origin()
                || link.fragment().is_some()
                || link.path() == "/" && link.query().is_none())
        {
            return Err("缺少可核实的官方职位详情链接".into());
        }
        // Notice codes come exclusively from the server's matched original row.
        let notice = notices
            .map(|rows| notice_for(&item, &rows[n]))
            .transpose()?;
        let code = notice.as_ref().map(|row| string(row, "code")).unwrap_or("");
        let id = scoped::resolve(tx, &item, base, code, true)?;
        let mut proof = json!({"level":kind,"origin":source,"at":at,
            "version":hash(item.to_string().as_bytes())});
        if let Some(row) = notice {
            proof["notice"] = row;
        }
        if kind.official() {
            proof["check"] = json!({"at":at,"state":if kind==Level::OfficialOpen{"open"}else{"closed"},
                "source":item["source"],"deadline":item["deadline"],"version":proof["version"]});
        } else if let Some(old) = previous(tx, source, &id)? {
            // A partial read cannot overwrite an earlier explicit closure.
            proof["check"] = old["_proof"]["check"].clone();
        }
        item["_proof"] = proof;
        let stamp = fingerprint(&item)?;
        if let Some(previous) = seen.insert(id.clone(), stamp.clone()) {
            if previous != stamp || matches!(coverage, Coverage::CompleteListing) {
                return Err("同页职位编号重复或内容冲突，请核对来源".into());
            }
            delta.duplicate += 1;
            continue;
        }
        let mut prior: Option<(i64, String, bool)> = tx
            .db
            .query_row(
                "SELECT version,stamp,incomplete FROM jobs_public_v1 WHERE id=?",
                [&id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
            .map_err(sql)?;
        if prior.is_none() {
            prior = reattach(tx, &id)?;
            reattached |= prior.is_some()
        }
        let incomplete = partial(&item);
        let mut unchanged = false;
        if let Some((version, previous_stamp, _)) = &prior {
            unchanged = *previous_stamp == stamp;
            if !unchanged {
                let raw: Vec<u8> = tx
                    .db
                    .query_row("SELECT data FROM jobs_public_v1 WHERE id=?", [&id], |r| {
                        r.get(0)
                    })
                    .map_err(sql)?;
                let saved: Value = tx.read(&key(&id, *version), &raw)?;
                unchanged = fingerprint(&saved)? == stamp || choose_prior(tx, &id, &saved, &item)?;
            }
        }
        if unchanged {
            delta.duplicate += 1;
            tx.db
                .execute(
                    "UPDATE jobs_public_v1 SET last_seen=?2,
                 status=CASE WHEN status='missing' AND ?3 THEN status ELSE 'unchanged' END
                 WHERE id=?1",
                    params![
                        id,
                        at,
                        matches!(kind, Level::ReadFailed | Level::Lead | Level::Platform)
                    ],
                )
                .map_err(sql)?;
        } else {
            let version = prior.as_ref().map_or(1, |(n, ..)| n + 1);
            let status = if prior.is_some() {
                delta.changed += 1;
                "changed"
            } else {
                delta.added += 1;
                "new"
            };
            let protected = tx.seal(&key(&id, version), &item)?;
            tx.db
                .execute(
                    "INSERT INTO jobs_public_v1 VALUES(?,?,?,?,?,?,?)
                 ON CONFLICT(id) DO UPDATE SET version=excluded.version, stamp=excluded.stamp,
                    status=excluded.status, incomplete=excluded.incomplete,
                    last_seen=excluded.last_seen, data=excluded.data",
                    params![id, version, stamp, status, incomplete, at, protected],
                )
                .map_err(sql)?;
            tx.db
                .execute(
                    "INSERT INTO jobs_history_v1 VALUES(?,?,?,?)",
                    params![id, version, protected, at],
                )
                .map_err(sql)?;
        }
        if tx.db.execute("INSERT INTO jobs_evidence_v1(source,id,run,original) VALUES(?1,?2,?3,?4)
            ON CONFLICT(source,id) DO UPDATE SET run=excluded.run,misses=0,original=excluded.original WHERE run!=excluded.run",
            params![source,id,run,tx.seal(&format!("evidence:{source}:{id}"),&item)?]).map_err(sql)?==0 {
            return Err("清单重复或出现跨页重叠，请从首页重新核对".into());
        }
    }
    if matches!(coverage, Coverage::CompleteListing) {
        tx.db
            .execute(
                "UPDATE jobs_evidence_v1 SET misses=MIN(2,misses+1) WHERE source=? AND run<>?",
                params![source, run],
            )
            .map_err(sql)?;
        mark_missing(tx, source)?;
    }
    if delta.added > 0 || delta.changed > 0 || reattached || kind.official() {
        crate::core::events::emit(tx, "catalog_changed", &["M02"], None)?;
    }
    Ok(delta)
}

// Only a successfully completed listing can advance absence. Inspect the
// other channels only for jobs actually missing twice on this source.
fn mark_missing(tx: &Records, source: &str) -> Res<()> {
    let mut query = tx
        .db
        .prepare_cached(
            "SELECT e.id FROM jobs_evidence_v1 e JOIN jobs_public_v1 j ON e.id=j.id
         WHERE e.source=?1 AND e.misses>=2 AND j.status!='missing'",
        )
        .map_err(sql)?;
    let ids = query
        .query_map([source], |r| r.get::<_, String>(0))
        .map_err(sql)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(sql)?;
    let mut mark = tx
        .db
        .prepare_cached("UPDATE jobs_public_v1 SET status='missing' WHERE id=?")
        .map_err(sql)?;
    let now = Local::now().naive_local();
    for id in ids {
        let other = sources(tx, &id)?;
        if !other.iter().any(|row| {
            live(row)
                && !matches!(
                    level(row),
                    Level::Lead | Level::ReadFailed | Level::Platform | Level::OfficialClosed
                )
                && row["_proof"]["check"]["state"] != "closed"
                && !expired(row, now)
                && parse_time(string(&row["_proof"], "at"))
                    .is_none_or(|t| (now - t).num_days() <= 90)
        }) {
            mark.execute([id]).map_err(sql)?;
        }
    }
    Ok(())
}

pub(super) fn sources(tx: &Records, id: &str) -> Res<Vec<Value>> {
    let mut stmt = tx
        .db
        .prepare_cached(
            "SELECT source,misses,original FROM jobs_evidence_v1 WHERE id=? ORDER BY misses,source",
        )
        .map_err(sql)?;
    let mut rows = stmt.query([id]).map_err(sql)?;
    let mut out = Vec::new();
    while let Some(r) = rows.next().map_err(sql)? {
        let source: String = r.get(0).map_err(sql)?;
        let raw: Vec<u8> = r.get(2).map_err(sql)?;
        let mut item: Value = tx.read(&format!("evidence:{source}:{id}"), &raw)?;
        item["misses"] = json!(r.get::<_, i64>(1).map_err(sql)?);
        item["source_id"] = json!(source);
        out.push(item);
    }
    Ok(out)
}

// The existing origin is retained on formal job edits. Only a server-matched
// announcement row may supply this code. It never creates an approval.
const NOTICE_ORIGIN: &str = "搜索中心 · 公开资料待核实 · 公告岗位编号 ";
pub(super) fn formal_origin(item: &Value) -> String {
    let code = row_code(item);
    if code.is_empty() {
        "搜索中心 · 公开资料待核实".to_owned()
    } else {
        format!("{NOTICE_ORIGIN}{code}")
    }
}
pub(crate) fn formal_code(job: &Job) -> &str {
    job.origin.strip_prefix(NOTICE_ORIGIN).unwrap_or("")
}
pub(crate) fn row_code(item: &Value) -> &str {
    if item["_proof"].is_object() {
        string(&item["_proof"]["notice"], "code")
    } else {
        string(item, "code")
    }
}
pub(crate) fn distinct_notice_rows(a: &Job, b: &Job) -> bool {
    let (left, right) = (formal_code(a), formal_code(b));
    !left.is_empty()
        && !right.is_empty()
        && left != right
        && canonical_url(&a.source).is_ok_and(|x| canonical_url(&b.source).is_ok_and(|y| x == y))
}
pub(super) fn expose_notice(item: &mut Value) {
    if !row_code(item).is_empty() {
        item["code"] = json!(row_code(item));
    }
    item["common_requirements"] = json!(string(&item["_proof"]["notice"], "common_requirements"));
}
pub(super) fn present(item: &mut Value) {
    expose_notice(item);
    if let Some(proof) = item.as_object_mut().and_then(|o| o.remove("_proof")) {
        item["capturedAt"] = proof["at"].clone();
        item["pageVersion"] = proof["version"].clone();
        item["level"] = proof["level"].clone();
        if proof["notice"].is_object() {
            item["notice"] = proof["notice"].clone()
        }
        if proof["check"].is_object() {
            item["verification"] = proof["check"].clone()
        }
    }
}

fn live(item: &Value) -> bool {
    item["misses"].as_i64().unwrap_or(0) < 2
}
fn parse_time(value: &str) -> Option<NaiveDateTime> {
    NaiveDateTime::parse_from_str(value, "%Y-%m-%d %H:%M:%S").ok()
}
struct Validity<'a> {
    availability: &'static str,
    check: Option<&'a Value>,
    deadline: &'a str,
    recheck: bool,
    old: bool,
}
impl Validity<'_> {
    fn ended(&self) -> bool {
        matches!(self.availability, "closed" | "expired" | "missing")
    }
}
fn validity<'a>(item: &'a Value, observations: &'a [Value], now: NaiveDateTime) -> Validity<'a> {
    // A platform refresh is never a new verification. Keep an explicit closure
    // across a failed read and until a newer official verification supersedes it.
    let checked = observations
        .iter()
        .filter_map(|x| {
            let c = &x["_proof"]["check"];
            let at = parse_time(string(c, "at"))?;
            (at <= now).then_some((at, c["state"] == "closed", c, x))
        })
        .max_by_key(|(at, closed, ..)| (*at, *closed));
    let check = checked.map(|(_, _, c, _)| c);
    let verified = checked.is_some_and(|(at, closed, _, x)| {
        !closed
            && at.date() == now.date()
            && live(x)
            && !partial(x)
            && x["_proof"]["check"]["version"] == x["_proof"]["version"]
    });
    let closed = checked.is_some_and(|(_, closed, ..)| closed);
    let deadline = check
        .map(|c| string(c, "deadline"))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| string(item, "deadline"));
    let expired = !deadline.is_empty() && parse_time(deadline).is_none_or(|d| d < now);
    let published = string(item, "source_date");
    let date = published
        .get(..10)
        .and_then(|s| s.parse::<chrono::NaiveDate>().ok());
    let anomalous = !published.is_empty() && date.is_none_or(|d| d > now.date());
    let old = date.is_some_and(|d| (now.date() - d).num_days() > 90);
    let availability = if closed {
        "closed"
    } else if expired {
        "expired"
    } else if item["status"] == "missing" {
        "missing"
    } else if verified && !anomalous {
        "open"
    } else {
        "unknown"
    };
    Validity {
        availability,
        check,
        deadline,
        recheck: !closed && !expired && (!verified || anomalous),
        old,
    }
}

pub(super) fn checked_deadline(
    tx: &Records,
    id: &str,
    item: &Value,
    as_of: NaiveDateTime,
) -> Res<String> {
    let rows = sources(tx, id)?;
    let current = validity(item, &rows, as_of);
    if current.ended() {
        return Err("勾选中有官方已关闭或已截止岗位，请取消勾选".into());
    }
    Ok(current.deadline.to_owned())
}

// Keep the sealed row separate from the display data. Only the rule-aware
// catalog path needs this projection for its two internal eligibility passes.
pub(super) fn enrich(
    tx: &Records,
    id: &str,
    item: &mut Value,
    as_of: NaiveDateTime,
) -> Res<Option<Value>> {
    let records = sources(tx, id)?;
    let first: String = tx
        .db
        .query_row(
            "SELECT at FROM jobs_history_v1 WHERE id=? ORDER BY version LIMIT 1",
            [id],
            |r| r.get(0),
        )
        .optional()
        .map_err(sql)?
        .unwrap_or_default();
    expose_notice(item);
    let quality = fields::evaluate(item, &records, &first, as_of);
    item["expired"] = json!(quality["availability"] == "expired");
    item["importable"] = json!(
        !matches!(quality["state"].as_str(), Some("expired" | "exited"))
            && item["status"] != "missing"
    );
    item["conflict"] = quality["conflict"].clone();
    item["summary_only"] = quality["summaryOnly"].clone();
    if quality["deadline"].as_str().is_some_and(|d| !d.is_empty()) {
        item["deadline"] = quality["deadline"].clone();
    }
    item["quality"] = quality;
    let object = item.as_object_mut().ok_or("岗位格式无效")?;
    object.remove("notice");
    let Some(mut proof) = object.remove("_proof") else {
        return Ok(None);
    };
    if records.len() != 1
        || proof["level"] != "notice"
        || proof["origin"] != records[0]["source_id"]
        || proof["notice"]["fields"]["experience"] != "conflict"
    {
        return Ok(None);
    }
    let mut notice = proof["notice"].take();
    if notice["company"] != item["company"] || notice["title"] != item["title"] {
        return Ok(None);
    }
    notice
        .as_object_mut()
        .ok_or("公告依据无效")?
        .retain(|k, _| {
            matches!(
                k.as_str(),
                "jd" | "edited_jd" | "company" | "title" | "fields" | "reasons" | "evidence"
            )
        });
    Ok(Some(notice))
}
pub(crate) fn lookup(tx: &Records, item: &Value, base: &str) -> Res<Option<Value>> {
    let mut input = item.clone();
    scoped::infer(&mut input, base)?;
    let id = scoped::resolve(tx, &input, base, string(item, "code"), false)?;
    let mut stmt = tx
        .db
        .prepare_cached(
            "SELECT j.version,j.status,j.last_seen,j.incomplete,j.data,d.data FROM jobs_public_v1 j
         LEFT JOIN jobs_decisions_v1 d ON d.id=j.id AND d.version=j.version WHERE j.id=?",
        )
        .map_err(sql)?;
    let mut rows = stmt.query([&id]).map_err(sql)?;
    let Some(r) = rows.next().map_err(sql)? else {
        return Ok(None);
    };
    let version: i64 = r.get(0).map_err(sql)?;
    let raw: Vec<u8> = r.get(4).map_err(sql)?;
    let mut out: Value = tx.read(&key(&id, version), &raw)?;
    let decision: Option<Vec<u8>> = r.get(5).map_err(sql)?;
    let action = match decision {
        Some(bytes) => tx.read::<String>(&decision_key(&id, version), &bytes)?,
        None => String::new(),
    };
    out["id"] = json!(id);
    out["version"] = json!(version);
    out["decision"] = json!(action);
    out["status"] = json!(r.get::<_, String>(1).map_err(sql)?);
    out["last_seen"] = json!(r.get::<_, String>(2).map_err(sql)?);
    out["incomplete"] = json!(r.get::<_, bool>(3).map_err(sql)?);
    let _ = enrich(tx, &id, &mut out, Local::now().naive_local())?;
    Ok(Some(out))
}

// Local previews cannot attest to a successful official verification.
#[allow(dead_code)]
pub(crate) fn assess(item: &Value) -> Value {
    let mut preview = item.clone();
    if let Some(obj) = preview.as_object_mut() {
        obj.remove("_proof");
    }
    fields::evaluate(&preview, &[], "", Local::now().naive_local())
}
