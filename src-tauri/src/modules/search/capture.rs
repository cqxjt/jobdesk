//! Observations are not listings. Only the owner can promote a reviewed subset.
//! No travel to a URL, no files opened by path and no mutation of formal jobs.
use super::*;
use std::collections::BTreeMap;

// Keep the legacy key as a fallback when either side predates notice codes.
type Opening = (String, String, String, String, String);
fn formal(job: &Job) -> Opening {
    (
        normalize(&job.company),
        canonical(&job.source),
        normalize(&job.title),
        normalize(&job.city),
        normalize(&job.batch),
    )
}
fn observed(name: &str, url: &str, item: &Value) -> Opening {
    let field = |k: &str| normalize(item[k].as_str().unwrap_or_default());
    (
        normalize(name),
        canonical(url),
        field("title"),
        field("city"),
        field("batch"),
    )
}

#[derive(Default)]
pub(super) struct Closed(BTreeMap<Opening, HashSet<String>>);
impl Closed {
    pub(super) fn read(s: &Workspace) -> Self {
        let mut result = Self::default();
        for j in &s.jobs {
            if (j.archived || !j.pending.is_empty() || !j.confirmed.is_empty())
                && !j.source.is_empty()
            {
                result.insert(formal(j), catalog::evidence::formal_code(j));
            }
        }
        result
    }
    fn insert(&mut self, key: Opening, code: &str) {
        self.0.entry(key).or_default().insert(code.to_owned());
    }
    fn matches(&self, key: Opening, code: &str) -> bool {
        self.0
            .get(&key)
            .is_some_and(|codes| code.is_empty() || codes.contains("") || codes.contains(code))
    }
    pub(super) fn contains(&self, name: &str, url: &str, j: &Value) -> bool {
        !self.0.is_empty() && self.matches(observed(name, url, j), catalog::evidence::row_code(j))
    }
}

fn canonical(url: &str) -> String {
    catalog::evidence::canonical_url(url).unwrap_or_else(|_| url.to_owned())
}

pub(in crate::service) fn formal_exits(
    tx: &Records,
    jobs: &[Job],
) -> Res<std::collections::BTreeSet<String>> {
    let mut result = std::collections::BTreeSet::new();
    if jobs.is_empty() {
        return Ok(result);
    }
    // Snapshot reads must not seed, migrate or interrupt any search.
    let exists = |name: &str| {
        tx.db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name=?)",
                [name],
                |row| row.get::<_, bool>(0),
            )
            .map_err(sql)
    };
    let index = if exists("search_lifecycle_v1")? {
        lifecycle::Index::read(tx)?
    } else {
        lifecycle::Index::default()
    };
    let mut decisions = Closed::default();
    if exists("jobs_decisions_v1")? {
        let mut statement = tx
            .db
            .prepare(
                "SELECT j.id,j.version,j.data FROM jobs_public_v1 j
             JOIN jobs_decisions_v1 d ON d.id=j.id AND d.version=j.version",
            )
            .map_err(sql)?;
        let mut rows = statement.query([]).map_err(sql)?;
        while let Some(row) = rows.next().map_err(sql)? {
            let id: String = row.get(0).map_err(sql)?;
            let version: i64 = row.get(1).map_err(sql)?;
            let sealed: Vec<u8> = row.get(2).map_err(sql)?;
            let item: Value = tx.read(&format!("catalog:{id}:{version}"), &sealed)?;
            decisions.insert(
                observed(get(&item, "company")?, get(&item, "source")?, &item),
                catalog::evidence::row_code(&item),
            );
        }
    }
    let ignored = daily_ignored(tx)?;
    for job in jobs {
        if index.blocked(&job.company, &job.source)
            || (!ignored.is_empty() && ignored.contains(&hash(job.source.as_bytes())))
            || (!decisions.0.is_empty()
                && decisions.matches(formal(job), catalog::evidence::formal_code(job)))
        {
            result.insert(job.id.clone());
        }
    }
    Ok(result)
}

