//! This assessment concerns one posting and its actual hiring channel.
//! A model-supplied URL or anonymous allegation can never grant clearance.
use crate::{domain::*, research::Evidence};
use chrono::{Local, NaiveDate};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::OnceLock,
};

#[derive(Default, Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct RiskState {
    reports: BTreeMap<String, Report>,
    reviews: BTreeMap<String, Review>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Report {
    job: String,
    text: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Review {
    basis: String,
    grade: String,
    note: String,
    at: String,
    checked: Vec<String>,
}

fn site(uri: &str) -> String {
    url::Url::parse(uri)
        .ok()
        .and_then(|u| {
            u.host_str()
                .map(|h| h.trim_start_matches("www.").to_ascii_lowercase())
        })
        .unwrap_or_default()
}
fn platform(j: &Job) -> bool {
    let h = site(&j.source);
    has(&j.source_kind, &["招聘平台", "招聘软件"])
        || [
            "zhipin.com",
            "zhaopin.com",
            "51job.com",
            "liepin.com",
            "lagou.com",
            "job5156.com",
        ]
        .iter()
        .any(|k| h == *k || h.ends_with(&format!(".{k}")))
        || has(
            &j.origin.to_lowercase(),
            &["boss直聘", "boss 直聘", "智联招聘", "猎聘", "前程无忧"],
        )
}
fn abroad(j: &Job) -> bool {
    has(
        &format!("{}{}{}{}", j.city, j.title, j.jd, j.direction),
        &[
            "海外",
            "派驻国外",
            "驻外",
            "驻非",
            "出国",
            "外派",
            "境外",
            "驻中东",
            "国外出差",
        ],
    )
}
fn checks(j: &Job) -> Vec<&'static str> {
    let mut c = vec![
        "核对企业全称、信用代码或其他身份、集团关系与招聘授权",
        "核对招聘主体、合同主体与实际工作地点",
        "核对登记状态、重大违法与欠薪记录",
        "核对岗位实际职责和薪资构成",
    ];
    if platform(j) {
        c.extend([
            "核对官网同岗、中介、外包、收费和招转培情况",
            "对照同城同岗的试用期、离职、加班和薪资兑现反馈",
        ])
    }
    if abroad(j) {
        c.extend([
            "确认雇主、项目地和派驻条件",
            "核对工作许可、证件保管和当地保障",
        ])
    }
    c
}

// Detect a direct demand in the position text, not a reference to a scam.
// Cross-source summaries are never treated as the employer's original words.
fn charges(j: &Job) -> Option<String> {
    static DEMAND: OnceLock<Regex> = OnceLock::new();
    let rx=DEMAND.get_or_init(||Regex::new(concat!(
        r"(?:先|要求|应聘者|须|需|入职[前时要]|面试前|录用前|到岗前|岗前|提前|统一|本人|上岗前|求职者).{0,9}",
        r"(?:(?:交|付|缴|收取|购买|自费).{0,10}(?:入职费|培训费|培训课程|工装费|押金|设备费|服装费|保证金|介绍费|内推费|报名费|建档费|服务费)",
        r"|(?:申请|办|签订).{0,4}(?:培训贷|培训分期|购车贷)|(?:扣押|上交|交出)(?:本人)?(?:护照|身份证))",
        r"|(?:交|缴|支付|收取).{0,8}(?:保证金|培训费|押金).{0,4}(?:方可|才能|才安排|后再)(?:入职|上岗|面试|录用)",
        r"|(?:贷款|分期)培训后(?:入职|上岗)",
        r"|(?:入职费|培训费|押金|保证金|报名费|申请费|应用费).{0,6}(?:转|付).{0,3}(?:私人|个人)(?:账号|账户|收款码)"
    )).unwrap());
    for raw in [&j.jd, &j.pay] {
        for clause in raw.split(['。', '，', ',', '；', ';', '\n', '！', '但', '却']) {
            let c = normalize(clause);
            if !has(
                &c,
                &[
                    "警惕",
                    "切勿",
                    "请勿",
                    "禁止",
                    "谨防",
                    "不会",
                    "不需要",
                    "无需",
                    "不收",
                    "不要求",
                    "严禁",
                    "无须",
                    "毋须",
                    "不得",
                    "不必",
                    "拒绝",
                    "反诈",
                    "如遇",
                    "不允许",
                    "不应",
                    "未要求",
                    "不需",
                    "从不",
                    "不接受",
                    "不扣",
                    "不押",
                    "不向",
                    "一律不",
                    "客户",
                    "消费者",
                    "商户",
                    "未发现",
                    "疑似",
                    "传闻",
                    "网传",
                    "据说",
                    "尚未核实",
                ],
            ) {
                if let Some(m) = rx.find(&c) {
                    return Some(m.as_str().to_string());
                }
            }
        }
    }
    None
}
// Each duplicate retains its source. Never overwrite the reviewed posting or
// infer that another site represents the same actual recruiter.
const UPDATE: &str = "同岗招聘资料变化 · 待复核";
const RELATED: &str = "异源或较早的同岗线索 · 待核对";

