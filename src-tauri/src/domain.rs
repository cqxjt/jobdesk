use chrono::Local;
use regex::Regex;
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

#[derive(Clone, Serialize, Deserialize, Default, Debug)]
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
fn conditions(s: &str) -> Vec<&str> {
    s.split(['，', ',', '。', ';', '；', '！', '\n', '|', '：'])
        .filter(|c| !c.is_empty())
        .collect()
}

// Apply "not specified" only to the adjacent skill. Missing pay, for example,
// must not weaken a separate requirement to write code.
fn undisclosed_code(clause: &str, skill: regex::Match<'_>) -> bool {
    static BEFORE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    static AFTER: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    let before = BEFORE.get_or_init(|| {
        Regex::new(r"(?:未|没有)(?:列明|写明|说明|明确|披露|标明|列出|提及|提到|注明|标注|公开)(?:是否|有无|有|任何|要求|必须|需|要|会|能|应|能够|熟练|掌握|使用|具备|独立|至少|一门|一种|相关|具体|硬性)*$").unwrap()
    });
    let after = AFTER.get_or_init(|| {
        Regex::new(r"^(?:语言|能力|技能|水平|经验|基础|相关|硬性|要求|门槛|条件)*(?:未|没有)(?:列明|写明|说明|明确|披露|标明|列出|提及|提到|注明|标注|公开)").unwrap()
    });
    before.is_match(&clause[..skill.start()]) || after.is_match(&clause[skill.end()..])
}

// A year alone cannot establish the exact number of months since graduation.
// Keep applicants in the possible window for review, only for an explicit OR.
fn graduate_alternative(clause: &str) -> Option<u32> {
    static ALTERNATIVE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    let window = ALTERNATIVE.get_or_init(|| {
        Regex::new(r"20[0-9]{2}年?届(?:应届)?(?:毕业生|学生|生)?(?:或者?|/|／)毕业(?:后)?([一二两三123])年以?内").unwrap()
    });
    window.captures(clause).map(|m| match &m[1] {
        "一" | "1" => 1,
        "二" | "两" | "2" => 2,
        _ => 3,
    })
}

fn internship_or_project() -> &'static Regex {
    static PROJECT: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    PROJECT.get_or_init(|| {
        Regex::new(
            r"实习(?:经历|经验)?(?:或者?|/|／)(?:相关|实际|产品|个人|校园)?项目(?:经历|经验)",
        )
        .unwrap()
    })
}