pub(super) fn daily_ignored(tx: &Records) -> Res<HashSet<String>> {
    use rusqlite::OptionalExtension;
    if !tx
        .db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='daily_v1')",
            [],
            |row| row.get::<_, bool>(0),
        )
        .map_err(sql)?
    {
        return Ok(HashSet::new());
    }
    let data: Option<Vec<u8>> = tx
        .db
        .query_row("SELECT data FROM daily_v1 WHERE id='settings'", [], |row| {
            row.get(0)
        })
        .optional()
        .map_err(sql)?;
    let Some(data) = data else {
        return Ok(HashSet::new());
    };
    let settings: Value = tx.read("daily:v1:settings", &data)?;
    Ok(settings["ignored"]
        .as_object()
        .into_iter()
        .flat_map(|map| map.keys().cloned())
        .collect())
}

fn reviewed(g: &Shared, v: &Value, items: &[Value]) -> Res<()> {
    let (time, saved) = g.preview.as_ref().ok_or("请先核对本次浏览器预览")?;
    if time.elapsed() > Duration::from_secs(600)
        || saved["url"] != v["url"]
        || saved["name"] != v["name"]
    {
        return Err("浏览器预览已失效或来源已更改，请重新授权".into());
    }
    let mut remaining = saved["preview"]["items"]
        .as_array()
        .ok_or("无可用预览")?
        .clone();
    for item in items {
        let i = remaining
            .iter()
            .position(|r| r == item)
            .ok_or("内容与已核对的只读预览不符")?;
        remaining.swap_remove(i);
    }
    Ok(())
}

pub(super) struct CheckedNotice {
    items: Vec<Value>,
    evidence: Vec<Value>,
}

// Only use original clauses from the exact row resolved by for_job_in.
// A stale preview or shortened edit can otherwise remove a hard condition.
// Do not append the whole announcement, neighbouring rows or common clauses.
fn preserve_selected_clauses(row: &Value, draft: &str) -> Res<Option<String>> {
    let mut restored = String::new();
    for fact in row["evidence"].as_array().into_iter().flatten() {
        let key = fact["field"].as_str().unwrap_or_default();
        if fact["scope"] != "job"
            || row["fields"][key] != "conflict"
            || !matches!(fact["status"].as_str(), Some("extracted" | "unrestricted"))
            || !matches!(
                key,
                "duties"
                    | "requirements"
                    | "education"
                    | "degree"
                    | "major"
                    | "language"
                    | "graduation"
                    | "experience"
                    | "skills"
                    | "certificate"
            )
        {
            continue;
        }
        let text = get(fact, "text")?.trim();
        if text.is_empty() || draft.contains(text) {
            continue;
        }
        let label = get(fact, "label")?;
        restored.push_str(&format!("\n{label}：{text}"));
    }
    if restored.is_empty() {
        return Ok(None);
    }
    let merged = format!("{draft}\n\n所选岗位原文补充（来源及行号见公告证据）{restored}");
    text_check(&merged, 18000).map_err(|_| "补回所选岗位原文后内容过长，请核对编辑稿")?;
    Ok(Some(merged))
}