pub fn note_update(s: &mut Workspace, existing: &str, new: &Job) -> bool {
    let Ok(old) = s.job(existing) else {
        return false;
    };
    if old.archived
        || !old.pending.is_empty()
        || !old.confirmed.is_empty()
        || (old.jd == new.jd && old.pay == new.pay)
        || normalize(&old.company) != normalize(&new.company)
        || normalize(&old.title) != normalize(&new.title)
        || !old.duplicate(new)
        || crate::feeds::check_web_link(&new.source).is_err()
    {
        return false;
    }
    let (topic, detail) =
        if let Some(quote) = charges(new).filter(|q| charges(old).as_ref() != Some(q)) {
            (
                "reputation",
                format!("新材料出现收费、贷款或扣证要求。摘录“{quote}”"),
            )
        } else {
            let check = screen("", &new.requirements(), &s.rules);
            let Some(reason) = check.hard.iter().find(|k| !old.check.hard.contains(k)) else {
                return false;
            };
            let clause = new
                .jd
                .split(['。', '；', '\n'])
                .find(|p| screen("", p, &s.rules).hard.contains(reason))
                .unwrap_or(&new.jd);
            let topic = if has(reason, &["经验", "实习", "届别"]) {
                "experience"
            } else {
                "education"
            };
            (
                topic,
                format!(
                    "新材料与原资格判断有出入（{reason}）。摘录“{}”",
                    clause.chars().take(350).collect::<String>()
                ),
            )
        };
    let date = |d: &str| {
        NaiveDate::parse_from_str(d.get(..10)?, "%Y-%m-%d")
            .ok()
            .filter(|d| *d <= Local::now().date_naive())
    };
    let earlier =
        matches!((date(&old.source_date),date(&new.source_date)),(Some(a),Some(b)) if a>b);
    let same = old.source == new.source
        || (!platform(old)
            && !platform(new)
            && site(&old.source) == site(&new.source)
            && normalize(&old.city) == normalize(&new.city));
    let via = if same && !earlier { UPDATE } else { RELATED };
    let text = crate::model::clean(&detail, &s.owner);
    let published = date(&new.source_date)
        .map(|d| d.to_string())
        .unwrap_or_default();
    if s.research.iter().any(|e| {
        e.job == existing
            && e.via == via
            && e.text == text
            && e.url == new.source
            && e.published == published
    }) {
        return false;
    }
    let entry = Evidence {
        id: uid(),
        job: existing.into(),
        company: old.company.clone(),
        kind: "other".into(),
        topic: topic.into(),
        text,
        url: new.source.clone(),
        published,
        at: now(),
        via: via.into(),
    };
    s.research.insert(0, entry);
    recheck(s);
    s.event(existing, via, "已保留原岗位，新增资料见企业调查。", "");
    true
}

fn current(e: &Evidence) -> bool {
    NaiveDate::parse_from_str(&e.published, "%Y-%m-%d")
        .is_ok_and(|d| (0..=180).contains(&(Local::now().date_naive() - d).num_days()))
}
fn conflict(s: &Workspace, e: &Evidence) -> bool {
    e.kind == "official"
        && matches!(e.topic.as_str(), "experience" | "education")
        && !has(
            &e.text,
            &[
                "未明确",
                "未规定",
                "未写明",
                "未列",
                "未提",
                "未要求",
                "无硬性",
                "官网未",
                "其他岗位",
                "不同岗位",
                "尚未核实",
                "面经",
                "网传",
            ],
        )
        && !screen("", &e.text, &s.rules).hard.is_empty()
}
fn negative(text: &str) -> bool {
    text.split(['。', '；', '，', '但', '\n']).any(|c| {
        !has(
            c,
            &[
                "未发现",
                "未查到",
                "未见",
                "没有发现",
                "暂无证据",
                "尚未发现",
                "未找到",
                "不存在",
                "严禁",
                "谨防",
                "警惕",
                "不收取",
                "不要",
                "并未",
                "不涉及",
                "禁止",
                "未核实是否",
                "拒绝",
            ],
        ) && has(
            c,
            &[
                "欠薪",
                "拖欠工资",
                "拖欠薪",
                "强制加班",
                "克扣",
                "不发工资",
                "扣押证件",
                "扣押护照",
                "培训贷",
                "招转培",
                "冒用",
                "冒充",
                "保证金",
                "交押金",
                "收取押金",
                "虚假招聘",
                "骗取",
                "试用期辞退",
                "被执行人",
                "经营异常",
                "严重违法",
                "扣绩效",
                "不兑现",
                "违规派遣",
                "变相收费",
                "隐瞒外包",
                "变相销售",
            ],
        )
    })
}

