//! Field disclosure and freshness are independent of personal eligibility.
use super::*;
use regex::Regex;
use std::collections::BTreeMap;
use std::sync::LazyLock;

const DIRECT: &[&str] = &[
    "company",
    "title",
    "source",
    "external_id",
    "batch",
    "city",
    "source_date",
    "deadline",
    "pay",
    "common_requirements",
];
const ATTRIBUTES: &[(&str, &str, &str)] = &[
    (
        "duties",
        r"岗位职责|工作职责|职位职责|工作内容|主要职责|负责|参与|承担|跟进|跟踪|协助|维护|推进|运营.*产品",
        "",
    ),
    (
        "requirements",
        r"任职要求|任职资格|岗位要求|招聘要求|职位要求|资格条件|任职条件|学历|本科|硕士|大专|专业|经验|应届|毕业生|年工作|熟练|必须|须具备",
        "",
    ),
    (
        "major",
        "专业|学科",
        r"专业(?:要求)?[:：]?(?:不限|无限制)|不限专业|无专业限制",
    ),
    (
        "education",
        "学历|本科|学士|硕士|博士|大专|专科|中专|高中",
        r"学历(?:要求)?[:：]?不限|不限学历|无学历限制",
    ),
    (
        "graduation",
        r"届别|20[0-9]{2}届|应届|毕业时间|毕业生",
        r"不限届|届别不限|毕业时间不限",
    ),
    (
        "experience",
        r"经验|工作年限|年工作|年从业",
        r"经验(?:要求)?[:：]?不限|不限经验|无需(?:工作)?经验|无经验要求",
    ),
    (
        "skills",
        r"技能|熟练|掌握|熟悉|编程|[Pp]ython|[Ee]xcel|代码|证书|资格证",
        r"技能不限|无技能要求",
    ),
    (
        "language",
        r"语言要求|英语|日语|外语|四级|六级|CET|雅思|托福",
        r"(?:语言|语种|英语|外语)(?:要求)?[:：]?不限|无外语要求",
    ),
    (
        "fixed",
        r"(?:底薪|固定月薪|基本工资|固定工资|基本薪资|固定薪资)[为约税前人民币￥¥:： ]{0,8}[0-9]",
        "",
    ),
    (
        "range",
        r"(?i)[0-9]+(?:\.[0-9]+)?(?:[千万元k])?[-~至—–][0-9]+(?:\.[0-9]+)?(?:[千万元k])",
        "",
    ),
    ("total", r"总包|年包|综合薪资|综合年薪", ""),
    ("commission", r"提成|佣金", ""),
    ("bonus", r"绩效工资|年终奖|奖金|绩效薪资", ""),
    ("allowance", r"补贴|津贴", ""),
    ("currency", r"人民币|美元|日元|港元|欧元|CNY|USD|RMB|￥", ""),
];
static RULES: LazyLock<Vec<(&str, Regex, Option<Regex>)>> = LazyLock::new(|| {
    ATTRIBUTES
        .iter()
        .map(|&(k, p, free)| {
            (
                k,
                Regex::new(p).unwrap(),
                (!free.is_empty()).then(|| Regex::new(free).unwrap()),
            )
        })
        .collect()
});

struct Fact<'a> {
    status: &'static str,
    quote: &'a str,
}
type Facts<'a> = BTreeMap<&'static str, Fact<'a>>;
fn facts(item: &Value) -> Facts<'_> {
    let mut facts = BTreeMap::new();
    for &k in DIRECT {
        let value = if k == "common_requirements" {
            string(&item["_proof"]["notice"], k)
        } else {
            string(item, k)
        };
        if !value.is_empty() {
            facts.insert(
                k,
                Fact {
                    status: "extracted",
                    quote: value,
                },
            );
        }
    }
    let jd = string(item, "jd");
    let common = string(&item["_proof"]["notice"], "common_requirements");
    let parts: Vec<_> = [jd, common, string(item, "pay")]
        .into_iter()
        .flat_map(|t| t.split(['。', '\n', '\r', '；', ';', '，', ',']))
        .map(str::trim)
        .filter(|q| {
            !q.is_empty()
                && !has(
                    q,
                    &[
                        "待核",
                        "未披露",
                        "未说明",
                        "详情缺失",
                        "读取失败",
                        "详见附件",
                        "尚未公布",
                        "未提及",
                    ],
                )
        })
        .collect();
    for (key, pattern, free) in RULES.iter() {
        for &part in &parts {
            if !pattern.is_match(part) {
                continue;
            }
            if *key == "major"
                && has(
                    part,
                    &[
                        "专业能力",
                        "专业知识",
                        "专业技能",
                        "专业素养",
                        "专业水平",
                        "专业服务",
                        "专业团队",
                        "专业性",
                    ],
                )
                && !has(
                    part,
                    &["专业要求", "专业不限", "不限专业", "相关专业", "专业限制"],
                )
            {
                continue;
            }
            let trimmed = part.trim_end_matches([':', '：']).trim();
            if matches!(*key, "duties" | "requirements")
                && pattern.find(trimmed).is_some_and(|m| m.as_str() == trimmed)
            {
                continue;
            }
            if *key == "fixed" && has(part, &["无底薪", "有责底薪", "不含底薪", "底薪面议"])
            {
                continue;
            }
            let unrestricted = free.as_ref().is_some_and(|p| p.is_match(part))
                && !has(part, &["是否", "并非", "不是", "不代表", "不接受"]);
            facts.insert(
                *key,
                Fact {
                    status: if unrestricted {
                        "unrestricted"
                    } else {
                        "extracted"
                    },
                    quote: part,
                },
            );
            break;
        }
    }
    facts
}

