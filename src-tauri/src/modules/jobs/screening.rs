//! Reversible catalog preview. Keep the same qualification rules as the job library.
use crate::{
    domain::{has, Rules},
    modules::jobs::eligibility::{self, Assessment},
};
use regex::Regex;
use serde::Serialize;
use serde_json::Value;
use std::sync::LazyLock;

#[derive(Serialize)]
pub(super) struct Report {
    pub level: &'static str,
    pub label: &'static str,
    hard: Vec<Evidence>,
    preferred: Vec<Evidence>,
    watch: Vec<Evidence>,
    pub salary: Salary,
}

// The public card contains only public quotes. Profile facts belong to the
// separate, local quality projection, not the observed job.
#[derive(Serialize)]
struct Evidence {
    kind: &'static str,
    field: &'static str,
    text: String,
}

#[derive(Serialize)]
pub(super) struct Salary {
    pub kind: &'static str,
    label: &'static str,
    text: String,
}

fn value<'a>(item: &'a Value, field: &str) -> &'a str {
    item[field].as_str().unwrap_or_default().trim()
}

static PAY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r"(?i)底薪|月薪|年薪|基本工资|固定工资|基本薪资|固定薪资|综合薪|薪酬|薪资|月收入|年包|提成|[0-9](?:k|千|万|元)/(?:月|年)"
).unwrap()
});
static BASE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r"(?i)(?:底薪|基本工资|固定工资|固定月薪|基本薪资|固定薪资|基本月薪)[为约起每月人民币税前￥¥:： ]{0,10}[0-9]"
).unwrap()
});

static AMOUNT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r"(?i)[0-9](?:[0-9.]*)(?:[ ]*(?:k|千|万|元|人民币))|(?:底薪|月薪|年薪|薪资|基本工资|薪酬|年包|月收入)[约为￥¥:： ]{0,6}[0-9]"
).unwrap()
});

// A job in compensation administration does not by itself disclose pay.
fn pay_signal(text: &str) -> bool {
    let administrative = has(
        text,
        &[
            "薪酬管理",
            "绩效管理",
            "薪资核算",
            "薪资管理",
            "工资核算",
            "薪酬体系",
            "薪酬绩效",
            "提成核算",
            "提成制度",
            "薪酬分析",
            "薪酬设计",
        ],
    );
    !administrative || BASE.is_match(text) || AMOUNT.is_match(text)
}

fn salary(item: &Value) -> Salary {
    let pay = value(item, "pay");
    let mut evidence = Vec::new();
    if !pay.is_empty() && pay_signal(pay) {
        evidence.push(pay);
    }
    for part in value(item, "jd")
        .split(['。', '；', ';', '\n', '\r', '，', ','])
        .map(str::trim)
    {
        if part != pay
            && evidence.len() < 4
            && pay_signal(part)
            && (PAY.is_match(part) || has(part, &["绩效奖金", "佣金", "年终奖", "销售奖金"]))
        {
            evidence.push(part);
        }
    }
    let text = evidence.join(" · ");
    let variable = has(
        &text,
        &[
            "提成",
            "绩效工资",
            "佣金",
            "年终奖",
            "奖金",
            "综合",
            "总包",
            "年包",
            "年薪",
            "补贴",
            "浮动",
            "有责底薪",
        ],
    );
    let (kind, label) = if BASE.is_match(&text) {
        if variable {
            ("mixed", "底薪与其他收入分开核实")
        } else {
            ("base", "有底薪数字，待核条件")
        }
    } else if pay_signal(pay) && pay.chars().any(|c| c.is_ascii_digit())
        || AMOUNT.is_match(&text)
        || has(
            &text,
            &["提成", "绩效工资", "奖金", "补贴", "佣金", "年终奖"],
        ) && !has(&text, &["未披露", "未知", "未提供", "面议"])
    {
        if variable {
            ("variable", "综合或浮动收入，底薪待核")
        } else {
            ("reported", "薪资口径待核")
        }
    } else {
        ("unknown", "固定底薪待核")
    };
    Salary {
        kind,
        label,
        text: text.chars().take(350).collect(),
    }
}

pub(super) fn incomplete(item: &Value) -> bool {
    item["incomplete"] == true
        || value(item, "jd").is_empty()
        || has(value(item, "notes"), &["待核", "不完整"])
}

pub(super) fn inspect(item: &Value) -> Report {
    report(item, eligibility::public_preview(item))
}

