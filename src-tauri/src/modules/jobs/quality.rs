//! A local projection only. Keep personal rule matches out of the public
//! catalog, attachment records, source workers and stored application history.
use super::eligibility::{self, Assessment};
use crate::domain::{hash, normalize, now, Job, Rules, Workspace};
use serde_json::{json, Value};

fn add_strings(target: &mut Value, values: impl IntoIterator<Item = String>) {
    if !target.is_array() {
        *target = json!([]);
    }
    let list = target.as_array_mut().unwrap();
    for text in values {
        if !text.is_empty() && !list.iter().any(|v| v == &text) {
            list.push(Value::String(text));
        }
    }
}

fn project(mut data: Value, q: Assessment, rules: &Rules, source: &str) -> Value {
    let prior = data["state"].as_str().unwrap_or("review");
    let complete = q.complete && data["complete"].as_bool().unwrap_or(true);
    // A positive degree or experience clause must not hide unread conditions.
    // Availability is a separate check and cannot make missing text complete.
    let qualification_complete = q.complete
        && q.missing.is_empty()
        && data["needsDetail"] != true
        && data["summaryOnly"] != true
        && ![
            "duties",
            "requirements",
            "education",
            "degree",
            "major",
            "skills",
            "graduation",
            "experience",
            "language",
            "certificate",
        ]
        .iter()
        .any(|key| data["fields"][*key] == "read_failed");
    let eligibility = if q.level == "eligible" && !qualification_complete {
        "review"
    } else {
        q.level
    };
    let available = data["availability"].as_str().unwrap_or("unknown");
    // An eligible job still needs an independent check of its official
    // application path, availability and identity. Do not promote a lead.
    let state = if prior == "exited" {
        "exited"
    } else if prior == "expired" || matches!(available, "closed" | "expired") {
        "expired"
    } else if q.level == "exclude" || q.direction == "excluded" {
        "ineligible"
    } else if prior == "lead" {
        "lead"
    } else if data["conflict"] == true {
        "review"
    } else if !q.complete || prior == "incomplete" {
        "incomplete"
    } else if eligibility == "eligible" && q.direction == "low" {
        "off_direction"
    } else {
        "review"
    };
    let verify = available != "open"
        || data["verifiedAt"].as_str().is_none_or(str::is_empty)
        || data["needsRecheck"] == true;
    data["state"] = json!(state);
    data["eligibility"] = json!(eligibility);
    data["direction"] = json!(q.direction);
    data["complete"] = json!(complete);
    data["qualificationComplete"] = json!(qualification_complete);
    let version = hash(&serde_json::to_vec(rules).expect("serializable rules"));
    data["profileVersion"] = json!(&version[..16]);
    let mut reasons = Value::Null;
    add_strings(&mut reasons, q.hard);
    if q.direction == "excluded" {
        add_strings(&mut reasons, ["工作内容属于已排除的方向".to_owned()]);
    }
    add_strings(
        &mut reasons,
        data["reasons"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_owned),
    );
    if !matches!(state, "ineligible" | "expired" | "exited") {
        add_strings(&mut reasons, q.fit.into_iter().take(3));
    }
    data["reasons"] = reasons;
    add_strings(&mut data["questions"], q.missing.into_iter().chain(q.watch));
    if verify && !matches!(state, "expired" | "exited") {
        add_strings(
            &mut data["questions"],
            ["需核实当前在招状态及官方申请入口".into()],
        );
    }
    data["preferred"] = json!(q.preferred);
    // Attribute the decision to its exact field when the source supplied a
    // matching quote. A job's last_seen or publication date is never proof.
    let fields = match data["evidence"].take() {
        Value::Array(fields) => fields,
        _ => Vec::new(),
    };
    for key in [
        "fixed",
        "range",
        "total",
        "commission",
        "bonus",
        "allowance",
        "currency",
    ] {
        if data["fields"][key] != "extracted" {
            continue;
        }
        if let Some(fact) = fields
            .iter()
            .find(|v| v["field"] == key && v["status"] == "extracted")
        {
            data["salary"][key] = fact["quote"].clone();
        }
    }
    let mut evidence = Vec::new();
    for e in q.evidence {
        let proof = fields
            .iter()
            .filter(|v| {
                !e.text.is_empty() && v["quote"].as_str().is_some_and(|s| s.contains(&e.text))
            })
            .max_by_key(|v| {
                (
                    v["row"].is_number(),
                    v["source"] == source,
                    v["field"] == e.field,
                )
            });
        let mut row = proof
            .cloned()
            .unwrap_or_else(|| json!({"source":source,"checkedAt":""}));
        if row["field"].is_null() {
            row["field"] = json!(e.field);
        }
        row["kind"] = json!(e.kind);
        row["status"] = json!(e.outcome);
        row["quote"] = json!(e.text);
        row["reason"] = json!(e.reason);
        row["fact"] = json!(e.fact);
        evidence.push(row);
    }
    evidence.extend(fields);
    data["evidence"] = Value::Array(evidence);
    data
}

