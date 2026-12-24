use crate::modules::jobs::eligibility;
use chrono::Local;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use uuid::Uuid;
pub type Res<T> = Result<T, String>;

pub fn uid() -> String {
    Uuid::new_v4().to_string()
}
pub fn now() -> String {
    Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
}
pub fn hash(data: &[u8]) -> String {
    let digest = Sha256::digest(data);
    let mut s = String::with_capacity(64);
    use std::fmt::Write;
    for b in digest {
        write!(&mut s, "{b:02x}").unwrap();
    }
    s
}
pub fn get<'a>(v: &'a Value, k: &str) -> Res<&'a str> {
    v.get(k)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("缺少字段 {k}"))
}
pub fn load<T: serde::de::DeserializeOwned>(v: &Value, k: &str) -> Res<T> {
    serde_json::from_value(v[k].clone()).map_err(|_| format!("{k} 数据不完整"))
}
pub fn text_check(s: &str, limit: usize) -> Res<()> {
    if s.chars().count() > limit || s.contains('\0') {
        return Err(format!("文本超出允许范围（最多 {limit} 字）"));
    }
    Ok(())
}
pub fn normalize(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .filter(|c| !c.is_whitespace() && !"-—·（）()【】/".contains(*c))
        .collect()
}
pub fn has(s: &str, patterns: &[&str]) -> bool {
    patterns.iter().any(|x| s.contains(x))
}

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq, Eq)]
#[serde(default)]
pub struct Rules {
    pub cities: String,
    pub directions: String,
    pub floor: u32,
    pub note: String,
    pub blocked: String,
    pub overseas: bool,
    pub year: u32,
    pub college: String,
    pub major: String,
    pub no_code: bool,
    pub no_experience: bool,
    pub english_support: bool,
}
impl Default for Rules {
    fn default() -> Self {
        Self {
            cities: String::new(),
            directions: String::new(),
            floor: 0,
            note: String::new(),
            blocked: "保险公司;人寿保险;财产保险;保险集团;保险经纪;保险代理;人保寿险".into(),
            overseas: true,
            year: 2026,
            college: String::new(),
            major: String::new(),
            no_code: true,
            no_experience: true,
            english_support: true,
        }
    }
}

#[derive(Clone, Serialize, Deserialize, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Screen {
    pub level: String,
    pub hard: Vec<String>,
    pub watch: Vec<String>,
    pub fit: Vec<String>,
}
fn compact(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .to_lowercase()
}

