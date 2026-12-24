//! Current local eligibility is evaluated before any ordering. No company
//! allow-list, captured profile, query text or numeric score can grant access.
use super::*;
use crate::modules::jobs::{eligibility, quality};
use chrono::NaiveDate;

pub(super) fn fit(t: &str) -> &'static str {
    if t.contains("游戏") {
        "结合产品回放与用户行为分析，准备能说明运营判断的实例。"
    } else if t.to_uppercase().contains("AI产品") {
        "突出需求拆解、AI 协作和原型验证，区分模拟测试与真实上线。"
    } else if t.contains("产品策划") {
        "用产品实践说明怎样发现问题、拆分操作步骤并验证效果。"
    } else if t.contains("行业运营") {
        "重点核对信息整理、行业分析和 Excel 建模要求。"
    } else if t.contains("增长") {
        "核实用户增长、门店运营和一线管理的实际经验要求。"
    } else if t.contains("新媒体") {
        "检查是否要求独立投放广告、带团队或培训授课。"
    } else {
        "对照原文核实届别、专业、经验和固定底薪。"
    }
}

fn push(v: &mut Value, k: &str, s: &str) {
    if s.is_empty() {
        return;
    }
    if !v[k].is_array() {
        v[k] = json!([]);
    }
    if let Some(a) = v[k].as_array_mut() {
        if !a.iter().any(|t| t == s) {
            a.push(json!(s));
        }
    }
}

