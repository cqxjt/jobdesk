//! Local, read-only qualification assessment. Never trusts scores, confirmation flags,
//! or summaries as proof. Availability, source identity and recency remain caller gates.
use crate::domain::{has, Job, Rules, Screen};
use chrono::{Datelike, Local, NaiveDate, NaiveDateTime};
use regex::Regex;
use serde::Serialize;
use serde_json::Value;
use std::sync::LazyLock;

macro_rules! rx {
    ($pattern:literal) => {{
        static RE: LazyLock<Regex> =
            LazyLock::new(|| Regex::new($pattern).expect("eligibility pattern"));
        &*RE
    }};
}

#[path = "eligibility/direction.rs"]
mod direction;
#[path = "eligibility/requirements.rs"]
mod requirements;
#[cfg(test)]
#[path = "eligibility/tests.rs"]
mod tests;

#[derive(Clone, Debug, Serialize)]
pub(crate) struct Evidence {
    pub kind: &'static str,
    pub field: &'static str,
    pub outcome: &'static str,
    pub text: String,
    pub fact: String,
    pub reason: String,
}

#[derive(Clone, Debug, Serialize)]
pub(crate) struct Assessment {
    pub level: &'static str,
    pub direction: &'static str,
    pub complete: bool,
    pub recommend: bool,
    pub hard: Vec<String>,
    pub watch: Vec<String>,
    pub preferred: Vec<String>,
    pub fit: Vec<String>,
    pub missing: Vec<String>,
    pub evidence: Vec<Evidence>,
}

impl Assessment {
    pub(crate) fn to_screen(&self) -> Screen {
        let mut watch = self.watch.clone();
        for reason in self.preferred.iter().chain(&self.missing) {
            push_unique(&mut watch, reason);
        }
        if matches!(self.direction, "excluded" | "low") {
            for e in self.evidence.iter().filter(|e| e.outcome == "direction") {
                push_unique(&mut watch, &e.reason);
            }
        }
        Screen {
            level: if self.hard.is_empty() {
                "candidate"
            } else {
                "exclude"
            }
            .into(),
            hard: self.hard.clone(),
            watch,
            fit: self.fit.clone(),
        }
    }
}

fn push_unique(out: &mut Vec<String>, s: &str) {
    if !out.iter().any(|v| v == s) {
        out.push(s.to_owned())
    }
}

fn compact(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

// Keep a literal, bounded excerpt even for a long single-line JD. 'at' is the
// byte offset in the compact match string, never used as a slice index in raw.
fn excerpt(raw: &str, at: usize) -> String {
    let raw = raw.trim();
    if raw.len() <= 180 {
        return raw.to_owned();
    }
    let mut offset = 0;
    let pivot = raw
        .char_indices()
        .find_map(|(i, c)| {
            if offset >= at {
                return Some(i);
            }
            if !c.is_whitespace() {
                offset += c.len_utf8()
            }
            None
        })
        .unwrap_or(raw.len());
    let start = raw[..pivot]
        .char_indices()
        .rev()
        .nth(44)
        .map_or(0, |(i, _)| i);
    raw[start..].chars().take(180).collect()
}

#[derive(Default)]
struct Input<'a> {
    company: &'a str,
    title: &'a str,
    jd: &'a str,
    batch: &'a str,
    notes: &'a str,
    common: &'a str,
    incomplete: bool,
    conflict: bool,
    quality: Option<&'a Value>,
    source: &'a str,
    notice: Option<&'a Value>,
    inactive: bool,
}

struct Quote<'a> {
    field: &'static str,
    raw: &'a str,
    at: usize,
}

struct Check<'a> {
    rules: &'a Rules,
    // The original public preview lacks a personal profile. Preserve its
    // explicit code/CS flags, without inferring personal history or a cohort.
    personal: bool,
    evidence: Vec<Evidence>,
    year_now: u32,
}