fn evidence(item: &Value, field: &str, status: &str, quote: &str) -> Value {
    let proof = &item["_proof"];
    json!({"field":field,"status":status,"quote":quote.chars().take(480).collect::<String>(),
        "source":string(item,"source"),"checkedAt":string(proof,"at"),"version":string(proof,"version"),
        "level":proof["level"].as_str().unwrap_or("legacy"),"reason":"","fact":""})
}
fn conflict_key(key: &str) -> bool {
    matches!(
        key,
        "major"
            | "education"
            | "graduation"
            | "experience"
            | "skills"
            | "language"
            | "deadline"
            | "duties"
            | "requirements"
            | "fixed"
            | "title"
    )
}
pub(super) fn evaluate(item: &Value, all: &[Value], first: &str, now: NaiveDateTime) -> Value {
    let valid = validity(item, all, now);
    let mut states = json!({});
    for &k in DIRECT {
        states[k] = json!("not_stated")
    }
    for (k, ..) in ATTRIBUTES {
        states[*k] = json!("not_stated")
    }
    let mut evidence_rows = vec![];
    let mut questions = Vec::new();
    let mut reasons = Vec::new();
    let current: Vec<_> = all.iter().filter(|x| live(x)).collect();
    let failed = !current.is_empty() && current.iter().all(|x| level(x) == Level::ReadFailed);
    let primary = current
        .iter()
        .copied()
        .filter(|x| x["jd"] == item["jd"] && !partial(x))
        .max_by_key(|x| (level(x).weight(), string(&x["_proof"], "at")))
        .unwrap_or(item);
    let notice = &item["_proof"]["notice"];
    let summary_only = matches!(
        level(primary),
        Level::Lead | Level::Platform | Level::ReadFailed
    ) || has(
        string(primary, "notes"),
        &["仅保留", "仅列表", "仅摘要", "仅标题"],
    ) || has(
        string(primary, "jd"),
        &["仅列出职位", "仅有标题", "仅有摘要"],
    );
    let primary_facts = facts(item);
    for (&field, f) in &primary_facts {
        states[field] = json!(f.status);
        let origin = if f.quote == string(primary, field) || string(primary, "jd").contains(f.quote)
        {
            primary
        } else {
            item
        };
        let mut row = evidence(origin, field, f.status, f.quote);
        if !string(notice, "jd").is_empty()
            && string(item, "jd").contains(f.quote)
            && !string(notice, "jd").contains(f.quote)
            && !DIRECT.contains(&field)
        {
            row["scope"] = json!("reviewed");
            row["reason"] = json!("本人核对稿，原始行另存");
        }
        evidence_rows.push(row);
    }
    let mut conflict = false;
    if let Some(fields) = notice["fields"].as_object() {
        for (field, value) in fields {
            if value == "conflict" {
                conflict = true
            }
            if value == "conflict"
                || value == "read_failed"
                || value == "unrestricted"
                || states[field].is_null()
                || states[field] == "not_stated"
            {
                states[field] = value.clone();
            }
        }
    }
    for src in &current {
        if partial(src) || level(src).weight() < Level::Listing.weight() {
            continue;
        }
        if src["jd"] == item["jd"]
            && src["title"] == item["title"]
            && src["deadline"] == item["deadline"]
            && src["pay"] == item["pay"]
            && src["_proof"]["notice"]["common_requirements"] == notice["common_requirements"]
        {
            continue;
        }
        for (field, f) in facts(src) {
            if !conflict_key(field) {
                continue;
            }
            if let Some(original) = primary_facts.get(field) {
                if original.status != f.status
                    || original
                        .quote
                        .split_whitespace()
                        .ne(f.quote.split_whitespace())
                {
                    states[field] = json!("conflict");
                    conflict = true;
                    if evidence_rows.len() < 96 {
                        evidence_rows.push(evidence(src, field, "conflict", f.quote));
                    }
                }
            }
        }
    }
    if let Some(attached) = notice["evidence"].as_array() {
        for raw in attached {
            let mut extra = raw.clone();
            extra["quote"] = json!(string(raw, "text").chars().take(480).collect::<String>());
            extra.as_object_mut().unwrap().remove("text");
            if extra["source"].is_null() {
                extra["source"] = item["source"].clone()
            }
            if extra["checkedAt"].is_null() {
                extra["checkedAt"] = json!(string(notice, "captured_at"))
            }
            if extra["status"].is_null() {
                extra["status"] = states[string(raw, "field")].clone()
            }
            extra["level"] = json!("notice");
            evidence_rows.push(extra);
        }
    }
    if failed {
        for &(k, ..) in ATTRIBUTES.iter().take(8) {
            states[k] = json!("read_failed")
        }
    }
    states["availability"] = json!("not_stated");
    if let Some(check) = valid.check {
        states["availability"] = json!("extracted");
        evidence_rows.push(
            json!({"field":"availability","status":"extracted","source":check["source"],
            "quote":"","fact":check["state"],"reason":"官方状态核验","checkedAt":check["at"],
            "version":check["version"],"level":"official"}),
        );
    }
    let missing = |k: &str| !matches!(states[k].as_str(), Some("extracted" | "unrestricted"));
    for (k, label) in [
        ("company", "招聘主体"),
        ("title", "岗位名称"),
        ("batch", "批次"),
        ("city", "地点或范围"),
        ("source", "来源链接"),
        ("duties", "职责原文"),
        ("requirements", "任职资格原文"),
    ] {
        if missing(k) {
            questions.push(label)
        }
    }
    let raw_missing =
        failed || partial(item) || summary_only || missing("duties") || missing("requirements");
    if failed {
        reasons.push("详情读取失败，保留上次正文")
    } else if raw_missing {
        reasons.push("职责、任职资格或附件原文待补齐")
    }
    if conflict {
        reasons.push("来源或公共条件存在冲突，需核对原文")
    }
    if let Some(issues) = notice["reasons"].as_array() {
        reasons.extend(issues.iter().filter_map(Value::as_str));
    }
    if !valid.ended() && valid.availability != "open" {
        questions.push("官方申请路径和当前在招状态")
    }
    if valid.recheck {
        reasons.push(if valid.old {
            "发布时间已超过90天，优先复查在招状态"
        } else {
            "需复查发布时间或在招状态"
        })
    }
    let complete = questions.is_empty()
        && !raw_missing
        && !conflict
        && !valid.recheck
        && valid.availability == "open";
    let state = if matches!(item["decision"].as_str(), Some("dismiss" | "reject")) {
        reasons.push("本人已退出此岗位");
        "exited"
    } else {
        match valid.availability {
            "expired" => {
                reasons.push("已过申请截止时间");
                "expired"
            }
            "closed" => {
                reasons.push("官方已关闭或撤回");
                "exited"
            }
            "missing" => {
                reasons.push("完整清单连续两次未见，疑似下架");
                "review"
            }
            _ if matches!(level(primary), Level::Lead | Level::Platform) => "lead",
            _ if conflict => "review",
            _ if raw_missing => "incomplete",
            _ => "review",
        }
    };
    json!({"state":state,"complete":complete,"conflict":conflict,"summaryOnly":summary_only,
        "availability":valid.availability,"needsRecheck":valid.recheck,"needsDetail":raw_missing,"olderThan90Days":valid.old,
        "canonicalUrl":canonical_url(string(item,"source")).unwrap_or_default(),
        "sourceCount":all.len(),"duplicateGroup":scoped::group(item),
        "firstSeen":first,"publishedAt":string(item,"source_date"),
        "verifiedAt":valid.check.map(|c|string(c,"at")).unwrap_or(""),"deadline":valid.deadline,
        "reasons":reasons,"questions":questions,"fields":states,"evidence":evidence_rows})
}