struct Facts<'a> {
    basis: String,
    review: Option<&'a Review>,
    stale: bool,
    reports: Vec<&'a str>,
    events: usize,
    sites: usize,
    recent: usize,
    notices: Vec<(&'a Evidence, &'static str)>,
    grade: &'static str,
    reason: String,
}
fn assess<'a>(s: &'a Workspace, j: &Job) -> Facts<'a> {
    let mut events = BTreeSet::new();
    let mut sites = BTreeSet::new();
    let mut notices = vec![];
    let mut recent = 0;
    let mut ids = vec![];
    let mut updated = false;
    for e in s
        .research
        .iter()
        .filter(|e| e.job == j.id && e.company == j.company)
    {
        ids.push((&e.id, &e.kind, &e.topic, &e.published, &e.text, &e.url));
        let summary = crate::research::summary_key(&e.text);
        let from_update = matches!(e.via.as_str(), UPDATE | RELATED);
        if from_update {
            updated |= e.via == UPDATE;
            notices.push((e, if e.via == UPDATE { UPDATE } else { RELATED }));
        }
        let h = site(&e.url);
        if !h.is_empty() {
            sites.insert(h);
        }
        // Preserve citations. Copied text on other sites cannot add votes.
        if events.insert(summary) {
            if current(e) {
                recent += 1
            }
            if from_update {
                continue;
            }
            if conflict(s, e) && j.check.hard.is_empty() {
                notices.push((e, "资格说法不一致，核对批次和原文"))
            } else if negative(&e.text) {
                notices.push((e, "风险相关表述，核对主体和反证"))
            }
        }
    }
    let reports: Vec<_> = s
        .risk
        .reports
        .iter()
        .filter(|(_, r)| r.job == j.id)
        .map(|(k, r)| (k, r.text.as_str()))
        .collect();
    let basis = hash(
        json!([
            j.id,
            j.company,
            j.source,
            j.source_kind,
            j.origin,
            j.source_ok,
            j.city,
            j.title,
            j.pay,
            j.salary,
            j.batch,
            j.jd,
            j.direction,
            j.source_date,
            ids,
            reports
        ])
        .to_string()
        .as_bytes(),
    );
    let previous = s.risk.reviews.get(&j.id);
    let review = previous.filter(|r| r.basis == basis);
    let stale = previous.is_some() && review.is_none();
    let (grade, reason) = if let Some(clause) = charges(j) {
        (
            "E",
            format!(
                "岗位材料含收费、贷款或扣证要求，已拦截此条招聘，须先核对并纠正原文。“{clause}”"
            ),
        )
    } else if let Some(r) = review {
        let level = match r.grade.as_str() {
            "A" => "A",
            "B" => "B",
            "C" => "C",
            "D" => "D",
            "E" => "E",
            _ => "unknown",
        };
        (level, format!("本人复核 · {}", r.note))
    } else if !reports.is_empty() {
        (
            "D",
            "收到本人风险举报，暂停此岗位备稿和投递，待核查。".to_owned(),
        )
    } else if updated {
        (
            "D",
            "同一岗位的新材料出现风险或资格冲突。请对照官网原文复核，原资料已保留。".to_owned(),
        )
    } else if previous.is_some_and(|r| matches!(r.grade.as_str(), "D" | "E")) {
        (
            "D",
            "原岗位有风险拦截，资料已更新，重新复核后才能解除。".to_owned(),
        )
    } else if !notices.is_empty() {
        (
            "C",
            "发现争议线索，暂存观察区。需查实是否属于本公司、本岗位和本次招聘。".to_owned(),
        )
    } else if stale {
        (
            "unknown",
            "复核后的岗位或来源发生变化，原判断已失效。".to_owned(),
        )
    } else if !j.source_ok || j.source.is_empty() {
        (
            "unknown",
            "尚未核实招聘主体和来源。查不到差评不能证明安全。".to_owned(),
        )
    } else if platform(j) || abroad(j) {
        (
            "unknown",
            "还需按招聘渠道或派驻条件完成专项复核。".to_owned(),
        )
    } else if matches!(j.source_kind.as_str(), "企业岗位" | "公司官网") && j.qualification_ok
    {
        (
            "B",
            "本人已核对官方来源和资格，暂无明确拦截项。仍需了解实际待遇和工作环境。".to_owned(),
        )
    } else {
        (
            "unknown",
            "来源已有记录，经营状况和用工口碑还需查询。".to_owned(),
        )
    };
    Facts {
        basis,
        review,
        stale,
        reports: reports.into_iter().map(|(_, v)| v).collect(),
        events: events.len(),
        sites: sites.len(),
        recent,
        notices,
        grade,
        reason,
    }
}