#[test]
fn structured_experience_outside_jd() {
    let mut job = Job {
        title: "产品推广".into(),
        jd: "本科以上，需有营销能力".into(),
        ..Default::default()
    };
    for text in [
        "腾讯招聘社招官网；经验要求（官网 RequireWorkYearsName）：三年以上工作经验；更新时间待核",
        "官网经验要求：两年以上大型电商平台级或行业活动相关经验",
        "官网工作年限：5年以上工作经验",
    ] {
        job.notes = text.into();
        job.refresh(&Rules::default());
        assert_eq!(job.check.level, "exclude", "{text}");
    }
    for text in [
        "面经提到三年工作经验",
        "官网经验要求：三年以上经验优先",
        "官网经验要求：三年以上工作经验或接受应届",
        "官网经验要求：工作年限不限",
    ] {
        job.notes = text.into();
        job.refresh(&Rules::default());
        assert!(job.check.hard.is_empty(), "{text}");
    }
}
#[test]
fn broad_engineering_eligibility_stays_visible() {
    let rules = Rules::default();
    let mixed =
        "专业：自动化、机电一体化、电子信息、计算机、机器人工程、测控技术等理工科相关专业。";
    let a = screen("机器人交付", mixed, &rules);
    assert!(a.hard.is_empty(), "{:?}", a.hard);
    assert!(a.watch.iter().any(|x| x.contains("理工科")));
    let listing=screen("智元机器人 交互机器人交付工程师（上海）","本科及以上在读或应届，2026/2027届优先。专业列自动化、机电一体化、电子信息、计算机、机器人工程、测控等理工科相关专业。要求计算机网络和基础电路知识，Ubuntu 操作及智能硬件实践优先。负责交互机器人现场部署、语音及多模态验证、问题记录、用户培训，需要国内短期出差。实习另限在读，本页标正式。",&Rules{major:"环境工程".into(),..Default::default()});
    assert!(listing.hard.is_empty(), "{:?}", listing);
    for s in [
        "仅限计算机相关专业",
        "计算机专业或软件工程专业",
        "必须是计算机相关专业，其他理工科专业不接受",
    ] {
        assert!(!screen("交付", s, &rules).hard.is_empty(), "{s}")
    }
    assert!(
        !screen("交付", &format!("{mixed}必须熟练掌握 Python"), &rules)
            .hard
            .is_empty()
    );
}
pub fn screen(name: &str, jd: &str, r: &Rules) -> Screen {
    eligibility::screen(name, jd, r)
}
#[derive(Clone, Serialize, Deserialize, Default, Debug)]
#[serde(default)]
pub struct Job {
    pub id: String,
    pub company: String,
    pub title: String,
    pub city: String,
    pub direction: String,
    pub source: String,
    pub progress_url: String,
    pub channel: String,
    pub recipient: String,
    pub subject: String,
    pub body: String,
    pub salary: u32,
    pub pay: String,
    pub jd: String,
    pub notes: String,
    pub batch: String,
    pub deadline: String,
    pub doc: String,
    pub source_ok: bool,
    pub qualification_ok: bool,
    pub archived: bool,
    pub stage: String,
    pub confirmed: String,
    pub sent_doc: String,
    pub sent_packet: String,
    pub added: String,
    pub edited: String,
    pub origin: String,
    pub check: Screen,
    pub approval: String,
    pub approved_at: String,
    pub pending: String,
    pub pending_doc: String,
    pub version: u64,
    pub source_kind: String,
    pub feed_stamp: String,
    pub date_only: bool,
    pub filed_at: String,
    pub source_date: String,
    pub batch_run: String,
    pub follow_up: String,
}
#[derive(Clone, Serialize, Deserialize, Default, Debug)]
#[serde(default)]
pub struct Document {
    pub id: String,
    pub name: String,
    pub digest: String,
    pub kind: String,
    pub size: u64,
    pub added: String,
    pub label: String,
    pub parent: String,
    pub job_id: String,
    pub text: String,
}
#[derive(Clone, Serialize, Deserialize, Default, Debug)]
#[serde(default)]
pub struct Entry {
    pub id: String,
    pub job: String,
    pub at: String,
    pub via: String,
    pub title: String,
    pub body: String,
    pub kind: String,
    pub key: String,
    pub read: bool,
    pub due: String,
    pub done: bool,
}
#[derive(Clone, Serialize, Deserialize, Default, Debug)]
#[serde(default)]
pub struct Event {
    pub at: String,
    pub what: String,
    pub job: String,
    pub detail: String,
    pub hash: String,
}
#[derive(Clone, Serialize, Deserialize, Default, Debug)]
#[serde(default)]
pub struct Provider {
    pub id: String,
    pub web_search: bool,
    pub kind: String,
    pub name: String,
    pub base: String,
    pub model: String,
    pub last: String,
    pub status: String,
}
#[cfg(test)]
#[test]
fn pre_profiles_workspace_reads_new_fields_with_safe_defaults() {
    let old: Workspace=serde_json::from_value(serde_json::json!({
        "version":1,"provider":{"kind":"compatible","model":"local","base":"http://localhost:8080/v1"}
    })).unwrap();
    let state = serde_json::to_value(old).unwrap();
    assert_eq!(state["profiles"], serde_json::json!([]));
    assert_eq!(state["provider"]["web_search"], false);
    assert_eq!(state["provider"]["model"], "local");
    let builtin = serde_json::to_value(Workspace::default()).unwrap();
    assert_eq!(builtin["provider"]["id"], "codex");
    assert_eq!(builtin["provider"]["web_search"], true);
}
#[derive(Clone, Serialize, Deserialize, Default, Debug)]
#[serde(default)]
pub struct Feed {
    pub id: String,
    pub name: String,
    pub url: String,
    pub success: String,
    pub last: String,
    pub state: String,
    pub active: bool,
}
#[derive(Clone, Serialize, Deserialize, Default, Debug)]
#[serde(default)]
pub struct Run {
    pub id: String,
    pub at: String,
    pub local: u32,
    pub read: u32,
    pub new: u32,
    pub rejected: u32,
    pub drafts: u32,
    pub ready: u32,
    pub duplicate: u32,
    pub errors: Vec<String>,
    pub text: String,
}
#[derive(Clone, Serialize, Deserialize, Default, Debug)]
#[serde(default)]
pub struct Owner {
    pub header: String,
    pub education: String,
    pub skills: String,
    pub projects: String,
    pub activity: String,
    pub motivation: String,
    pub facts: String,
}
#[derive(Clone, Serialize, Deserialize, Default, Debug)]
#[serde(default)]
pub struct CandidateDraft {
    pub id: String,
    pub job: String,
    pub at: String,
    pub source: String,
    pub basis: String,
    pub job_version: Option<u64>,
    pub original: String,
    pub proposed: String,
    pub comment: String,
    pub resolved: bool,
}
#[derive(Clone, Serialize, Deserialize, Default, Debug)]
#[serde(default)]
pub struct Packet {
    pub id: String,
    pub company: String,
    pub title: String,
    pub doc: String,
    pub hash: String,
    pub when: String,
    pub channel: String,
    pub target: String,
    pub subject: String,
    pub body: String,
    pub jd: String,
    pub city: String,
    pub job: String,
}
#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct Workspace {
    pub queue: crate::queue::Queue,
    pub risk: crate::risk::RiskState,
    pub learning: crate::learning::Learning,
    pub lab: crate::lab::Lab,
    pub version: u32,
    pub revision: u64,
    pub mode: String,
    pub rules: Rules,
    pub rule_history: Vec<(String, Rules)>,
    pub owner: Owner,
    pub jobs: Vec<Job>,
    pub files: Vec<Document>,
    pub messages: Vec<Entry>,
    pub audit: Vec<Event>,
    pub runs: Vec<Run>,
    pub seen_leads: Vec<String>,
    pub managed: Managed,
    pub provider: Provider,
    pub profiles: Vec<Provider>,
    #[serde(default)]
    pub search_profile: String,
    pub feeds: Vec<Feed>,
    pub mailbox: String,
    pub mail_ok: String,
    pub mail_status: String,
    pub proposals: Vec<CandidateDraft>,
    pub research: Vec<crate::research::Evidence>,
    pub packets: Vec<Packet>,
    pub imported: String,
}
impl Default for Workspace {
    fn default() -> Self {
        Self {
            queue: Default::default(),
            risk: Default::default(),
            learning: Default::default(),
            lab: Default::default(),
            version: 1,
            revision: 0,
            mode: "review".into(),
            rules: Rules::default(),
            rule_history: vec![],
            owner: Owner::default(),
            jobs: vec![],
            files: vec![],
            messages: vec![],
            audit: vec![],
            runs: vec![],
            seen_leads: vec![],
            managed: Managed::default(),
            provider: Provider {
                id: "codex".into(),
                web_search: true,
                kind: "codex".into(),
                name: "Codex".into(),
                ..Default::default()
            },
            profiles: vec![],
            search_profile: String::new(),
            feeds: vec![],
            mailbox: String::new(),
            mail_ok: String::new(),
            mail_status: String::new(),
            proposals: vec![],
            research: vec![],
            packets: vec![],
            imported: String::new(),
        }
    }
}
impl Job {
    pub fn requirements(&self) -> String {
        // Only designated portal fields contribute to the qualification check.
        let mut out = self.jd.clone();
        for part in self.notes.split(['；', ';', '。', '\n']) {
            let text = compact(part);
            if (text.contains("requireworkyearsname")
                || text.starts_with("官网经验要求")
                || text.starts_with("官网工作年限")
                || text.starts_with("官网经验门槛"))
                && !has(
                    &text,
                    &[
                        "据说",
                        "可能",
                        "尚未",
                        "未核",
                        "存疑",
                        "不确定",
                        "听说",
                        "待核",
                        "?",
                        "？",
                        "或者",
                        "可放宽",
                        "接受应届",
                        "含应届",
                        "优先",
                        "不要求",
                        "不限",
                        "无需",
                        "不详",
                        "不明",
                        "未披露",
                        "应届生亦可",
                    ],
                )
            {
                out.push('。');
                out.push_str(part);
            }
        }
        out
    }
    pub fn refresh(&mut self, r: &Rules) {
        let mut s = eligibility::evaluate(self, r).to_screen();
        if self.salary == 0 {
            s.watch.push("固定底薪未公开".into())
        } else if self.salary < r.floor {
            s.watch.push("固定底薪低于偏好".into())
        } else {
            s.fit.push("固定底薪达到偏好".into())
        }
        if !self.city.trim().is_empty()
            && r.cities
                .split(['、', ',', '，', ';', '；', ' '])
                .any(|c| c.len() > 2 && self.city.contains(c))
        {
            s.fit.push("优先城市".into())
        }
        if !self.source_ok {
            s.watch.push("尚未核实最新来源和在招状态".into())
        }
        if !self.confirmed.is_empty() {
            s.level = "submitted".into()
        } else if self.pending.is_empty() && !self.deadline.is_empty() && self.deadline < now() {
            s.level = "expired".into()
        } else if !self.pending.is_empty() {
            s.level = "pending".into()
        } else if s.level != "exclude" && !self.doc.is_empty() {
            s.level = "review".into()
        }
        self.check = s;
    }
    pub fn duplicate(&self, other: &Self) -> bool {
        if crate::catalog::evidence::distinct_notice_rows(self, other) {
            return false;
        }
        if self.source != other.source || self.source.is_empty() {
            let year = |v: &str| {
                v.as_bytes()
                    .windows(4)
                    .find(|w| w.starts_with(b"20") && w.iter().all(u8::is_ascii_digit))
                    .map(|w| w.to_vec())
            };
            if let (Some(a), Some(b)) = (year(&self.batch), year(&other.batch)) {
                if a != b {
                    return false;
                }
            }
            let code = |link: &str| -> Option<(String, String)> {
                let u = url::Url::parse(link).ok()?;
                let host = u.host_str()?.to_owned();
                let id = u
                    .query_pairs()
                    .find(|(k, _)| {
                        matches!(
                            k.to_ascii_lowercase().as_str(),
                            "jobid" | "postid" | "jobadid"
                        )
                    })
                    .map(|(_, v)| v.into_owned())
                    .or_else(|| {
                        u.path_segments()?
                            .collect::<Vec<_>>()
                            .windows(2)
                            .find(|p| {
                                matches!(
                                    p[0],
                                    "jobs" | "job" | "position" | "postings" | "jobdetail"
                                )
                            })
                            .map(|p| p[1].to_owned())
                    })?;
                if !id.chars().any(|c| c.is_ascii_digit()) {
                    return None;
                }
                Some((host, id))
            };
            if let (Some((h, a)), Some((k, b))) = (code(&self.source), code(&other.source)) {
                if h == k && a != b {
                    return false;
                }
            }
        }
        let same_company = normalize(&self.company) == normalize(&other.company);
        let same = same_company && normalize(&self.title) == normalize(&other.title);
        let specific = |link: &str| {
            has(
                &link.to_lowercase(),
                &[
                    "/job/",
                    "/jobs/",
                    "/position/",
                    "jobid=",
                    "postid=",
                    "jobdetails.html?id=",
                    "/jobdetail/",
                    "/postings/",
                ],
            )
        };
        if !self.source.is_empty()
            && self.source == other.source
            && specific(&self.source)
            && (!self.pending.is_empty()
                || !self.confirmed.is_empty()
                || (!self.source_kind.is_empty() && same_company && self.source_kind == "企业岗位"))
        {
            return true;
        }
        let key = |j: &Self| normalize(&j.city);
        same && (key(self) == key(other)
            || key(self).is_empty()
            || key(other).is_empty()
            || (!self.source.is_empty() && self.source == other.source))
            && (self.batch == other.batch
                || self.batch.is_empty()
                || other.batch.is_empty()
                || (!self.source.is_empty() && self.source == other.source))
    }
    pub fn unapprove(&mut self) {
        self.approval.clear();
        self.approved_at.clear();
        self.version += 1;
        self.edited = now()
    }
}
#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct Managed {
    pub companies: String,
    pub minimum: u32,
    pub days: u32,
    pub limit: u32,
}
impl Default for Managed {
    fn default() -> Self {
        Self {
            companies: String::new(),
            minimum: 5000,
            days: 3,
            limit: 3,
        }
    }
}
#[derive(Clone, Serialize, Debug)]
pub struct Projection {
    pub route: String,
    pub reasons: Vec<String>,
}