// Decode the submitted original once outside the workspace lock. Never accept
// a client-computed report or copy unrelated vacancies into the selected row.
pub(super) fn notice_rows(v: &Value) -> Res<CheckedNotice> {
    let items = v["items"]
        .as_array()
        .filter(|a| (1..=100).contains(&a.len()))
        .ok_or("每批请勾选 1 至 100 个岗位")?;
    if (v.get("notice").is_some() || v.get("confirmed").is_some()) && v["confirmed"] != true {
        return Err("请先勾选岗位并核对本次公告原文".into());
    }
    let source = Source::make(v)?;
    let report = if let Some(notice) = v.get("notice") {
        let mut input = notice.as_object().ok_or("公告原文格式无效")?.clone();
        if input
            .keys()
            .any(|k| !matches!(k.as_str(), "text" | "attachments" | "attachment_required"))
        {
            return Err("请只提供公告原文和附件".into());
        }
        input.insert("op".into(), json!("search_notice_evidence"));
        input.insert("url".into(), json!(source.url));
        input.insert("company".into(), json!(source.name));
        Some(announcement_evidence::handle(&Value::Object(input))?)
    } else {
        None
    };
    let mut rows = Vec::with_capacity(items.len());
    let mut items = items.clone();
    for item in &mut items {
        if feeds::check_web_link(get(item, "source")?)?.as_str() != source.url {
            return Err("请按公开公告链接分批导入".into());
        }
        let mut original = json!({"source":source.url, "title":get(item,"title")?,
            "company":get(item,"company")?, "city":item["city"].as_str().unwrap_or_default(),
            "jd":get(item,"jd")?});
        if item.get("code").is_some() {
            let code = get(item, "code")?;
            text_check(code, 96)?;
            original["code"] = json!(code);
        }
        if item.get("edited_jd").is_some() {
            return Err("请只提交已勾选岗位的当前编辑稿".into());
        }
        rows.push(match &report {
            Some(data) => {
                // Keep the confirmed edit and the source rendering separately in
                // the sealed notice. The combined text is for screening/import.
                let draft = item["jd"].clone();
                let mut row = announcement_evidence::for_job_in(&original, data);
                if let Some(merged) = preserve_selected_clauses(&row, get(item, "jd")?)? {
                    item["jd"] = json!(merged);
                    original["jd"] = item["jd"].clone();
                    // Re-check the restored draft against the source. This clears
                    // edit-only discrepancies while retaining real source conflicts.
                    row = announcement_evidence::for_job_in(&original, data);
                    row["complete"] = json!(false);
                    row["status"] = json!("review");
                    if let Some(reasons) = row["reasons"].as_array_mut() {
                        reasons.push(json!(
                            "编辑稿缺少同岗原文，筛选文本已另附公告原句，请对照核实"
                        ));
                    }
                }
                // for_job_in returns no identity or job facts for unmatched or
                // ambiguous selections. These drafts cannot attest to a source.
                if row["source"] == original["source"]
                    && row["title"] == original["title"]
                    && row["evidence"]
                        .as_array()
                        .is_some_and(|facts| facts.iter().any(|fact| fact["scope"] == "job"))
                {
                    row["edited_jd"] = draft;
                }
                row
            }
            None => announcement_evidence::for_job(&original),
        });
    }
    Ok(CheckedNotice {
        items,
        evidence: rows,
    })
}

