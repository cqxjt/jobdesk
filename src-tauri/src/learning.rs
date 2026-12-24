//! Local-only feedback. Ranking is a view: it cannot alter job eligibility,
//! documents, search coverage, personal facts, permissions or submissions.
use crate::domain::*;
use crate::modules::jobs::quality;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

const DEFAULT: [u8; 6] = [25, 20, 20, 15, 10, 10];
const CAUSES: [(&str, &[&str]); 12] = [
    (
        "电话获客",
        &["电话销售", "电销", "电话获客", "陌生电话", "陌拜", "外呼"],
    ),
    ("产品演示", &["演示", "展示", "讲解", "售前"]),
    ("客户培训", &["培训", "授课", "教学", "讲师"]),
    ("项目交付", &["实施", "交付", "项目协调"]),
    (
        "海外业务",
        &["海外", "驻外", "出海", "国际销售", "海外项目"],
    ),
    ("汽车渠道", &["汽车渠道", "整车销售", "4s", "汽车经销"]),
    ("AI 落地", &["ai应用", "ai产品", "智能体", "大模型应用"]),
    ("技术门槛", &["技术", "开发", "编程", "算法"]),
    ("项目契合度", &[]),
    ("应届机会", &[]),
    ("固定底薪", &[]),
    ("工作地点", &[]),
];

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Vote {
    id: String,
    job: String,
    at: String,
    company: String,
    round: String,
    kind: String,
    stars: u8,
    reasons: Vec<String>,
    note: String,
    scope: String,
    active: bool,
    learn: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Learning {
    base: [u8; 6],
    votes: Vec<Vote>,
    frozen: bool,
    delta: BTreeMap<String, i8>,
    seen: BTreeMap<String, u64>,
    tick: u64,
    history: Vec<Value>,
    miss: u8,
}
impl Default for Learning {
    fn default() -> Self {
        Self {
            base: DEFAULT,
            votes: vec![],
            frozen: false,
            delta: BTreeMap::new(),
            seen: BTreeMap::new(),
            tick: 0,
            history: vec![],
            miss: 0,
        }
    }
}
#[derive(Clone, Debug, Serialize)]
struct Row {
    quality: Value,
    lane: String,
    segment: String,
    bucket: String,
    why: String,
    low: f32,
    high: f32,
    points: [Option<u8>; 6],
    weights: [u8; 6],
    details: [String; 6],
    base: f32,
    priority: f32,
    seen: u64,
    applied: Vec<String>,
}
fn replay(votes: &[Vote]) -> BTreeMap<String, i8> {
    let mut out = BTreeMap::new();
    let mut firms = BTreeMap::<_, BTreeSet<String>>::new();
    let mut rounds = BTreeMap::<_, BTreeSet<&str>>::new();
    let mut signs = BTreeMap::<_, BTreeSet<bool>>::new();
    // Replay in original order. One multi-select rating has just two points
    // to allocate across ALL eligible causes, even when many cross the gate.
    for v in votes
        .iter()
        .filter(|v| v.active && v.learn && v.kind == "偏好" && v.stars != 3)
    {
        let mut eligible = vec![];
        for tag in &v.reasons {
            let companies = firms.entry(tag).or_default();
            companies.insert(normalize(&v.company));
            let batches = rounds.entry(tag).or_default();
            if !v.round.is_empty() {
                batches.insert(&v.round);
            }
            let directions = signs.entry(tag).or_default();
            directions.insert(v.stars > 3);
            if directions.len() > 1 {
                out.remove(tag);
            } else if companies.len() >= 3 && batches.len() >= 2 {
                eligible.push((tag, (companies.len() / 3 * 2).min(5) as i8));
            }
        }
        let mut remaining = 2;
        for _ in 0..2 {
            for &(tag, target) in &eligible {
                if remaining == 0 {
                    break;
                }
                let n = out.entry(tag.clone()).or_insert(0i8);
                if n.abs() < target {
                    *n += if v.stars > 3 { 1 } else { -1 };
                    remaining -= 1;
                }
            }
        }
    }
    out
}
fn related(tag: &str, body: &str) -> bool {
    CAUSES
        .iter()
        .find(|(t, _)| *t == tag)
        .is_some_and(|(_, keys)| has(body, keys))
}
fn split(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(['、', ';', ',', '，', '；', '\n', '/'])
        .map(normalize)
        .filter(|e| !e.is_empty())
}
fn segment(j: &Job) -> String {
    let title = normalize(&format!("{} {}", j.title, j.direction));
    for (label, keys) in [
        ("汽车", &["汽车", "整车", "4s", "车企"][..]),
        ("智能应用", &["ai", "人工智能", "大模型", "智能体"]),
        ("智能制造", &["工业", "机器人", "自动化", "设备", "机械"]),
        ("能源", &["电力", "风电", "光伏", "能源", "电池"]),
        ("基础建设", &["建造", "建筑", "路桥", "基建", "施工"]),
        ("环境", &["环保", "水处理", "环境", "生态"]),
        ("物流", &["运输", "物流", "货代", "快递"]),
        ("零售", &["零售", "门店", "消费", "电商"]),
    ] {
        if has(&title, keys) {
            return label.into();
        }
    }
    if j.direction.trim().is_empty() {
        "领域待核".into()
    } else {
        j.direction.trim().to_owned()
    }
}
fn quota(j: &Job) -> Option<u8> {
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    let re=RE.get_or_init(||regex::Regex::new(r"(?:本岗(?:位)?|该岗位|本职位|该职位)(?:计划|拟)?(?:招聘人数|招聘|招收|招录|招募|名额|招)[:：约为 ]*([0-9]{1,5})[名人]").unwrap());
    let n = re.captures(&j.jd)?.get(1)?.as_str().parse::<u32>().ok()?;
    (n > 0).then_some(if n >= 10 { 2 } else { 1 })
}
fn data(
    s: &Workspace,
    j: &Job,
    owner: &str,
    direction: &str,
) -> (String, [Option<u8>; 6], [String; 6]) {
    let title = normalize(&format!("{} {}", j.title, j.direction));
    let body = normalize(&format!("{} {}", j.title, j.jd));
    let direct = direction == "match"
        || direction == "unknown"
            && split(&s.rules.directions).any(|k| k != "其他" && title.contains(&k));
    let skills = [
        "演示",
        "方案",
        "沟通",
        "培训",
        "协调",
        "设备",
        "excel",
        "cad",
        "调研",
        "数据分析",
        "设计",
        "模型",
        "原型",
        "运营",
        "讲解",
        "交付",
        "图纸",
        "测试",
    ];
    let hits: Vec<_> = skills
        .into_iter()
        .filter(|w| body.contains(w) && owner.contains(w))
        .collect();
    let adjacent = direction == "related"
        || direction == "unknown"
            && (!hits.is_empty()
                || has(
                    &body,
                    &[
                        "培训",
                        "产品演示",
                        "交付",
                        "实施",
                        "项目协调",
                        "售前",
                        "客户成功",
                        "讲解",
                        "渠道",
                        "用户体验",
                        "方案",
                    ],
                ));
    let lane = if direct {
        "熟悉"
    } else if adjacent {
        "相邻"
    } else {
        "探索"
    };
    let new = if has(
        &body,
        &[
            "经验不限",
            "工作经验不限",
            "无需经验",
            "接受应届",
            "应届生可投",
            "不限经验",
        ],
    ) {
        Some(2)
    } else if has(
        &body,
        &["应届", "毕业", "项目经验", "校招", "经验优先", "届"],
    ) || j.batch.contains("校招")
    {
        Some(1)
    } else {
        None
    };
    let pay = if j.salary == 0 || s.rules.floor == 0 {
        None
    } else if j.salary >= s.rules.floor {
        Some(2)
    } else {
        Some(0)
    };
    let city = if s.rules.cities.is_empty() || j.city.is_empty() {
        None
    } else if split(&s.rules.cities.replace(' ', "、")).any(|k| j.city.contains(&k))
        || s.rules.overseas && has(&body, &["长期驻外", "海外派驻"])
    {
        Some(2)
    } else {
        Some(1)
    };
    let n = quota(j);
    let score = [
        Some(if direct {
            2
        } else if adjacent {
            1
        } else {
            0
        }),
        if owner.is_empty() || j.jd.is_empty() || hits.is_empty() {
            None
        } else {
            Some(if hits.len() >= 3 { 2 } else { 1 })
        },
        new,
        pay,
        city,
        n,
    ];
    let detail = [
        format!("{lane}方向，按意向与工作内容比对"),
        if hits.is_empty() {
            "暂无足够的共同关键词".into()
        } else {
            format!("项目关键词重合 {}，需对照实际贡献", hits.join("、"))
        },
        match new {
            Some(2) => "明确接受应届或经验不限",
            Some(_) => "有届别、项目或毕业生要求，需核对",
            _ => "经验条件待核",
        }
        .into(),
        if pay.is_some() {
            format!("固定月薪 ¥{}，偏好 ¥{} 起", j.salary, s.rules.floor)
        } else {
            "未确认固定底薪或未设偏好".into()
        },
        match city {
            Some(2) => "优先城市或可长期派驻",
            Some(_) => "其他城市，保留机会",
            _ => "地点待核",
        }
        .into(),
        match n {
            Some(2) => "本岗明确招 10 人及以上",
            Some(_) => "本岗明确招 1–9 人",
            _ => "未提取到该岗位明确名额",
        }
        .into(),
    ];
    (lane.into(), score, detail)
}
#[cfg(test)]
fn evaluate(s: &Workspace) -> BTreeMap<String, Row> {
    let (rows, error) = evaluate_with_exits(s, &BTreeSet::new());
    assert!(error.is_none(), "{error:?}");
    rows
}

fn evaluate_with_exits(
    s: &Workspace,
    exited: &BTreeSet<String>,
) -> (BTreeMap<String, Row>, Option<String>) {
    use crate::modules::analysis::{scores, ScoreInput};
    let owner = normalize(&format!(
        "{} {} {}",
        s.owner.projects, s.owner.skills, s.owner.activity
    ));
    let mut pending = Vec::with_capacity(s.jobs.len());
    let mut inputs = Vec::with_capacity(s.jobs.len());
    for j in &s.jobs {
        let (mut quality, clear) = quality::formal(j, &s.rules);
        if exited.contains(&j.id) {
            quality["state"] = json!("exited");
            quality["reasons"] = json!(["企业、来源或岗位已退出，保留历史记录"]);
        }
        let risk = crate::risk::grade(s, j);
        let (bucket, why) = if quality["state"] == "exited" {
            ("history", "已退出、已归档、已投递或待核回执")
        } else if matches!(quality["state"].as_str(), Some("ineligible" | "expired"))
            || !j.check.hard.is_empty()
            || j.check.level == "expired"
            || risk == "E"
        {
            ("excluded", "硬性不符、截止或明确严重风险")
        } else if quality["direction"] == "low" {
            ("observe", "工作内容与当前意向的关联较低")
        } else if risk == "C" {
            ("observe", "风险为 C 级，建议观察")
        } else if !matches!(risk.as_str(), "A" | "B") {
            ("watch", "风险资料不足或存在争议")
        } else if s
            .learning
            .votes
            .iter()
            .any(|v| v.active && v.job == j.id && v.kind == "纠错")
        {
            ("watch", "本人已反馈信息有误，核实后可撤销反馈")
        } else if !clear
            || !j.qualification_ok
                && (quality["complete"] != true || quality["qualificationComplete"] != true)
        {
            ("watch", "资格或职责证据待核实")
        } else {
            // Legacy rotation is a review queue. It never confers a verified
            // recommendation, even for an owner-reviewed formal job.
            ("open", "可参与库内排序，仍需核实详情与在招状态")
        };
        let (lane, points, details) = data(
            s,
            j,
            &owner,
            quality["direction"].as_str().unwrap_or("unknown"),
        );
        let mut weights = s.learning.base;
        let mut applied = vec![];
        let body = normalize(&format!("{} {}", j.title, j.jd));
        let mut bonus = 0i16;
        if !s.learning.frozen {
            for (tag, &delta) in &s.learning.delta {
                if related(tag, &body) {
                    bonus += delta as i16;
                    applied.push(format!("{tag} {delta:+}"))
                } else if let Some(w) = ["项目契合度", "应届机会", "固定底薪", "工作地点"]
                    .iter()
                    .position(|k| *k == tag)
                {
                    // Multiple explicit feedback signals about a condition increase its weight.
                    let inc = delta
                        .unsigned_abs()
                        .min(5 - (s.learning.base[0] - weights[0]))
                        .min(weights[0])
                        .min(100u8.saturating_sub(weights[w + 1]));
                    if inc > 0 {
                        weights[0] -= inc;
                        weights[w + 1] += inc;
                        applied.push(format!("{tag} +{inc}，方向 -{inc}"))
                    }
                }
            }
        }
        let mut shift = 0;
        let mut rating = None;
        let prefs = s
            .learning
            .votes
            .iter()
            .rev()
            .filter(|v| v.active && v.kind == "偏好");
        if let Some(v) = prefs.clone().find(|v| v.job == j.id).or_else(|| {
            prefs.into_iter().find(|v| {
                !s.learning.frozen
                    && v.learn
                    && ((v.scope == "公司" && normalize(&v.company) == normalize(&j.company))
                        || (v.scope == "同类" && v.reasons.iter().any(|r| related(r, &body))))
            })
        }) {
            let direct = v.job == j.id;
            shift = (i16::from(v.stars) - 3) * 2;
            rating = Some(format!(
                "{}评价排序 {shift:+}",
                if direct { "本岗" } else { &v.scope }
            ));
        }
        inputs.push(ScoreInput {
            points,
            weights,
            bonus,
            shift,
        });
        pending.push((
            j.id.clone(),
            Row {
                quality,
                lane,
                segment: segment(j),
                bucket: bucket.into(),
                why: why.into(),
                low: 0.,
                high: 100.,
                base: 0.,
                weights,
                details,
                priority: 0.,
                seen: *s.learning.seen.get(&j.id).unwrap_or(&0),
                points,
                applied,
            },
            bonus,
            rating,
        ));
    }
    // The worker never gets the job IDs, notes, risk decisions or owner text.
    let mut rows = BTreeMap::new();
    match scores(s.learning.base, inputs) {
        Ok(scored) => {
            for ((id, mut row, bonus, rating), score) in pending.into_iter().zip(scored) {
                row.base = score.base;
                row.low = score.low;
                row.high = score.high;
                row.priority = score.priority;
                if score.limited != bonus {
                    row.applied
                        .push(format!("多项合并后净排序调整 {:+}", score.limited));
                }
                row.applied.extend(rating);
                rows.insert(id, row);
            }
            (rows, None)
        }
        Err(error) => {
            // Keep a row for every detail view. Never promote a job or rotate on failure.
            for (id, mut row, _, _) in pending {
                if row.bucket == "open" {
                    row.bucket = "watch".into();
                }
                row.why = format!("{} · {error}", row.why);
                row.applied.clear();
                rows.insert(id, row);
            }
            (rows, Some(error))
        }
    }
}
fn mix(s: &Workspace, rows: &BTreeMap<String, Row>, original: bool) -> Vec<String> {
    let mut pool = s
        .jobs
        .iter()
        .filter(|j| rows[&j.id].bucket == "open")
        .collect::<Vec<_>>();
    pool.sort_by(|a, b| {
        let cmp = |r: &Row| if original { r.base } else { r.priority };
        let x = &rows[&a.id];
        let y = &rows[&b.id];
        x.seen
            .cmp(&y.seen)
            .then_with(|| cmp(y).total_cmp(&cmp(x)))
            .then_with(|| b.added.cmp(&a.added))
    });
    let mut companies = BTreeSet::new();
    let mut chosen = vec![];
    let mut titles = BTreeSet::new();
    let mut segments = BTreeSet::new();
    let prior_companies: BTreeSet<_> = s
        .jobs
        .iter()
        .filter(|j| rows[&j.id].seen > 0)
        .map(|j| normalize(&j.company))
        .collect();
    let prior_segments: BTreeSet<_> = rows
        .values()
        .filter(|r| r.seen > 0)
        .map(|r| &r.segment)
        .collect();
    let slots = [
        "熟悉", "相邻", "探索", "熟悉", "相邻", "探索", "熟悉", "相邻", "探索", "熟悉",
    ];
    let mut reserved = Vec::new();
    for lane in slots {
        let pick = pool
            .iter()
            .enumerate()
            .filter(|(_, j)| rows[&j.id].lane == lane)
            .min_by_key(|(_, j)| {
                (
                    companies.contains(&normalize(&j.company)),
                    lane == "探索" && prior_companies.contains(&normalize(&j.company)),
                    lane == "探索" && prior_segments.contains(&rows[&j.id].segment),
                    segments.contains(&rows[&j.id].segment),
                    rows[&j.id].seen,
                    titles.contains(&normalize(&j.title)),
                )
            });
        if let Some((idx, _)) = pick {
            let j = pool.remove(idx);
            companies.insert(normalize(&j.company));
            titles.insert(normalize(&j.title));
            segments.insert(rows[&j.id].segment.clone());
            reserved.push(Some(j.id.clone()));
        } else {
            reserved.push(None)
        }
    }
    for slot in reserved {
        if let Some(id) = slot {
            chosen.push(id)
        } else if !pool.is_empty() {
            let idx = pool
                .iter()
                .position(|j| !companies.contains(&normalize(&j.company)))
                .unwrap_or(0);
            let j = pool.remove(idx);
            companies.insert(normalize(&j.company));
            chosen.push(j.id.clone());
        }
    }
    chosen
}
pub fn rotate(s: &mut Workspace) {
    if let Err(error) = rotate_view(s, false, &BTreeSet::new()) {
        s.event("", "跳过岗位轮换", &error, "");
    }
}
pub(crate) fn rotate_view(s: &mut Workspace, original: bool, exited: &BTreeSet<String>) -> Res<()> {
    let (rows, error) = evaluate_with_exits(s, exited);
    if let Some(error) = error {
        return Err(error);
    }
    let list = mix(s, &rows, original);
    let novel = |ids: &[String]| {
        ids.iter()
            .filter_map(|id| {
                let row = &rows[id];
                (row.lane == "探索" && row.segment != "领域待核").then_some(&row.segment)
            })
            .collect::<BTreeSet<_>>()
            .len()
    };
    if !original && !s.learning.frozen && novel(&list) < novel(&mix(s, &rows, true)) {
        s.learning.miss = s.learning.miss.saturating_add(1);
        if s.learning.miss >= 2 {
            s.learning.frozen = true;
            s.learning.history.insert(0,json!({"rule":1,"at":now(),"before":s.learning.delta,"after":{},"context":"探索领域减少，自动冻结","jobs":list,"votes":[]}));
            s.event("", "暂停学习", "新方向展示持续减少，已恢复原始权重", "");
        }
    } else if !original {
        s.learning.miss = 0;
    }
    if !list.is_empty() {
        s.learning.tick += 1;
    }
    for k in list {
        s.learning.seen.insert(k, s.learning.tick);
    }
    Ok(())
}
pub fn overview(s: &Workspace) -> Value {
    overview_with_exits(s, Some(&BTreeSet::new()))
}

pub(crate) fn overview_with_exits(s: &Workspace, exited: Option<&BTreeSet<String>>) -> Value {
    let (mut rows, mut error) = evaluate_with_exits(s, exited.unwrap_or(&BTreeSet::new()));
    // A damaged optional index must not prevent access to the user's files.
    // Keep the rows visible but do not rank anything until exits can be read.
    if exited.is_none() {
        let reason = "无法核对退出或冷却记录，暂不参与库内排序";
        error = Some(reason.to_owned());
        for row in rows.values_mut().filter(|r| r.bucket == "open") {
            row.bucket = "watch".into();
            row.why = reason.to_owned();
        }
    }
    let mut view = json!({"mix":mix(s,&rows,false),"original":mix(s,&rows,true),"rows":rows,"causes":CAUSES.map(|v|v.0)});
    if let Some(error) = error {
        view["error"] = json!(error);
    }
    view
}
/// For an authorised non-exploration read. Never send user notes, job ids,
/// company names, work history or individual star ratings to a model.
pub fn feedback_summary(s: &Workspace) -> Value {
    let active = |kind: &str| {
        s.learning
            .votes
            .iter()
            .filter(|v| v.active && v.kind == kind)
            .count()
    };
    let mut factors = BTreeMap::new();
    if !s.learning.frozen {
        for (tag, _) in CAUSES {
            if let Some(value) = s.learning.delta.get(tag) {
                factors.insert(tag, *value);
            }
        }
    }
    json!({"rule":1,"ratings":active("偏好"),"corrections":active("纠错"),"risk_flags":active("风险"),
           "frozen":s.learning.frozen,"factors":factors,"scope":"仅为本地展示偏好，不得缩减检索、修改资格或用于投递授权。"})
}
pub fn handle(s: &mut Workspace, v: &Value) -> Res<Value> {
    let prior = s.learning.delta.clone();
    let mut target = String::new();
    let op = get(v, "op")?;
    let context = match op {
        "learn_rotate" => {
            rotate_view(s, v["original"] == true, &BTreeSet::new())?;
            return Ok(json!({}));
        }
        "learn_config" => {
            let base: [u8; 6] = load(v, "base")?;
            if base.iter().map(|x| *x as u16).sum::<u16>() != 100 {
                return Err("请将六项权重之和调整为 100".into());
            }
            s.learning.frozen = load(v, "frozen")?;
            let before = s.learning.base;
            s.learning.base = base;
            format!(
                "手动基准 {before:?} → {base:?}，{}",
                if s.learning.frozen {
                    "冻结"
                } else {
                    "有限自主学习"
                }
            )
        }
        "learn_rate" => {
            let j = s.job(get(v, "id")?)?;
            if v["version"].as_u64() != Some(j.version) {
                return Err("岗位已更新，请刷新后评价".into());
            }
            let kind = get(v, "kind")?;
            let scope = get(v, "scope")?;
            let stars: u8 = load(v, "stars")?;
            let note = get(v, "note")?.trim();
            text_check(note, 650)?;
            let mut reasons: Vec<String> = load(v, "reasons")?;
            reasons.sort();
            reasons.dedup();
            if !matches!(kind, "偏好" | "纠错" | "风险")
                || !matches!(scope, "本岗" | "同类" | "公司")
                || !(1..=5).contains(&stars)
                || reasons.iter().any(|r| !CAUSES.iter().any(|(t, _)| t == r))
            {
                return Err("请核对评价、星级和影响范围".into());
            }
            if kind != "偏好" && (note.is_empty() || scope != "本岗") {
                return Err("请写明问题，纠错和举报只针对本岗".into());
            }
            if scope == "同类"
                && !reasons
                    .iter()
                    .any(|r| CAUSES[..8].iter().any(|(t, _)| t == r))
            {
                return Err("请至少选择一项具体工作内容".into());
            }
            target = j.id.clone();
            let vote = Vote {
                id: uid(),
                job: j.id.clone(),
                at: now(),
                company: j.company.clone(),
                round: s
                    .queue
                    .rounds
                    .iter()
                    .find(|r| {
                        r.tasks
                            .iter()
                            .any(|t| t.pages.iter().any(|p| p.jobs.contains(&j.id)))
                    })
                    .map(|r| r.id.clone())
                    .unwrap_or_else(|| j.batch_run.clone()),
                stars,
                kind: kind.into(),
                scope: scope.into(),
                note: note.into(),
                reasons,
                learn: !s.learning.frozen,
                active: true,
            };
            if let Some(prev) = s
                .learning
                .votes
                .iter_mut()
                .find(|e| e.active && e.job == target && e.kind == kind)
            {
                prev.active = false;
                if kind == "风险" {
                    let key = prev.id.clone();
                    crate::risk::unflag(s, &key);
                }
            }
            if kind == "风险" {
                crate::risk::flag(s, &target, &vote.id, &vote.note)?;
            }
            let msg = if kind == "偏好" {
                format!(
                    "{} {kind} · {stars} 星 · {scope} · {}",
                    vote.company,
                    vote.reasons.join("、")
                )
            } else {
                format!("{} · {kind} · 待本人复核", vote.company)
            };
            s.learning.votes.push(vote);
            msg
        }
        "learn_undo" => {
            let id = get(v, "id")?;
            let vote = s
                .learning
                .votes
                .iter_mut()
                .find(|e| e.active && e.id == id)
                .ok_or("评价已撤销")?;
            vote.active = false;
            target = vote.job.clone();
            let msg = format!("撤销 {}的{}反馈", vote.company, vote.kind);
            if vote.kind == "风险" {
                crate::risk::unflag(s, id);
            }
            msg
        }
        _ => return Err("不支持的学习操作".into()),
    };
    s.learning.delta = replay(&s.learning.votes);
    if prior != s.learning.delta || op == "learn_config" {
        let changed: BTreeSet<_> = prior
            .keys()
            .chain(s.learning.delta.keys())
            .filter(|k| prior.get(*k) != s.learning.delta.get(*k))
            .collect();
        let global = op == "learn_config"
            || changed
                .iter()
                .any(|tag| CAUSES[8..].iter().any(|(k, _)| *k == tag.as_str()));
        let affected: Vec<_> = s
            .jobs
            .iter()
            .filter(|j| {
                if global {
                    return true;
                }
                let body = normalize(&format!("{} {}", j.title, j.jd));
                changed.iter().any(|tag| related(tag, &body))
            })
            .map(|j| &j.id)
            .collect();
        let votes: Vec<_> = s
            .learning
            .votes
            .iter()
            .filter(|v| {
                v.active
                    && v.learn
                    && v.kind == "偏好"
                    && v.reasons
                        .iter()
                        .any(|r| prior.contains_key(r) || s.learning.delta.contains_key(r))
            })
            .map(|v| &v.id)
            .collect();
        s.learning.history.insert(
            0,
            json!({"rule":1,"at":now(),"before":prior,"after":s.learning.delta,"context":context,"jobs":affected,"votes":votes}),
        );
    }
    s.event(&target, "岗位反馈", &context, "");
    Ok(json!({}))
}
#[cfg(test)]
#[path = "learning_tests.rs"]
mod tests;