#[cfg(test)]
mod screening_boundaries {
    use super::*;

    #[test]
    fn no_disclosure_never_becomes_a_programming_requirement() {
        let r = Rules::default();
        for jd in [
            "未列明编程语言要求。",
            "未写明必须掌握 Python",
            "未提及编程要求",
            "官网未明确是否需要独立编程",
            "编程语言要求未披露",
            "编程要求：未说明",
        ] {
            let result = screen("产品运营", jd, &r);
            assert!(result.hard.is_empty(), "{jd} {:?}", result.hard);
            assert!(result.watch.iter().any(|m| m.contains("编程")), "{jd}");
        }
        for jd in [
            "必须掌握 Python",
            "未提及编程要求，但必须掌握 Python",
            "未列明薪资但要求熟练掌握 Java",
            "未提及编程语言要求但必须能独立编写代码",
            "须掌握编程语言，具体语种未披露",
        ] {
            let result = screen("产品运营", jd, &r);
            assert!(result.hard.iter().any(|m| m.contains("编程")), "{jd}");
        }
    }

    #[test]
    fn graduate_window_is_an_alternative_not_a_waiver_for_experience() {
        let now = chrono::Datelike::year(&Local::now()) as u32;
        let next = now + 1;
        for jd in [
            format!("面向 {next} 届或毕业一年以内，全日制本科及以上，工作经验不限。"),
            format!("面向 {next} 届毕业生或毕业后 1 年内的往届生"),
        ] {
            for year in [now, now - 1] {
                let result = screen(
                    "业务运营",
                    &jd,
                    &Rules {
                        year,
                        ..Rules::default()
                    },
                );
                assert!(result.hard.is_empty(), "{jd} {:?}", result.hard);
                assert!(result.watch.iter().any(|w| w.contains("毕业时间")), "{jd}");
            }
            let old = screen(
                "业务运营",
                &jd,
                &Rules {
                    year: now - 2,
                    ..Rules::default()
                },
            );
            assert!(old.hard.iter().any(|m| m.contains("毕业届别")), "{jd}");
        }
        let r = Rules {
            year: now,
            ..Rules::default()
        };
        for suffix in [
            "届",
            "届毕业生",
            "届，毕业一年以内",
            "届或工作经验一年以内",
            "届且毕业一年以内",
        ] {
            let jd = format!("面向 {next} {suffix}");
            assert_eq!(screen("业务运营", &jd, &r).level, "exclude", "{jd}");
        }
        assert_eq!(
            screen("业务运营", &format!("仅限 {next} 届"), &r).level,
            "exclude"
        );
        assert_eq!(
            screen("业务运营", &format!("{next} 届"), &r).level,
            "exclude"
        );
        let strict = screen(
            "业务运营",
            &format!("面向 {next} 届或毕业一年以内，要求三年工作经验"),
            &r,
        );
        assert!(strict.hard.iter().any(|m| m.contains("工作或实习")));
    }