impl Check<'_> {
    fn record(
        &mut self,
        kind: &'static str,
        outcome: &'static str,
        quote: Quote<'_>,
        fact: &str,
        reason: &str,
    ) {
        let Quote { field, raw, at } = quote;
        let text = excerpt(raw, at);
        let mut count = 0;
        for e in &self.evidence {
            if e.kind == kind && e.field == field && e.outcome == outcome && e.reason == reason {
                if e.text == text {
                    return;
                }
                count += 1;
                if count == 2 {
                    return;
                }
            }
        }
        self.evidence.push(Evidence {
            kind,
            field,
            outcome,
            text,
            fact: fact.to_owned(),
            reason: reason.to_owned(),
        });
    }

    fn finish(mut self, input: &Input<'_>, direction: &'static str, duties: bool) -> Assessment {
        // Only contradictory statements about the same condition neutralise
        // a rejection. An unrelated unrestricted major never waives coding.
        for kind in [
            "编程",
            "专业",
            "学历",
            "工作经验",
            "工作年限",
            "实习经历",
            "届别",
            "院校",
            "工作语言",
        ] {
            // No minimum duration can coexist with a required work history.
            // No experience required also rules out a minimum duration.
            let applies = |e: &Evidence| {
                e.kind == kind || (kind == "工作年限" && e.kind == "工作经验" && e.outcome == "fit")
            };
            let mut conflict = false;
            let mut positive = false;
            for e in self.evidence.iter().filter(|e| applies(e)) {
                conflict |= e.outcome == "hard";
                positive |= e.outcome == "fit";
            }
            if conflict && positive {
                for e in self
                    .evidence
                    .iter_mut()
                    .filter(|e| applies(e) && matches!(e.outcome, "hard" | "fit"))
                {
                    e.outcome = "watch";
                    e.reason = format!("{kind}条件原文相互矛盾，需核对适用范围");
                }
            }
        }
        if input.conflict {
            // A dispute about salary does not erase an undisputed skill gate.
            let all_work_minima_fail = requirements::all_work_minima_fail(&self, input);
            let fields = input.quality.and_then(|q| q.get("fields")).filter(|v| {
                v.as_object()
                    .is_some_and(|m| m.values().any(|x| x == "conflict"))
            });
            for e in self
                .evidence
                .iter_mut()
                .filter(|e| e.outcome == "hard" && e.kind != "雇主")
            {
                if all_work_minima_fail && e.kind == "工作年限" {
                    e.reason = "工作年限原文有差异，但各项最低要求均高于零经验".into();
                    continue;
                }
                let name = match e.kind {
                    "专业" => "major",
                    "学历" | "院校" => "education",
                    "届别" | "学生身份" | "实习岗位" => "graduation",
                    "编程" | "开发职责" => "skills",
                    "工作经验" | "工作年限" | "实习经历" => "experience",
                    "工作语言" => "language",
                    _ => "requirements",
                };
                if fields.is_none_or(|v| {
                    v[name] == "conflict"
                        || v[e.field] == "conflict"
                        || v["requirements"] == "conflict"
                }) {
                    e.outcome = "watch";
                    e.reason = format!("{}存在来源冲突，需核实同批次权威原文", e.kind);
                }
            }
        }
        let mut q = Assessment {
            level: "eligible",
            direction,
            complete: false,
            recommend: false,
            hard: vec![],
            watch: vec![],
            preferred: vec![],
            fit: vec![],
            missing: vec![],
            evidence: self.evidence,
        };
        let mut qualification = false;
        for e in &q.evidence {
            if matches!(e.field, "jd" | "common_requirements" | "notes")
                && e.outcome != "direction"
                && e.kind != "雇主"
            {
                qualification = true;
            }
            let out = match e.outcome {
                "hard" => &mut q.hard,
                "watch" => &mut q.watch,
                "preferred" => &mut q.preferred,
                "fit" => &mut q.fit,
                "direction" if matches!(direction, "match" | "related") => &mut q.fit,
                _ => continue,
            };
            push_unique(out, &e.reason);
        }
        if input.conflict {
            q.watch
                .push("岗位原文或来源有冲突，需核对版本和适用范围".into())
        }
        if input.incomplete {
            q.missing.push("详情、公告或附件未完整读取".into())
        }
        if !duties {
            q.missing.push("岗位职责原文待补".into())
        }
        if !qualification {
            q.missing.push("任职资格原文待补".into())
        }
        q.complete = q.missing.is_empty();
        // Missing statements are not evidence of a waiver. Keep them separate
        // from explicit personal mismatches and from direction preference.
        if self.personal {
            for (kinds, reason) in [
                (&["学历"][..], "最低学历待核实"),
                (&["专业"][..], "专业范围需核实"),
                (
                    &["届别", "工作经验", "工作年限", "实习经历", "应届资格"][..],
                    "经验与届别待核实",
                ),
            ] {
                if !q
                    .evidence
                    .iter()
                    .any(|e| kinds.contains(&e.kind) && e.outcome != "preferred")
                {
                    q.missing.push(reason.into());
                }
            }
        }
        q.level = if !q.hard.is_empty() {
            "exclude"
        } else if !q.watch.is_empty() || !qualification {
            "review"
        } else {
            "eligible"
        };
        q.recommend = self.personal
            && q.level == "eligible"
            && q.complete
            && q.missing.is_empty()
            && matches!(direction, "match" | "related")
            && !input.inactive;
        q
    }
}

