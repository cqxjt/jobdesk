//! Scoped identifiers point at the same immutable AAD as older histories.
use super::*;

fn scope_tokens(u: &url::Url) -> Vec<(String, String)> {
    let mut out: Vec<_> = u
        .query_pairs()
        .filter_map(|(key, value)| {
            let k = key.to_ascii_lowercase().replace(['_', '-'], "");
            matches!(
                k.as_str(),
                "tenant"
                    | "tenantid"
                    | "tenantcode"
                    | "company"
                    | "companyid"
                    | "org"
                    | "orgid"
                    | "organizationid"
                    | "employerid"
                    | "corp"
                    | "corpid"
                    | "board"
                    | "boardid"
                    | "portalid"
                    | "siteid"
                    | "enterpriseid"
                    | "brand"
                    | "projectid"
                    | "batch"
                    | "batchid"
            )
            .then(|| (k, value.into_owned()))
        })
        .collect();
    out.sort();
    out
}

// Harvest an ID only on an unambiguous native detail route. Never infer one
// from a generic ?id= (it can identify an announcement or a campaign).
pub(super) fn infer(item: &mut Value, base: &str) -> Res<()> {
    let link = feeds::check_web_link(get(item, "source")?)?;
    if link.origin() != feeds::check_web_link(base)?.origin() || link.fragment().is_some() {
        return Ok(());
    }
    let host = link.domain().unwrap_or("");
    let path = link.path().trim_end_matches('/');
    let key = match host {
        "careers.tencent.com" if path == "/jobdesc.html" => "postId",
        "join.qq.com" if path == "/post_detail.html" => "postid",
        h if h.ends_with(".zhiye.com") && path.ends_with("/detail") => "jobAdId",
        _ => return Ok(()),
    };
    let mut matches = link.query_pairs().filter(|(k, _)| k == key);
    let Some((_, raw)) = matches.next() else {
        return Ok(());
    };
    if matches.next().is_some() {
        return Err("详情链接含多个职位编号".into());
    }
    let id = if key == "jobAdId" {
        let Ok(id) = uuid::Uuid::parse_str(&raw) else {
            return Ok(());
        };
        id.to_string()
    } else {
        if raw.parse::<i64>().is_err() && raw.parse::<u64>().is_err() {
            return Ok(());
        }
        raw.into_owned()
    };
    if item["external_id"]
        .as_str()
        .is_some_and(|s| !s.eq_ignore_ascii_case(&id))
    {
        return Err("详情链接与职位编号不符".into());
    }
    item["external_id"] = json!(id);
    Ok(())
}

fn dimension(item: &Value, field: &str) -> String {
    string(item, field)
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect()
}
fn dimensions(item: &Value) -> [String; 3] {
    ["company", "city", "batch"].map(|field| dimension(item, field))
}
fn legacy_id(tx: &Records, canonical: &str) -> Res<String> {
    let raw: Option<Vec<u8>> = tx
        .db
        .query_row(
            "SELECT data FROM jobs_identity_v2 WHERE canonical=?1",
            [canonical],
            |r| r.get(0),
        )
        .optional()
        .map_err(sql)?;
    if let Some(raw) = raw {
        tx.read(&format!("catalog:identity:v2:{canonical}"), &raw)
    } else {
        Ok(canonical.to_owned())
    }
}
fn latest(tx: &Records, id: &str) -> Res<Option<Value>> {
    let raw: Option<(i64, Vec<u8>)> = tx
        .db
        .query_row(
            "SELECT version,data FROM jobs_history_v1 WHERE id=? ORDER BY version DESC LIMIT 1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(sql)?;
    raw.map(|(version, data)| tx.read(&key(id, version), &data))
        .transpose()
}

pub(super) fn resolve(
    tx: &Records,
    item: &Value,
    base: &str,
    code: &str,
    write: bool,
) -> Res<String> {
    let entry = feeds::check_web_link(base)?;
    let link = stable_link(feeds::check_web_link(get(item, "source")?)?);
    let native = string(item, "external_id");
    let shared = link == stable_link(entry.clone()) || link.path() == "/" && link.query().is_none();
    let mut tokens = scope_tokens(&entry);
    tokens.extend(scope_tokens(&link));
    tokens.sort();
    tokens.dedup();
    let old = catalog::identity(item, base)?;
    let descriptor = if !code.is_empty() {
        json!(["notice", link.as_str(), code])
    } else if native.is_empty() {
        json!([
            "url",
            link.as_str(),
            if shared {
                dimension(item, "title")
            } else {
                String::new()
            }
        ])
    } else {
        json!(["native", entry.origin().ascii_serialization(), native])
    };
    let scoped = hash(
        json!(["catalog-v3", descriptor, dimensions(item), tokens])
            .to_string()
            .as_bytes(),
    );
    // The new identity index uses the existing encrypted alias table. It also
    // preserves source-deletion/re-attachment semantics when only history remains.
    // Legacy shared URLs lack a row code and cannot decide between siblings.
    if !code.is_empty() {
        return Ok(scoped);
    }
    let mapped = legacy_id(tx, &scoped)?;
    if mapped != scoped {
        return Ok(mapped);
    }
    let mut candidates = vec![legacy_id(tx, &old)?];
    if !native.is_empty() && !shared {
        candidates.push(legacy_id(tx, &link_id(&link, item, false, false)?)?);
    }
    for id in candidates {
        let Some(prior) = latest(tx, &id)? else {
            continue;
        };
        let previous = stable_link(feeds::check_web_link(get(&prior, "source")?)?);
        if dimensions(&prior) != dimensions(item) || scope_tokens(&previous) != tokens {
            continue;
        }
        let previous_id = string(&prior, "external_id");
        if previous_id != native && !(previous_id.is_empty() && previous == link && !shared) {
            continue;
        }
        if write {
            let data = tx.seal(&format!("catalog:identity:v2:{scoped}"), &id)?;
            tx.db
                .execute(
                    "INSERT OR IGNORE INTO jobs_identity_v2(canonical,data) VALUES(?1,?2)",
                    params![scoped, data],
                )
                .map_err(sql)?;
        }
        return Ok(id);
    }
    Ok(scoped)
}

// A hint only. Unknown links never auto-merge across sites based on text.
pub(super) fn group(item: &Value) -> String {
    if !string(item, "external_id").is_empty()
        || !row_code(item).is_empty()
        || string(item, "jd").is_empty()
    {
        return String::new();
    }
    hash(
        json!([
            dimensions(item),
            dimension(item, "title"),
            dimension(item, "jd")
        ])
        .to_string()
        .as_bytes(),
    )
}