fn strings(v: &Value, k: &str) -> Vec<String> {
    v[k].as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

pub(super) fn assess(
    j: &Job,
    x: &Item,
    rules: &Rules,
    stamp: &str,
    known: bool,
    current: Option<&Value>,
) -> Option<(Rank, Value)> {
    let prior = current
        .and_then(|v| v["quality"]["firstSeen"].as_str())
        .is_some_and(|v| !v.is_empty() && v < stamp);
    let first = !known && !prior && !stamp.is_empty() && x.first == stamp;
    let mut q = quality::daily(j, rules, first, known);
    // The initial projection has no catalog evidence. Rebuild questions
    // from the final observation and eligibility assessment below.
    q["questions"] = json!([]);
    let mut assessment = eligibility::evaluate(j, rules);
    let mut stale = false;
    let mut unavailable = false;
    let mut partial = x.jd.is_empty() || !x.failure.is_empty();
    q["firstSeen"] = json!(x.first);
    q["observedAt"] = json!(x.observed);
    q["publishedAt"] = json!(j.source_date);
    q["verifiedAt"] = json!("");
    q["deadline"] = json!(j.deadline);
    q["availability"] = json!("unknown");
    q["freshness"] = json!(if first {
        "new"
    } else if x.changed {
        "changed"
    } else {
        "history"
    });
    q["level"] = json!(x.level);
    q["source"] = json!(j.source);
    if let Some(v) = current {
        let data = &v["quality"];
        if data["state"] == "exited"
            || v["decision"]
                .as_str()
                .is_some_and(|d| !d.is_empty() && d != "restore")
            || v["status"] == "missing"
        {
            return None;
        }
        if let Some(id) = v["id"].as_str().filter(|id| !id.is_empty()) {
            q["catalogId"] = json!(id);
        }
        for k in [
            "firstSeen",
            "verifiedAt",
            "availability",
            "sourceCount",
            "duplicateGroup",
            "fields",
            "needsRecheck",
            "complete",
        ] {
            if !data[k].is_null() && data[k] != "" {
                q[k] = data[k].clone();
            }
        }
        for k in ["reasons", "questions"] {
            for reason in strings(data, k) {
                push(&mut q, k, &reason);
            }
        }
        if !q["evidence"].is_array() {
            q["evidence"] = json!([]);
        }
        if let (Some(dest), Some(src)) = (q["evidence"].as_array_mut(), data["evidence"].as_array())
        {
            dest.extend(src.iter().cloned());
            for key in [
                "fixed",
                "range",
                "total",
                "commission",
                "bonus",
                "allowance",
                "currency",
            ] {
                if data["fields"][key] == "extracted" {
                    if let Some(proof) = src
                        .iter()
                        .find(|v| v["field"] == key && v["status"] == "extracted")
                    {
                        q["salary"][key] = proof["quote"].clone();
                    }
                }
            }
        }
        if v["version"].is_number() {
            q["version"] = v["version"].clone();
        }
        unavailable = v["expired"] == true
            || data["state"] == "expired"
            || matches!(
                data["availability"].as_str(),
                Some("expired" | "closed" | "missing")
            );
        partial |= v["incomplete"] == true
            || v["summary_only"] == true
            || matches!(data["state"].as_str(), Some("incomplete" | "lead"));
        let observed_row = detail::row(x, &j.source);
        stale = v["conflict"] == true
            || [
                "company",
                "title",
                "city",
                "batch",
                "jd",
                "deadline",
                "source_date",
                "pay",
            ]
            .iter()
            .any(|k| {
                v[*k]
                    .as_str()
                    .is_some_and(|text| text != observed_row[*k].as_str().unwrap_or(""))
            });
        if stale {
            q["conflict"] = json!(true);
            push(
                &mut q,
                "reasons",
                "与采集库最新证据有差异，请先核对原文版本",
            );
        }
        // Evaluate common requirements and stronger current evidence as well.
        if v["common_requirements"]
            .as_str()
            .is_some_and(|s| !s.is_empty())
            || stale
        {
            let other = eligibility::evaluate_item(v, rules);
            if other.direction == "excluded" {
                return None;
            }
            if other.level == "exclude" || assessment.level == "eligible" && other.level == "review"
            {
                assessment = other;
            }
        }
    }
    if assessment.direction == "excluded" {
        return None;
    }
    let date_conflict = x.notes.contains("截止时间冲突");
    if date_conflict {
        q["fields"]["deadline"] = json!("conflict");
        q["conflict"] = json!(true);
        stale = true;
        push(
            &mut q,
            "reasons",
            "截止时间冲突，需核对结构化日期和招聘正文",
        );
    }
    if x.notes.contains("Data[].EndTime 无效") {
        push(&mut q, "questions", "官网截止字段无法解析，请核对原文");
    }
    let date_version = q["version"].clone();
    if let Some(rows) = q["evidence"].as_array_mut() {
        if !x.status_quote.is_empty() {
            rows.push(json!({"field":"availability","status":"extracted","level":x.level,"source":j.source,
                "checkedAt":x.observed,"quote":x.status_quote,"version":date_version}));
        }
        for quote in x.notes.split(" · ").filter(|s| {
            s.starts_with("Data[].EndTime=")
                || s.starts_with("正文「")
                || s.starts_with("Data[].PostDate=")
        }) {
            let published = quote.starts_with("Data[].PostDate=");
            rows.push(json!({"field":if published {"source_date"}else{"deadline"},"level":x.level,"source":j.source,"quote":quote,
                "status":if date_conflict && !published {"conflict"}else{"extracted"},"checkedAt":x.observed,"version":date_version}));
        }
        for row in rows {
            if !row.is_object() {
                continue;
            }
            if row["source"].as_str().unwrap_or("").is_empty() {
                row["source"] = json!(j.source);
            }
            if row["checkedAt"].as_str().unwrap_or("").is_empty()
                && !x.observed.is_empty()
                && row["source"] == j.source
            {
                row["checkedAt"] = json!(x.observed);
            }
        }
    }
    let today = now();
    let date = |s: &str| s.get(..10)?.parse::<NaiveDate>().ok();
    let age = date(&today)
        .zip(date(&j.source_date))
        .map(|(a, b)| (a - b).num_days());
    match age {
        None => push(&mut q, "questions", "发布日期未核实"),
        Some(d) if d < 0 => push(&mut q, "reasons", "发布日期异常，需复查"),
        Some(d) if d > 90 => push(&mut q, "reasons", "发布超过90天，需复查"),
        _ => (),
    }
    if !j.deadline.is_empty() && j.deadline <= today {
        unavailable = true;
        q["availability"] = json!("expired");
        push(&mut q, "reasons", "原文截止时间已到");
    }
    if x.level.is_empty() {
        push(&mut q, "reasons", "历史记录缺少本轮原文证据");
    } else if x.level == "listing" {
        push(&mut q, "questions", "仅有公开清单，待核对独立详情");
    }
    push(&mut q, "reasons", &x.failure);
    if known {
        push(&mut q, "reasons", "已在岗位库，核对已有记录");
    }
    let verified_open = !unavailable
        && q["availability"] == "open"
        && q["verifiedAt"].as_str().is_some_and(|at| !at.is_empty())
        && q["needsRecheck"] == false
        && !stale;
    q["needsRecheck"] = json!(!unavailable && !verified_open);
    q["recommendationEnabled"] = json!(false);
    if verified_open {
        push(&mut q, "reasons", "主推荐尚未启用");
        push(&mut q, "questions", "申请入口需单独核对");
    } else if !unavailable {
        q["availability"] = json!("unknown");
        if !strings(&q, "questions").iter().any(|s| s.contains("在招")) {
            push(&mut q, "questions", "需核实当前在招状态及官方申请入口");
        }
    }
    for reason in &assessment.hard {
        push(&mut q, "reasons", reason);
    }
    for reason in assessment.watch.iter().chain(&assessment.missing) {
        push(&mut q, "questions", reason);
    }
    // No default release of recommendations or automatic drafts before the
    // independent acceptance gate. Eligibility alone cannot assert availability.
    let state = if unavailable {
        "expired"
    } else if assessment.level == "exclude" || q["state"] == "ineligible" {
        "ineligible"
    } else if x.level == "lead" || j.jd.is_empty() {
        "lead"
    } else if partial || !assessment.complete || q["state"] == "incomplete" {
        "incomplete"
    } else if !stale && assessment.level == "eligible" && assessment.direction == "low" {
        "off_direction"
    } else {
        "review"
    };
    q["state"] = json!(state);
    q["direction"] = json!(assessment.direction);
    q["eligibility"] = json!(assessment.level);
    let mut risk = strings(&q, "reasons");
    risk.retain(|reason| !assessment.fit.contains(reason));
    risk.extend(strings(&q, "questions"));
    let grade = match state {
        "expired" | "ineligible" => "排除",
        _ if assessment
            .evidence
            .iter()
            .any(|e| e.kind == "届别" && e.outcome == "watch") =>
        {
            "届别待核"
        }
        "off_direction" => "低相关",
        _ => "待核",
    };
    let score = match state {
        "expired" | "ineligible" => -100,
        "lead" => -50,
        "off_direction" => -25,
        _ if known => -10,
        _ => {
            i32::from(first) * 60
                + i32::from(!first && x.changed) * 30
                + i32::from(assessment.recommend) * 12
                + i32::from(assessment.direction == "match") * 8
                + i32::from(x.level == "detail") * 4
                + i32::from(matches!(age, Some(0..=30))) * 2
                + i32::from(state == "review")
        }
    };
    let rank = Rank {
        grade: grade.into(),
        why: assessment.fit.into_iter().take(3).collect(),
        risk,
        score,
    };
    Some((rank, q))
}