pub(super) fn inspect_with(item: &Value, rules: &Rules) -> Report {
    report(item, eligibility::evaluate_item(item, rules))
}

fn report(item: &Value, q: Assessment) -> Report {
    let mut hard = vec![];
    let mut preferred = vec![];
    let mut watch = vec![];
    // Keep the catalog card bounded. Full evidence is available in quality.
    for e in q.evidence {
        let list = match e.outcome {
            "hard" => &mut hard,
            "preferred" => &mut preferred,
            "watch" => &mut watch,
            _ => continue,
        };
        if list.len() < 4 {
            list.push(Evidence {
                kind: e.kind,
                field: e.field,
                text: e.text,
            })
        }
    }
    let (level, label) = if !hard.is_empty() {
        ("hard", "硬性限制")
    } else if incomplete(item)
        || item["conflict"] == true
        || item["summary_only"] == true
        || item["complete"] == false
        || !watch.is_empty()
    {
        ("review", "待核条件")
    } else {
        ("potential", "可能合适")
    };
    Report {
        level,
        label,
        hard,
        preferred,
        watch,
        salary: salary(item),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn check(text: &str) -> Report {
        inspect(&json!({"title":"应用顾问","jd":text}))
    }

    #[test]
    fn ambiguous_modifier_keeps_context_but_does_not_hide_explicit_requirements() {
        let sentence = "熟练使用 Python 和 SQL，掌握可视化工具者优先";
        let r = check(sentence);
        assert_eq!(r.level, "review");
        assert!(r.hard.is_empty());
        assert!(r.watch.iter().any(|v| v.text == sentence));
        assert_eq!(check("须现场写代码，自动化专业优先").level, "hard");
        assert_eq!(check("专业不限，掌握脚本编程者优先").level, "potential");
        assert_eq!(check("仅限计算机专业，了解产品设计者优先").level, "hard");
        assert_eq!(check("无需编程，接受应届毕业生").level, "potential");
    }

    #[test]
    fn public_requirements_need_confirmation_not_an_inferred_personal_mismatch() {
        for text in [
            "岗位职责包括驱动开发与联调",
            "能够独立使用三维软件",
            "仅招2031届毕业生",
            "要求法学本科学历",
            "本科及以上，材料学等相关专业",
            "需具备四年以上行业经验",
            "具备门店销售经验（服装行业优先）",
            "能以粤语和英语作为工作语言",
            "Native French speaker",
            "Fluency in German; Mandarin preferred",
            "Degree in computer science or related discipline",
        ] {
            let r = check(text);
            assert_eq!(r.level, "review", "{text}");
            assert!(r.hard.is_empty() && !r.watch.is_empty());
            assert!(r.watch.iter().all(|q| text.contains(q.text.as_str())));
        }
        for text in [
            "三年行业经验者优先",
            "具备英语读写能力者优先",
            "应届生可投，工作经验不限",
            "配合软件开发团队收集需求",
        ] {
            assert_eq!(check(text).level, "potential", "{text}");
        }
    }

    #[test]
    fn active_rules_do_not_change_the_observation_or_expose_personal_facts_on_the_card() {
        let item =
            json!({"title":"产品运营","jd":"负责用户反馈。仅限经济学专业，经验不限，本科及以上。"});
        let rules = Rules {
            major: "环境工程".into(),
            ..Default::default()
        };
        let r = json!(inspect_with(&item, &rules));
        assert_eq!(r["level"], "hard");
        assert_eq!(r["hard"][0]["text"], "仅限经济学专业");
        assert!(r["hard"][0].get("fact").is_none());
        assert!(!r.to_string().contains("环境工程"));
        assert_eq!(inspect(&item).level, "review");
        assert_eq!(
            inspect_with(
                &item,
                &Rules {
                    major: "经济学".into(),
                    ..rules
                }
            )
            .level,
            "potential"
        );
    }

    #[test]
    fn compensation_administration_is_not_offered_compensation() {
        let r = check("参与薪酬管理与绩效管理，负责工资核算及提成核算。");
        assert_eq!(r.salary.kind, "unknown");
        assert!(r.salary.text.is_empty());
        assert_eq!(
            check("负责薪酬体系设计。基本工资每月6500元，另有销售提成。")
                .salary
                .kind,
            "mixed"
        );
        assert_eq!(check("提供固定月薪8200元").salary.kind, "base");
    }
}