fn closed(job: &Job) -> bool {
    job.archived
        || !job.confirmed.is_empty()
        || !job.pending.is_empty()
        || matches!(
            job.stage.as_str(),
            "已拒绝" | "已撤回" | "流程结束" | "未通过"
        )
}

pub(crate) fn daily(job: &Job, rules: &Rules, first: bool, known: bool) -> Value {
    job_projection(job, rules, first, known).0
}

// Manual review may keep a formal job in the old rotation. Its visible
// qualification must still say review if source information is missing.
pub(crate) fn formal(job: &Job, rules: &Rules) -> (Value, bool) {
    job_projection(job, rules, false, true)
}

fn job_projection(job: &Job, rules: &Rules, first: bool, known: bool) -> (Value, bool) {
    let expired = !job.deadline.is_empty()
        && crate::policy::canonical_date(&job.deadline).is_ok_and(|t| t < now());
    let state = if closed(job) {
        "exited"
    } else if expired {
        "expired"
    } else {
        "review"
    };
    let data = json!({
        "state":state, "freshness":if first && !known { "new" } else { "history" },
        "source":job.source, "publishedAt":job.source_date, "firstSeen":"", "verifiedAt":"", "deadline":job.deadline,
        "availability":if expired { "expired" } else { "unknown" },
        "salary":{"fixed":(job.salary > 0).then_some(job.salary),"reported":job.pay}
    });
    let q = eligibility::evaluate(job, rules);
    let clear = q.level == "eligible";
    (project(data, q, rules, &job.source), clear)
}

pub(crate) fn catalog(item: &mut Value, workspace: &Workspace) {
    let q = eligibility::evaluate_item(item, &workspace.rules);
    // Only the two internal screening passes need the original notice.
    // Full text and the edited draft are available separately via search_history.
    if let Some(row) = item.as_object_mut() {
        row.remove("notice");
    }
    let mut data = item["quality"].take();
    if !data.is_object() {
        data = crate::catalog::evidence::assess(item);
    }
    let source = item["source"].as_str().unwrap_or_default();
    data["source"] = json!(source);
    data["version"] = item["version"].clone();
    data["observedAt"] = item["last_seen"].clone();
    data["salary"] = json!({"reported":item["pay"].as_str().unwrap_or_default()});
    let company = normalize(item["company"].as_str().unwrap_or_default());
    let title = normalize(item["title"].as_str().unwrap_or_default());
    let city = normalize(item["city"].as_str().unwrap_or_default());
    let batch = normalize(item["batch"].as_str().unwrap_or_default());
    let code = crate::catalog::evidence::row_code(item);
    // An announcement URL alone may refer to many distinct positions.
    let known = workspace.jobs.iter().find(|j| {
        let other = crate::catalog::evidence::formal_code(j);
        !source.is_empty()
            && j.source == source
            && (code.is_empty() || other.is_empty() || code == other)
            && normalize(&j.company) == company
            && normalize(&j.title) == title
            && normalize(&j.city) == city
            && normalize(&j.batch) == batch
    });
    if known.is_some_and(closed) || matches!(item["decision"].as_str(), Some("dismiss" | "reject"))
    {
        data["state"] = json!("exited");
    }
    data["freshness"] = json!(match item["status"].as_str() {
        Some("new") if known.is_none() => "new",
        Some("changed") => "changed",
        _ => "history",
    });
    item["quality"] = project(data, q, &workspace.rules, source);
}