    #[test]
    fn projects_can_substitute_for_internships_when_explicit() {
        let r = Rules::default();
        for jd in ["有产品相关实习或项目经验", "有产品相关实习经历或项目经验"]
        {
            let result = screen("产品运营", jd, &r);
            assert!(result.hard.is_empty(), "{jd}");
            assert!(result.watch.iter().any(|m| m.contains("项目")), "{jd}");
        }
        for jd in [
            "必须有产品相关实习经历",
            "有产品相关实习经历和项目经验",
            "至少有两年产品工作经验，另有实习或项目经验",
        ] {
            assert_eq!(screen("产品运营", jd, &r).level, "exclude", "{jd}");
        }
    }

    #[test]
    fn requirements_on_separate_lines_are_independent() {
        let r = Rules::default();
        for jd in [
            "专业不限\n必须掌握 Python",
            "有销售经验优先\r\n要求熟练掌握 Python",
        ] {
            let result = screen("产品运营", jd, &r);
            assert!(result.hard.iter().any(|m| m.contains("编程")), "{jd}");
        }
        let soft = screen("产品运营", "专业不限\n会 Python 优先", &r);
        assert!(soft.hard.is_empty());
        assert!(soft.watch.iter().any(|m| m.contains("编程为加分项")));
        assert!(screen("产品运营", "专业不限\n无需编程", &r).hard.is_empty());
    }

    #[test]
    fn dates_do_not_count_as_graduation_cohorts() {
        let r = Rules::default();
        for jd in [
            "2026年发布，面向2027届毕业生",
            "2026年发布面向2027届毕业生",
            "报名截止 2026-12-30\n仅限 2027 届",
        ] {
            let result = screen("产品运营", jd, &r);
            assert!(result.hard.iter().any(|m| m == "毕业届别不符"), "{jd}");
        }
    }

    #[test]
    fn eligible_ranges_lists_and_preferences_stay_open() {
        let r = Rules::default();
        for jd in [
            "面向 2025 年至 2027 届毕业生",
            "面向 2026、2027 届",
            "仅限 2025、2026 或 2027 届",
            "面向 2026/2027 届",
            "只招 2027 届、2026 届",
            "只招 2027 届，2026 届亦可",
            "面向应届毕业生，2027 届优先",
            "2026 年发布，2027 届优先",
        ] {
            assert!(screen("产品运营", jd, &r).hard.is_empty(), "{jd}");
        }
    }
}