pub fn grade(s: &Workspace, j: &Job) -> String {
    assess(s, j).grade.to_owned()
}
pub fn suspended(s: &Workspace, j: &Job) -> bool {
    matches!(assess(s, j).grade, "D" | "E")
}
pub fn overview(s: &Workspace, j: &Job) -> Value {
    let f = assess(s, j);
    let notices=f.notices.iter().map(|(e,why)|json!({"id":e.id,"text":e.text,"published":e.published,"host":site(&e.url),"why":why})).collect::<Vec<_>>();
    json!({"grade":f.grade,"reason":f.reason,"basis":f.basis,"review":f.review,"stale":f.stale,
        "platform":platform(j),"abroad":abroad(j),"events":f.events,"sites":f.sites,"recent":f.recent,"checks":checks(j),
        "notices":notices,"reports":f.reports,"direct":charges(j).is_some()})
}
pub fn recheck(s: &mut Workspace) {
    let ids: Vec<_> = s
        .jobs
        .iter()
        .filter(|j| !j.approval.is_empty() && suspended(s, j))
        .map(|j| j.id.clone())
        .collect();
    for id in ids {
        if let Ok(j) = s.job_mut(&id) {
            j.unapprove()
        }
        s.event(&id, "风险拦截已撤销批准", "需复核后重新审核材料", "");
    }
}
pub fn flag(s: &mut Workspace, job: &str, key: &str, text: &str) -> Res<()> {
    s.job(job)?;
    crate::policy::limit(key, 1, 160, "反馈编号")?;
    if s.risk.reports.contains_key(key) {
        return Err("此举报已登记".into());
    }
    let summary = text.trim().chars().take(500).collect::<String>();
    s.risk.reports.insert(
        key.into(),
        Report {
            job: job.into(),
            text: summary,
        },
    );
    recheck(s);
    Ok(())
}
pub fn unflag(s: &mut Workspace, key: &str) {
    s.risk.reports.remove(key);
}

pub fn handle(s: &mut Workspace, v: &Value) -> Res<Value> {
    let id = get(v, "id")?;
    let j = s.job(id)?;
    if j.archived || !j.pending.is_empty() || !j.confirmed.is_empty() {
        return Err("历史、待确认和已归档岗位仅供查看".into());
    }
    let f = assess(s, j);
    if v["basis"] != f.basis {
        return Err("岗位、证据或风险举报已更新，请重新展开复核".into());
    }
    match get(v, "op")? {
        "risk_review" => {
            let level = get(v, "grade")?;
            let note = get(v, "note")?.trim();
            let checked: Vec<String> = load(v, "checked")?;
            let tasks = checks(j);
            if !matches!(level, "A" | "B" | "C" | "D" | "E")
                || checked.iter().any(|c| !tasks.contains(&c.as_str()))
                || checked.len() > tasks.len()
            {
                return Err("请选择有效等级和复核项".into());
            }
            crate::policy::limit(note, 4, 500, "复核依据（至少 4 字）")?;
            if level != "E" && charges(j).is_some() {
                return Err("岗位原文含有明确风险要求，需核对原文并更正后再复核".into());
            }
            if matches!(level, "A" | "B") {
                if !j.source_ok
                    || j.source.is_empty()
                    || !tasks.iter().all(|c| checked.iter().any(|x| x == c))
                {
                    return Err("请先核实来源并完成全部复核项".into());
                }
                if level == "A" && (f.sites < 2 || f.events < 2 || f.recent == 0) {
                    return Err(
                        "评为 A 需不同网站、不同摘要，且至少一条有近 180 天的发布日期".into(),
                    );
                }
            }
            let review = Review {
                basis: f.basis,
                grade: level.into(),
                note: note.into(),
                checked,
                at: now(),
            };
            s.risk.reviews.insert(id.into(), review);
            s.event(id, "记录风险复核", &format!("{level} 级 · {note}"), "");
        }
        "risk_reset" => {
            if s.risk
                .reviews
                .get(id)
                .is_some_and(|r| matches!(r.grade.as_str(), "D" | "E"))
            {
                return Err("拦截记录需重新核对，不能直接清除".into());
            }
            s.risk.reviews.remove(id);
            s.event(id, "撤回风险复核", "恢复依据现有资料的判断", "");
        }
        _ => return Err("不支持该风险操作".into()),
    }
    if !s.job(id)?.approval.is_empty() {
        s.job_mut(id)?.unapprove();
    }
    Ok(json!({"id":id}))
}
#[cfg(test)]
#[path = "risk_tests.rs"]
mod tests;