pub(super) fn save(g: &mut Shared, v: &Value, checked: Option<CheckedNotice>) -> Res<Value> {
    let (mut items, evidence) = match checked {
        Some(notice) => (notice.items, Some(notice.evidence)),
        None => (load(v, "items")?, None),
    };
    let rows = evidence.as_deref();
    if !(1..=100).contains(&items.len()) {
        return Err("每批请勾选 1 至 100 个岗位".into());
    }
    let source = Source::make(v)?;
    let browser = match get(v, "kind")? {
        "browser" => {
            reviewed(g, v, &items)?;
            true
        }
        "notice" if rows.is_some_and(|r| r.len() == items.len()) => false,
        _ => return Err("未知的采集方式".into()),
    };
    for j in &mut items {
        if j.get("external_id").is_some() && !browser {
            return Err("公告不能指定第三方职位编号".into());
        }
        if !browser {
            j.as_object_mut().ok_or("岗位格式无效")?.remove("code");
        }
        let link = feeds::check_web_link(get(j, "source")?)?;
        if !browser && link != feeds::check_web_link(&source.url)? {
            return Err("请按公开公告链接分批导入".into());
        }
    }
    catalog::sanitize(&mut items)?;
    let closed = Closed::read(&g.vault.state);
    let result=g.vault.records(|tx|{
        let index=lifecycle::Index::read(tx)?;
        let ignored = daily_ignored(tx)?;
        if index.blocked(&source.name,&source.url) || items.iter().enumerate().any(|(i,j)| {
            let company = j["company"].as_str().unwrap_or_default();
            let url = j["source"].as_str().unwrap_or_default();
            // Trust only the code resolved against the original, never a typed one.
            let code = rows.map(|r| catalog::evidence::row_code(&r[i])).unwrap_or_default();
            index.blocked(company, url)
                || (!closed.0.is_empty() && closed.matches(observed(company, url, j), code))
                || !ignored.is_empty() && ignored.contains(&hash(url.as_bytes()))
        }){
            return Err("所选企业中有已退出或暂停的记录，请取消勾选后重试".into())
        }
        // An observation must not advance, reset, or close an automated feed's evidence.
        let kind=if browser {"浏览器"} else {"公告"};
        let origin=hash(format!("{kind}|{}",source.id).as_bytes());
        let run = uid();
        let page = ObservedPage{source:&origin,base:&source.url,run:&run,items:&items,coverage:Coverage::Observations};
        let d = match rows {
            Some(evidence) => catalog::evidence::ingest_notice(tx, page, evidence)?,
            None => catalog::evidence::ingest(tx, page, catalog::evidence::Level::Platform)?,
        };
        log(tx,json!({"at":now(),"source":format!("{} · {kind}",source.name),"page":1,"read":items.len(),"added":d.added,"changed":d.changed,"duplicate":d.duplicate,"state":"partial","note":"本人勾选的局部记录，未判断全站覆盖或下架。","seconds":0}))?;
        Ok(json!({"added":d.added,"changed":d.changed,"unchanged":d.duplicate}))
    })?;
    if browser {
        g.preview = None;
    }
    Ok(result)
}

// Derive leads on demand so an excluded employer cannot return via a second list.
pub(super) fn employers(tx: &Records, closed: &Closed) -> Res<Value> {
    let index = lifecycle::Index::read(tx)?;
    let ignored = daily_ignored(tx)?;
    let known: HashSet<_> = sources(tx)?
        .into_iter()
        .map(|s| s.name.trim().to_lowercase())
        .collect();
    let mut stmt=tx.db.prepare("SELECT id,version,data FROM jobs_public_v1 j WHERE status!='missing' AND NOT EXISTS(SELECT 1 FROM jobs_decisions_v1 d WHERE d.id=j.id AND d.version=j.version) ORDER BY last_seen DESC,rowid DESC").map_err(sql)?;
    let mut rows = stmt.query([]).map_err(sql)?;
    let mut leads = BTreeMap::new();
    let today = now();
    while let Some(row) = rows.next().map_err(sql)? {
        let id: String = row.get(0).map_err(sql)?;
        let ver: i64 = row.get(1).map_err(sql)?;
        let data: Vec<u8> = row.get(2).map_err(sql)?;
        let j: Value = tx.read(&format!("catalog:{id}:{ver}"), &data)?;
        let name = get(&j, "company")?.trim();
        let url = get(&j, "source")?;
        let normalized = name.to_lowercase();
        if known.contains(&normalized)
            || index.blocked(name, url)
            || closed.contains(name, url, &j)
            || !ignored.is_empty() && ignored.contains(&hash(url.as_bytes()))
            || j["deadline"]
                .as_str()
                .is_some_and(|d| !d.is_empty() && d < today.as_str())
        {
            continue;
        }
        let entry = leads
            .entry(normalized)
            .or_insert_with(|| (name.to_string(), url.to_string(), 0u64));
        entry.2 += 1;
    }
    let mut list: Vec<_> = leads.into_values().collect();
    list.sort_by_key(|r| std::cmp::Reverse(r.2));
    Ok(
        json!({"items":list.into_iter().map(|(name,url,count)|json!({"name":name,"url":url,"count":count})).collect::<Vec<_>>()}),
    )
}