fn regex_set() -> &'static Vec<Regex> {
    static RX: std::sync::OnceLock<Vec<Regex>> = std::sync::OnceLock::new();
    RX.get_or_init(||[
 r"熟练(掌握|使用)?|掌握|[必需]须|必须|要求|具备|精通|能够使用|至少一|现场|能用|可独立|编写",
 r"(编程|代码|编写程序|程序设计|编写脚本|golang|python|javascript|typescript|java\b|c\+\+|c语言|sql\b|程序开发|算法开发|软件开发|全栈|写脚本)",
 r"(计算机|软件工程|人工智能|信息安全|网络工程|电子信息|数据科学).{0,16}专业|专业.{0,8}(计算机|软件工程|电子信息)|限计算机|计算机类$|信息技术类?专业",
 r"([1-9][0-9]*|[一二两三四五六七八九十])年(?:(及以上|以上|起).{0,30}|.{0,10})(经验|经历)|经验.{0,5}[1-9一二两三四五六七八九十]年|有.+实习经历",
 r"(硕士|研究生|博士)(及以上|学历|以上|起步|起招|毕业|学位)|^仅限(硕士|博士)|^(硕士|博士)$",
 r"英语.{0,8}(口语流利|流利|无障碍|工作语言|熟练听说)|流利.{0,6}英语|英语六级|cet-?6|英文.{0,8}(无障碍|流利|工作语言)",
 r"(985|211|双一流|重点院校|一本院校|本科第一批院校|一本及以上|世界前[0-9]+)(高校|院校|大学|学校|本科|毕业|要求|及以上|$|或)|限(985|211|双一流)",
 r"20[0-9]{2}(?:(?:年|届)?(?:[、，,/／和及或与]|以及|或者)20[0-9]{2})*年?届",
 r"(仅限|必须|限招|要求).{0,8}(机械|财务|外语|英语|法学|土木工程|会计|电气|化学工程|自动化|车辆工程|临床医学|汉语言|国际贸易|市场营销|新闻).{0,6}专业",
 r"(0[-~至—][1-9]|[1-9]年以内|[一二三两]年以内|不限|无[需须]|不要求|经验不作要求|没有.+要求|应届(生)?(亦可|可投|可报|可申请)|无经验|含应届|接受应届|可无经验)"
 ].iter().map(|s|Regex::new(s).expect("built-in pattern")).collect())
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
    let mut out = Screen::default();
    let n = compact(name);
    // Preserve clause boundaries before removing spaces inside each requirement.
    let s = compact(&jd.replace(['\r', '\n'], "。"))
        .replace("：未", "未")
        .replace(":未", "未");
    let rx = regex_set();
    let mut hard = |x: &str| {
        if !out.hard.iter().any(|v| v == x) {
            out.hard.push(x.to_owned())
        }
    };
    let mut watch = |x: &str| {
        if !out.watch.iter().any(|v| v == x) {
            out.watch.push(x.to_owned())
        }
    };
    if n.contains("保险")
        || r.blocked
            .split([';', '；', ',', '，', '、', '\n'])
            .map(compact)
            .any(|t| !t.is_empty() && n.contains(&t))
    {
        hard("命中排除行业或公司")
    }
    if r.no_code
        && has(
            &n,
            &[
                "研发工程师",
                "开发工程师",
                "算法工程师",
                "程序员",
                "前端开发",
                "后端开发",
                "算法研究",
                "软件开发",
                "全栈工程师",
                "数据开发",
                "软件工程师",
                "嵌入式工程师",
            ],
        )
    {
        hard("岗位本身要求开发能力")
    }
    if has(&n, &["实习生", "在校实习"]) {
        hard("在校实习岗位")
    }
    let allow_exp = has(
        &s,
        &[
            "接受应届",
            "应届可投",
            "应届生可投",
            "应届生亦可",
            "应届生可放宽",
            "应届毕业生可放宽",
            "经验不限",
            "无经验可",
            "含应届",
        ],
    );
    let year = r.year.to_string();
    // Only a graduation list (e.g. 2026、2027届) or range can establish eligibility.
    let listed = rx[7].find_iter(&s).any(|m| m.as_str().contains(&year));
    static YEARS: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    let in_window = YEARS
        .get_or_init(|| Regex::new(r"(20\d\d)(?:年|届)?[-到至—~～–](20\d\d)年?届").unwrap())
        .captures_iter(&s)
        .any(|x| {
            let lo = x[1].parse::<u32>().unwrap_or(3000);
            let hi = x[2].parse::<u32>().unwrap_or(0);
            (lo..=hi).contains(&r.year)
        });
    let school_relaxed = has(&s, &["不限学校", "不限制院校", "不限院校", "不限制学校"]);
    for c in conditions(&s) {
        let prefer = has(
            c,
            &[
                "优先",
                "更佳",
                "加分",
                "为佳",
                "非必须",
                "非必需",
                "不限于",
                "不作硬性",
                "放宽",
            ],
        );
        let negative = has(
            c,
            &[
                "无需",
                "不要求",
                "不需要",
                "非编程",
                "不涉及",
                "没有编程要求",
                "不限",
                "无硬性",
                "不必",
                "免编程",
                "不限制",
            ],
        );
        if !r.overseas
            && !negative
            && !prefer
            && has(
                c,
                &[
                    "长期驻外",
                    "常驻海外",
                    "长期海外派驻",
                    "常驻国外",
                    "常驻非洲",
                    "长期驻非",
                ],
            )
        {
            hard("要求长期驻外")
        }
        if r.no_code && rx[1].is_match(c) && !negative {
            let unknown = c.split(['但', '且']).all(|part| {
                rx[1]
                    .find(part)
                    .is_none_or(|skill| undisclosed_code(part, skill))
            });
            if unknown {
                watch("编程要求未披露，需核实是否要求独立编程")
            } else if prefer {
                watch("编程为加分项，核实是否有现场测试")
            } else if rx[0].is_match(c)
                || has(
                    c,
                    &[
                        "编程语言",
                        "编码能力",
                        "编程能力",
                        "编程基础",
                        "代码能力",
                        "编程经验",
                        "代码开发",
                    ],
                )
            {
                hard("明确要求编程或掌握编程工具")
            } else {
                watch("涉及编程词汇，需核实实际工作内容")
            }
        }
        let uncertain = has(
            c,
            &[
                "未列明",
                "未明确",
                "未写明",
                "未注明",
                "未提及",
                "未披露",
                "网传",
                "据说",
                "听说",
                "疑似",
            ],
        );
        if uncertain && (rx[2].is_match(c) || rx[6].is_match(c)) {
            watch("院校或专业信息待核实");
        }
        if c.contains("专业")
            && has(
                c,
                &[
                    "等理工科",
                    "等理工类",
                    "等工科",
                    "或理工科",
                    "或其他理工",
                    "或其他工科",
                ],
            )
            && !negative
            && !c.contains("环境工程")
        {
            watch("列有多个理工科方向，需确认本专业是否在接收范围")
        }
        if r.no_code && rx[2].is_match(c) && !negative && !uncertain && !c.contains("环境工程")
        {
            if prefer {
                watch("计算机相关专业优先")
            } else if has(
                c,
                &[
                    "等理工科",
                    "等理工类",
                    "等工科",
                    "或理工科",
                    "或其他理工",
                    "或其他工科",
                ],
            ) && !has(c, &["不接受", "不含", "仅限计算机", "只招计算机"])
            {
                watch("列有多个理工科方向，需确认本专业是否在接收范围")
            } else {
                hard("限计算机等相关专业")
            }
        }
        if rx[8].is_match(c)
            && !uncertain
            && !negative
            && !prefer
            && !r.major.is_empty()
            && !c.contains(&r.major)
        {
            hard("限定其他专业")
        }
        if r.no_experience && !prefer {
            let experience = internship_or_project().replace_all(c, "项目经验");
            if experience != c {
                watch("实习或项目经历均可，需核实项目相关性")
            }
            if rx[3].is_match(&experience) && !rx[9].is_match(&experience) && !allow_exp {
                hard("有最低工作或实习经验要求")
            }
        }
        if rx[4].is_match(c) && !prefer && !c.contains("本科") && !negative {
            hard("最低学历高于本科")
        }
        if rx[5].is_match(c) && !prefer && r.english_support && !negative {
            hard("英语硬性门槛不符")
        }
        if rx[6].is_match(c) && !uncertain && !prefer && !negative && !school_relaxed {
            hard("明示院校层次限制")
        }
        if rx[7].is_match(c) && !in_window && !listed && !prefer && !negative {
            if let Some(span) = graduate_alternative(c) {
                let year_now = chrono::Datelike::year(&Local::now()) as u32;
                if year_now.checked_sub(r.year).is_some_and(|age| age <= span) {
                    watch("另接受近期毕业生，请按毕业时间和报名日期核对期限")
                } else {
                    hard("毕业届别不符")
                }
            } else if rx[7]
                .find(c)
                .is_some_and(|m| m.as_str() == c.trim_end_matches("毕业生"))
                || has(
                    c,
                    &[
                        "仅限",
                        "只招",
                        "限定",
                        "限招",
                        "必须是",
                        "面向",
                        "限20",
                        "仅招",
                    ],
                )
            {
                hard("毕业届别不符")
            } else {
                watch("届别与当前资料不一致")
            }
        }
    }
    if has(&s, &["本科", "大专", "学历不限"]) {
        out.fit.push("学历要求包含本科".into())
    } else {
        watch("最低学历待核实")
    }
    if has(&s, &["不限专业", "专业不限", "不限制专业"])
        || (!r.major.is_empty() && s.contains(&r.major))
    {
        out.fit.push("岗位列出本专业或不限专业".into())
    } else {
        watch("专业范围需核实")
    }
    if !has(
        &s,
        &[
            "经验不限",
            "经验无要求",
            "校招",
            "校园招聘",
            "应届",
            "毕业生",
            "无需经验",
            "不限经验",
            "届",
        ],
    ) {
        watch("经验与届别待核实")
    }
    if has(&s, &["外语", "英语", "英文"]) && r.english_support {
        watch("核实口语使用频率")
    }
    if s.contains("保险公司") && !n.contains("保险") {
        watch("核实实际雇主及行业")
    }
    if has(&n, &["环保", "环评", "污水", "环科", "污染治理"]) {
        watch("环保方向，降低优先级")
    }
    if has(&s, &["专业优先", "院校优先", "985", "211", "双一流"]) {
        watch("核实简历筛选中的学校偏好")
    }
    if has(
        &s,
        &[
            "拆装维修",
            "独立维修",
            "基础电路",
            "掌握终端指令",
            "电路知识",
        ],
    ) {
        watch("核对电子电路、终端或设备维修实操能力，不能仅凭学历判定符合")
    }
    out.level = if out.hard.is_empty() {
        "candidate"
    } else {
        "exclude"
    }
    .into();
    out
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
        let mut s = screen(
            &format!("{} {}", self.company, self.title),
            &self.requirements(),
            r,
        );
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
                    .find(|(k, _)| matches!(k.to_ascii_lowercase().as_str(), "jobid" | "postid"))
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