fn assess(input: Input<'_>, r: &Rules, personal: bool) -> Assessment {
    let mut check = Check {
        rules: r,
        personal,
        evidence: vec![],
        year_now: Local::now().year() as u32,
    };
    for (field, raw) in [("company", input.company), ("title", input.title)] {
        let name = compact(raw);
        if personal
            && (name.contains("保险")
                || r.blocked
                    .split([';', '；', ',', '，', '、', '\n'])
                    .map(compact)
                    .any(|t| !t.is_empty() && name.contains(&t)))
        {
            check.record(
                "雇主",
                "hard",
                Quote { field, raw, at: 0 },
                "已设置企业或行业排除",
                "命中排除行业或公司",
            );
        }
    }
    requirements::check(&mut check, &input);
    let (direction, duties) = direction::classify(&mut check, &input);
    check.finish(&input, direction, duties)
}

fn past(deadline: &str) -> bool {
    let s = deadline.trim().replace('T', " ");
    if s.is_empty() {
        return false;
    }
    let now = Local::now().naive_local();
    if let Ok(date) = NaiveDate::parse_from_str(&s, "%Y-%m-%d") {
        return date < now.date();
    }
    ["%Y-%m-%d %H:%M:%S", "%Y-%m-%d %H:%M"]
        .iter()
        .any(|fmt| NaiveDateTime::parse_from_str(&s, fmt).is_ok_and(|d| d < now))
}

fn inactive(s: &str) -> bool {
    matches!(
        s,
        "dismiss"
            | "dismissed"
            | "reject"
            | "rejected"
            | "ignored"
            | "archived"
            | "applied"
            | "submitted"
            | "pending"
            | "expired"
            | "closed"
            | "exited"
            | "blocked"
            | "missing"
            | "未通过"
            | "已撤回"
            | "已投递"
            | "已投"
            | "已过期"
            | "已关闭"
            | "流程结束"
            | "已拒绝"
    )
}

pub(crate) fn evaluate(job: &Job, rules: &Rules) -> Assessment {
    assess(
        Input {
            company: &job.company,
            title: &job.title,
            jd: &job.jd,
            notes: &job.notes,
            batch: &job.batch,
            inactive: job.archived
                || !job.confirmed.is_empty()
                || !job.pending.is_empty()
                || inactive(&job.stage)
                || past(&job.deadline),
            ..Default::default()
        },
        rules,
        true,
    )
}

fn item_input(v: &Value) -> Input<'_> {
    let s = |k: &str| v[k].as_str().unwrap_or_default().trim();
    Input {
        company: s("company"),
        title: s("title"),
        jd: s("jd"),
        batch: s("batch"),
        notes: s("notes"),
        common: s("common_requirements"),
        incomplete: v["incomplete"] == true || v["summary_only"] == true || v["complete"] == false,
        conflict: v["conflict"] == true,
        quality: v.get("quality"),
        source: s("source"),
        notice: v["_proof"].get("notice").or_else(|| v.get("notice")),
        inactive: ["archived", "expired", "applied", "exited", "blocked"]
            .iter()
            .any(|k| v[*k] == true)
            || ["decision", "status", "stage"]
                .iter()
                .any(|k| inactive(s(k)))
            || !s("confirmed").is_empty()
            || !s("pending").is_empty()
            || past(s("deadline"))
            || inactive(v["quality"]["availability"].as_str().unwrap_or_default())
            || inactive(v["quality"]["state"].as_str().unwrap_or_default()),
    }
}

pub(crate) fn evaluate_item(item: &Value, rules: &Rules) -> Assessment {
    assess(item_input(item), rules, true)
}

pub(crate) fn public_preview(item: &Value) -> Assessment {
    assess(item_input(item), &Rules::default(), false)
}

pub(crate) fn screen(name: &str, jd: &str, r: &Rules) -> Screen {
    assess(
        Input {
            title: name,
            jd,
            ..Default::default()
        },
        r,
        true,
    )
    .to_screen()
}
