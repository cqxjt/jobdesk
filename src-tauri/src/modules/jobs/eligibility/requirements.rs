//! Evaluate independent conditions in their own scope. Keep the literal clause
//! for evidence, and only normalise a second string for matching.
use super::*;

struct Reasons<'a> {
    exclude: &'a str,
    review: &'a str,
    preferred: &'a str,
}

struct Part<'a> {
    field: &'static str,
    raw: &'a str,
    sentence: &'a str,
    s: String,
    prefer: bool,
    uncertain: bool,
    explicit: bool,
    trailing: bool,
    alternative: bool,
    next: String,
}

fn optional(s: &str) -> bool {
    rx!(r"优先|加分|更佳|为佳|非必[需须备要选]|非必填|可选项|并非硬性|非硬性|不强制|可放宽|不作硬性|不是必[需须备]|preferred|aplus|nicetohave|optional").is_match(s)
}

fn explicit(s: &str) -> bool {
    rx!(r"必须|必备|硬性要求|必要条件|仅限|只招|限招|仅招|须能|现场(?:写代码|编程|编码|编写代码)|上机编程|不得少于|至少|及以上(?:工作|实习)经验").is_match(s)
}

fn uncertain(s: &str) -> bool {
    rx!(r"待核|未明确|未披露|未注明|未提及|未要求|未列明|未写明|未标明|未列出|未提到|未标注|未公开|没有说明|没有明确|是否|待确认|不确定|据说|网传|疑似|^听说|未说明|或同等|不详|不明|尚未|可能要求|存疑|未核|未知").is_match(s)
}

impl Part<'_> {
    // Preference/negation is handled per condition, never once for the JD.
    fn mark(
        &self,
        c: &mut Check<'_>,
        kind: &'static str,
        at: usize,
        verdict: &'static str,
        fact: &str,
        reason: &str,
    ) {
        c.record(
            kind,
            verdict,
            Quote {
                field: self.field,
                raw: self.raw,
                at,
            },
            fact,
            reason,
        );
    }

    fn gate(
        &self,
        c: &mut Check<'_>,
        kind: &'static str,
        at: usize,
        hard: bool,
        fact: &str,
        reasons: Reasons<'_>,
    ) {
        let Reasons {
            exclude,
            review,
            preferred,
        } = reasons;
        if self.uncertain {
            self.mark(c, kind, at, "watch", fact, review)
        } else if self.prefer {
            self.mark(c, kind, at, "preferred", fact, preferred)
        } else if hard {
            self.mark(c, kind, at, "hard", fact, exclude)
        } else {
            self.mark(c, kind, at, "watch", fact, review)
        }
    }

    fn waived(&self, term: &str) -> bool {
        let Some(at) = self.s.find(term) else {
            return false;
        };
        rx!(r"(?:无须|无需|不要求|不需要|不需|不用|不涉及|没有|不必|无|免|不限制|不限|不强制要求|不考察|不考核)(?:会|能|能够|掌握|具备|使用|独立|熟练|掌握一门|有|写|相关|任何|工作|实际|现场|指定|既往|之前的|参与|进行|提供|参加|必须)*$").is_match(&self.s[..at])
        || rx!(r"^(?:语言|能力|水平|要求|经验|经历|背景|基础|条件|年限|门槛|技能|相关要求|[:：])*(?:不限|无要求|不作要求|不受限制|不要求|不作限制|并非必需|无硬性要求|不限制)").is_match(&self.s[at+term.len()..])
    }
}

pub(super) fn check(c: &mut Check<'_>, input: &Input<'_>) {
    let title = compact(input.title);
    let batch = compact(input.batch);
    if c.personal {
        for (field, raw, s) in [
            ("title", input.title, &title),
            ("batch", input.batch, &batch),
        ] {
            if s.contains("实习")
                && !has(
                    s,
                    &[
                        "非实习",
                        "实习经历",
                        "实习经验",
                        "实习优先",
                        "曾实习",
                        "实习或全职",
                        "全职或实习",
                        "含实习",
                    ],
                )
            {
                let student = has(
                    s,
                    &[
                        "实习生",
                        "在校实习",
                        "在读实习",
                        "应届实习",
                        "暑期实习",
                        "日常实习",
                        "实习岗",
                    ],
                ) || s == "实习";
                c.record(
                    "实习岗位",
                    if student { "hard" } else { "watch" },
                    Quote { field, raw, at: 0 },
                    "求职意向为全职",
                    if student {
                        "在校实习岗位"
                    } else {
                        "核实是否仅面向在读实习生"
                    },
                );
            }
        }
        if !title.contains("保险") && !compact(input.company).contains("保险") {
            if let Some(at) = input.jd.find("保险公司") {
                c.record(
                    "雇主",
                    "watch",
                    Quote {
                        field: "jd",
                        raw: input.jd,
                        at: compact(&input.jd[..at]).len(),
                    },
                    "排除保险类企业",
                    "核实实际雇主及行业",
                )
            }
        }
    }
    if let Some(m)=rx!(r"程序员|算法工程师|软件工程师|软件研发|前端开发|后端开发|全栈工程师|开发工程师|代码工程师|嵌入式工程师|算法研究|数据开发|软件开发|测试开发|研发工程师").find(&title){
        c.record("开发职责", "watch", Quote { field: "title", raw: input.title, at: m.start() }, "仅凭职位名无法确定编程门槛", "岗位名称涉及开发，核对是否需独立编程");
    }
    for (field, body) in [
        ("title", input.title),
        ("batch", input.batch),
        ("common_requirements", input.common),
        ("jd", input.jd),
        ("notes", input.notes),
    ] {
        let mut preference_section = false;
        let mut sentences = body
            .split(['。', '；', ';', '\n', '\r', '！', '？', '|'])
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .peekable();
        while let Some(sentence) = sentences.next() {
            if field == "notes" {
                let x = compact(sentence);
                if !(x.starts_with("官网经验要求")
                    || x.starts_with("官网工作年限")
                    || x.starts_with("官网经验门槛")
                    || x.starts_with("经验要求（官网requireworkyearsname")
                    || x.starts_with("经验要求(官网requireworkyearsname")
                    || x.starts_with("requireworkyearsname"))
                {
                    continue;
                }
            }
            let mut parts = sentence
                .split(['，', ',', '但', '且', '却'])
                .map(str::trim)
                .filter(|x| !x.is_empty())
                .peekable();
            while let Some(raw) = parts.next() {
                let s = compact(raw);
                if has(
                    &s,
                    &[
                        "加分项：",
                        "加分项:",
                        "优先条件：",
                        "优先条件:",
                        "加分条件：",
                        "加分条件:",
                    ],
                ) || matches!(s.as_str(), "加分项" | "优先条件" | "加分条件")
                {
                    preference_section = true
                }
                let force = explicit(&s);
                if force
                    || has(
                        &s,
                        &[
                            "基本要求",
                            "任职要求",
                            "任职资格",
                            "岗位职责",
                            "工作职责",
                            "硬性条件",
                            "必须条件",
                            "职位要求",
                            "岗位要求",
                        ],
                    )
                {
                    preference_section = false
                }
                let main = s.split(['（', '(']).next().unwrap_or_default();
                let prefer=preference_section || optional(main) || (main.is_empty() && optional(&s))
                    || rx!(r"[）)](?:者)?(?:优先|加分|更佳)$|[（(](?:非必[需须备要选]|非硬性|优先|加分项|可选)[）)]$").is_match(&s);
                let next = parts.peek().map_or_else(String::new, |x| compact(x));
                let trailing = !force && !prefer && optional(&next);
                // Only an explicit continuation may qualify the preceding
                // degree. A preference in the next paragraph is independent.
                let following = if next.is_empty() {
                    sentences.peek().copied().unwrap_or("")
                } else {
                    next.as_str()
                };
                let alternative = rx!(
                    r"^(?:或|亦可|也可|可用|可由|可凭|其他专业|非本专业)|^.{1,18}(?:可替代|可代替)"
                )
                .is_match(following);
                let p = Part {
                    field,
                    raw,
                    sentence,
                    explicit: force,
                    prefer,
                    uncertain: uncertain(&s),
                    trailing,
                    alternative,
                    next,
                    s,
                };
                if field == "notes" {
                    experience(c, &p);
                    continue;
                }
                cohort(c, &p);
                if field == "batch" {
                    continue;
                }
                programming(c, &p);
                education(c, &p);
                experience(c, &p);
                other(c, &p);
            }
        }
    }
}

fn programming(c: &mut Check<'_>, p: &Part<'_>) {
    let s = p.s.as_str();
    if let Some(m) =
        rx!(r"(?:coding|programming)(?:andengineering)?(?:skills?|ability|abilities|proficiency)")
            .find(s)
    {
        let option = s[m.end()..].starts_with("or") || p.next.starts_with("or");
        if option {
            c.record(
                "编程",
                "watch",
                Quote {
                    field: p.field,
                    raw: p.sentence,
                    at: 0,
                },
                "尚未核实其他路径的个人能力",
                "原文允许替代编程能力，需核实另一条路径",
            );
        } else if !has(s, &["notrequired", "notmandatory"]) {
            let required = has(s, &["must", "required", "mandatory", "essential"]);
            p.gate(
                c,
                "编程",
                m.start(),
                c.rules.no_code && required,
                if c.rules.no_code {
                    "排除独立编程要求"
                } else {
                    "编程能力待核实"
                },
                Reasons {
                    exclude: "明确要求编程能力",
                    review: "核实是否需独立编程",
                    preferred: "编程为加分项",
                },
            )
        }
        return;
    }
    let code=rx!(r"编程|写代码|编写代码|代码(?:能力|编写|开发|实现)|编码能力|现场编码|手撕(?:代码|算法)|编写(?:程序|脚本)|写脚本|程序设计|脚本开发|python|javascript|typescript|java|golang|c\+\+|c#|c语言|(?-u:\bsql\b)|rust语言|[一门种]开发语言|codingtest").find(s);
    let dev=rx!(r"(?:程序|软件|算法|算子|驱动|底层|前端|后端|嵌入式|脚本)(?:设计与|设计及)?开发|开发.{0,8}(?:程序|软件|脚本|工具链)|编写.{0,6}(?:算子|脚本)|softwaredevelopment").find(s);
    let no_code = c.rules.no_code;
    if let Some(m) = code {
        let fact = if no_code {
            "排除独立编程、指定编程语言及现场写代码"
        } else {
            "当前未开启编程硬排，技能仍需核实"
        };
        let waived = p.waived(m.as_str())
            || has(
                s,
                &[
                    "非编程",
                    "不写代码",
                    "不写任何代码",
                    "没有编程要求",
                    "无编程要求",
                    "无编程经验亦可",
                    "无编程经验可",
                    "零代码",
                    "无代码",
                    "免编程",
                ],
            );
        if p.uncertain {
            p.mark(
                c,
                "编程",
                m.start(),
                "watch",
                fact,
                "编程要求未披露，需核实是否要求独立编程",
            )
        } else if waived {
            if s.contains("编程经验") {
                p.mark(
                    c,
                    "编程经历",
                    m.start(),
                    "fit",
                    fact,
                    "原文不要求已有编程经验",
                )
            } else {
                p.mark(c, "编程", m.start(), "fit", fact, "原文明确免编程要求")
            }
        } else if p.trailing && !rx!(r"要求熟练|必须|独立编写|需参加|须掌握").is_match(s)
        {
            let offset = compact(&p.sentence[..p.sentence.find(p.raw).unwrap_or(0)]).len();
            c.record(
                "编程",
                "watch",
                Quote {
                    field: p.field,
                    raw: p.sentence,
                    at: offset + m.start(),
                },
                fact,
                "核实编程条件范围，后置优先可能修饰多项技能",
            )
        } else {
            let ambiguous=has(s,&["愿意学习","辅助编程","编程工具","编程助手","了解即可","基础了解","协助","配合开发","编程培训","编程教育","编程课程","编程产品","低代码","编程软件","代码审查"])
                || rx!(r"(?:或|/|任选|任意|至少一|其中一).{0,16}(?:excel|办公软件|可视化|tableau|powerbi|spss|非编程|项目|实践)|(?:excel|办公软件|可视化|tableau|powerbi|spss).{0,12}(?:或|/|任选|任意|其中一|至少一)").is_match(s)
                || (optional(s) && !p.prefer)
                || (m.as_str()=="sql" && !has(s,&["编程","代码","脚本","写sql","编写sql"]));
            let required=rx!(r"必须|要求|掌握|熟练|精通|熟悉|具备|擅长|至少一|必备|独立|有.{0,10}(?:能力|经验|基础)|(?:须|需|能够|能|会|负责|使用|能用).{0,8}(?:编程|写代码|编写|python|java|c\+\+|sql)|手撕|上机编程|现场|编程(?:测试|考试|笔试|上机|语言|能力|基础|经验|技能)|代码(?:编写|能力|开发)|编码能力|编写(?:程序|脚本|代码)|codingtest").is_match(s);
            p.gate(
                c,
                "编程",
                m.start(),
                no_code && required && !ambiguous,
                fact,
                Reasons {
                    exclude: "明确要求编程或掌握编程工具",
                    review: "涉及编程词汇，需核实实际工作内容",
                    preferred: "编程为加分项，核实是否有现场测试",
                },
            )
        }
    } else if let Some(m) = dev {
        if !has(
            s,
            &[
                "开发团队",
                "开发人员",
                "开发流程",
                "开发部门",
                "协调开发",
                "对接开发",
                "配合开发",
                "软件开发商",
            ],
        ) && !p.waived(m.as_str())
        {
            let hard = c.personal
                && no_code
                && p.field != "title"
                && has(
                    s,
                    &["独立开发", "独立负责", "独立完成", "必须掌握", "必须具备"],
                );
            p.gate(
                c,
                "开发职责",
                m.start(),
                hard,
                "需区分本人开发与协调研发",
                Reasons {
                    exclude: "明确要求独立编程开发",
                    review: "开发职责需核实是否要求独立编程",
                    preferred: "开发经历为加分项",
                },
            )
        }
    } else if let Some(m) = rx!(r"机考|上机测试|上机考试|算法题").find(s) {
        p.mark(
            c,
            "编程",
            m.start(),
            "watch",
            "需核实现场编程要求",
            "机考内容待核实",
        )
    }
}

// A discipline directly modifying the degree is a separate requirement even
// without “仅限”. Accept only complete noun phrases in requirement position,
// never a substring of a duty, a school name, or an open-ended subject area.
fn degree_major(c: &mut Check<'_>, p: &Part<'_>, major: &str, fact: &str) -> bool {
    let s = p.s.as_str();
    if !matches!(p.field, "jd" | "common_requirements") || !has(s, &["本科", "学士"]) {
        return false;
    }
    let prefix = rx!(r"^(?:(?:岗位要求|任职要求|任职资格|任职条件|招聘要求|学历要求|专业要求|基本要求|学历|要求|资格条件)[:：]?|[（(]?[0-9一二三四五六七八九十]+[）)、.．]|[•·\-]|(?:需|须|应|必须)?(?:具有|具备|拥有|取得|获得|为)|必须|需|须|仅限|限招|仅招|只招|全日制|统招|不要求|无需|无须|不限于|不接受|不招|非|不限定|不限|不限制|优先考虑)*")
        .find(s).unwrap().end();
    let heading = &s[..prefix];
    let clause = &s[prefix..];
    let degree = rx!(
        r"(?:全日制|大学)?(?:本科|学士)(?:及以上|以上|及以上层次)?(?:学历|学位|毕业生|毕业)?(?:及以上|以上)?(?:者)?(?:优先考虑|优先|更佳|为佳|加分|亦可|也可|可投|均可|非必需条件|非必须)?$"
    );
    let discipline = rx!(
        r"^(?:法学|法律|知识产权|政治学|社会学|经济学|金融学?|会计学?|财务管理|审计学|统计学|工商管理|市场营销|国际经济与贸易|管理学|数学|物理学|化学|生物学|医学|临床医学|口腔医学|护理学|药学|教育学|心理学|新闻学|传播学|汉语言文学|文学|英语|设计学|建筑学|土木工程|机械工程|电气工程|自动化|电子信息工程|计算机科学与技术|计算机|软件工程|信息安全|网络工程|数据科学与大数据技术)$"
    );
    let known = c.personal && !major.is_empty();
    let mut named = false;
    let mut seen_degree = false;
    let mut alternative = p.alternative;
    for part in clause.split(['、', '或', '/', '／']) {
        let part = part.trim_start_matches('者');
        let ending = degree.find(part);
        let name = part[..ending.map_or(part.len(), |m| m.start())].trim_end_matches("专业");
        let same = known && name == major.trim_end_matches("专业");
        if !same && !discipline.is_match(name) {
            if seen_degree {
                alternative = true;
                break;
            }
            return false;
        }
        named |= same;
        seen_degree |= ending.is_some();
    }
    if !seen_degree {
        return false;
    }
    let waiver = has(
        heading,
        &["不要求", "无须", "无需", "不限定", "不限", "不限制"],
    ) || heading.ends_with("非") && has(clause, &["亦可", "也可", "均可", "可投"]);
    let refused = has(heading, &["不接受", "不招"]);
    let (status, reason) = if p.uncertain || (heading.ends_with("非") && !waiver) {
        ("watch", "核实学历对应的专业范围")
    } else if p.prefer {
        ("preferred", "学历对应的专业为优先条件")
    } else if waiver {
        ("fit", "原文未将该专业设为必要条件")
    } else if alternative {
        ("watch", "专业另有替代条件，需核实适用路径")
    } else if !known {
        ("watch", "学历有明确专业要求，个人专业待核实")
    } else if refused && named {
        ("hard", "明确不接受本专业")
    } else if refused || named {
        ("fit", "本专业符合所列专业范围")
    } else {
        ("hard", "明确限定的专业范围不含本人的本科专业")
    };
    p.mark(c, "专业", prefix, status, fact, reason);
    true
}

// Scope the English "required" to the degree, not to a different skill.
// "or related fields" stays within CS. A different discipline or a
// substitutable qualification must be checked on its own merits.
fn english_major(c: &mut Check<'_>, p: &Part<'_>, major: &str, fact: &str) -> bool {
    let s = p.s.as_str();
    let Some(m) = rx!(r"(?:degree|major|students?|graduates?)incomputerscience").find(s) else {
        return false;
    };
    let tail = &s[m.end()..];
    let sole=rx!(r"^(?:or(?:a|an)?(?:closely)?related(?:fields?|disciplines?|majors?))?(?:(?:is|are)?(?:required|mandatory|essential))?[.:]?$").is_match(tail);
    let mandatory=rx!(r"(?:is|are)?(?:required|mandatory|essential)[.]?$|^(?:required:|musthave|musthold|requires?)").is_match(s);
    let waiver =
        rx!(r"notrequired|notmandatory|notessential|^no(?:bachelor['’]?s)?degree").is_match(s);
    let matches = matches!(
        major,
        "计算机" | "计算机科学" | "计算机科学与技术" | "computerscience"
    );
    let (status, reason) = if p.uncertain || p.next.starts_with("or") {
        ("watch", "需核实计算机专业要求及替代条件")
    } else if p.prefer {
        ("preferred", "计算机相关专业优先")
    } else if waiver {
        ("fit", "原文未将计算机专业设为必要条件")
    } else if matches && c.personal {
        ("fit", "岗位列出本专业")
    } else if mandatory && sole && c.personal && c.rules.no_code && !major.is_empty() {
        ("hard", "明确限定计算机相关专业，命中当前排除规则")
    } else {
        ("watch", "需核实计算机相关专业范围、学历及替代条件")
    };
    let fact = if status == "hard" {
        format!("{fact}，已开启计算机相关专业硬性要求排除")
    } else {
        fact.to_owned()
    };
    p.mark(c, "专业", m.start(), status, &fact, reason);
    true
}

fn education(c: &mut Check<'_>, p: &Part<'_>) {
    let s = p.s.as_str();
    if let Some(m)=rx!(r"本科|学士|大专|专科|硕士|博士|研究生|学历不限|不限学历|无学历要求|学历无要求|bachelor|master'sdegree").find(s){
        let higher=has(s,&["硕士","博士","研究生","master'sdegree"]);
        let open=has(s,&["本科","学士","大专","专科","不限学历","学历不限","无学历要求","学历无要求","bachelor"]) && !has(s,&["不含本科","不接受本科","本科不可","本科除外","本科不得","本科及以下不"]);
        if higher && !open && !p.waived(m.as_str()) {
            let hard=c.personal && !has(s,&["或同等","可替代","可代替","或具备","或持有","或提供","硕士生导师","博士生导师","研究生课程","联合培养","攻读"]);
            p.gate(c, "学历", m.start(), hard, "当前为本科求职条件", Reasons { exclude: "最低学历高于本科", review: "核实最低学历及可替代条件", preferred: "研究生学历优先" })
        } else if p.uncertain {
            p.mark(c,"学历",m.start(),"watch","当前为本科求职条件","最低学历待核实")
        } else if open || p.waived(m.as_str()){
            p.mark(c,"学历",m.start(),"fit","当前为本科求职条件","学历要求包含本科")
        }else{
            p.gate(c, "学历", m.start(), c.personal, "当前为本科求职条件", Reasons { exclude: "不接受本科学历", review: "核实学历范围", preferred: "学历优先条件" })
        }
    }
    if let Some(m) =
        rx!(r"985|211|双一流|重点院校|重点大学|一本院校|本科第一批院校|一本及以上|世界前[0-9]+")
            .find(s)
    {
        if has(
            s,
            &[
                "不限学校",
                "不限制院校",
                "不限院校",
                "不限制学校",
                "学校不限",
                "院校不限",
                "非985亦可",
            ],
        ) || p.waived(m.as_str())
        {
            p.mark(
                c,
                "院校",
                m.start(),
                "fit",
                "按院校范围核对",
                "原文不限制院校",
            )
        } else {
            p.gate(
                c,
                "院校",
                m.start(),
                c.personal
                    && !has(
                        s,
                        &[
                            "科研项目",
                            "合作",
                            "院校资源",
                            "专业排名",
                            "高校客户",
                            "联合",
                            "毕业生服务",
                        ],
                    ),
                "当前按普通本科路径核对",
                Reasons {
                    exclude: "明示院校层次限制",
                    review: "院校或专业信息待核实",
                    preferred: "核实简历筛选中的学校偏好",
                },
            )
        }
    }
    let open=rx!(r"专业[:：]?(?:不限|无限制|无要求|不受限|不作限制|不限制)|不限专业|不限制专业|不要求专业|无专业要求|不限定专业|各专业均可|对专业无要求|(?:其他|跨|非计算机|所有|各)专业(?:者)?(?:亦可|也可|可投|均可|均能|可报|可申请)").find(s);
    let major = compact(&c.rules.major);
    let fact = if c.personal && !major.is_empty() {
        format!("本科专业为{}", c.rules.major.trim())
    } else if c.rules.no_code {
        "专业未提供，已开启计算机专业硬性限制筛选".to_owned()
    } else {
        "本科学习专业待确认".to_owned()
    };
    if let Some(m) = open {
        if !p.uncertain {
            p.mark(
                c,
                "专业",
                m.start(),
                "fit",
                &fact,
                "岗位列出本专业或不限专业",
            );
            return;
        }
    }
    if degree_major(c, p, &major, &fact) || english_major(c, p, &major, &fact) {
        return;
    }
    let cs=rx!(r"计算机(?:类|科学与技术|科学|技术|软件)?(?:及|或|等|类)?(?:相关)?专业|(?:软件工程|网络工程|信息安全|信息技术)(?:等|类)?(?:相关)?专业|(?:限招|要求|限|只招|专业要求|专业[:：]|专业为).{0,6}(?:计算机|软件工程)(?:类|方向|或|$)|计算机类$|计算机.{0,16}专业").find(s);
    let major_clause=rx!(r"专业要求|专业范围|专业限制|专业[:：为]|专业背景|专业毕业|相关专业|对口专业|限定专业|其他专业|等专业|(?:[一-龥]{2,12})专业(?:者|毕业|优先|背景|学历|限|出身|$)|(?:法学|医学|工程|经济学|文学|理学|教育学|管理学|金融学|设计学)(?:类|专业)?(?:本科|学士|硕士)|computer science|computerscience|(?:degree|major)in[a-z]+|计算机背景|专业不限").find(s);
    let Some(m) = cs.or(major_clause).or(open) else {
        return;
    };
    if has(
        s,
        &[
            "专业能力",
            "专业技能",
            "专业知识",
            "专业素养",
            "专业水平",
            "专业课程",
            "专业培训",
            "专业服务",
            "专业性",
            "不接受其他专业",
            "其他理工科专业不接受",
        ],
    ) && cs.is_none()
    {
        return;
    }
    let known = !major.is_empty() && c.personal;
    let named = known && s.contains(&major);
    let denied = named
        && (rx!(r"不接受|不得为|不招|拒绝|排除|不包括|不含|不考虑").is_match(s)
            || has(s, &["除外", "不得报考", "不可投", "不能报"]));
    let broad=rx!(r"理工|工科|其他专业|不限于|跨专业|非计算机|或其他|或其它|等相关|等专业|相关学科|同等|可替代|或有|或具备").is_match(s);
    let mixed=cs.is_some() && (rx!(r"管理|机械|环境|自动化|机电|土木|化工|营销|语言|经济|数学|工商|商科|电子|电气|法律|统计|艺术|材料|金融|中文|物理|设计|新闻|商务|信息管理|工程管理").is_match(s)
        || (s.contains(['、','/','或']) && s.split(['、','/','或']).any(|v|!has(v,&["计算机","软件工程","信息安全","网络工程","信息技术"]))));
    let closed=rx!(r"仅限|只招|仅招|限招|专业限|限定|必须(?:是|为)|专业须为|限于|^限|要求.{0,10}专业(?:毕业|背景|$)|专业要求[:：]|专业[:：为]").is_match(s);
    let cs_only = cs.is_some()
        && !mixed
        && !has(
            s,
            &[
                "操作",
                "知识",
                "技能",
                "二级",
                "等级考试",
                "背景",
                "软件应用",
                "熟练使用",
                "操作系统",
                "专业兴趣",
                "课程",
            ],
        );
    if !p.uncertain && named && !denied && !p.prefer {
        p.mark(
            c,
            "专业",
            m.start(),
            "fit",
            &fact,
            "岗位列出本专业或不限专业",
        );
    } else if p.trailing && !p.explicit && cs.is_some() {
        c.record(
            "专业",
            "watch",
            Quote {
                field: p.field,
                raw: p.sentence,
                at: 0,
            },
            &fact,
            "核实专业要求与后置优先条件范围",
        )
    } else {
        let reject = denied
            || (!named
                && !broad
                && ((cs_only && c.rules.no_code)
                    || (closed
                        && known
                        && !has(
                            s,
                            &[
                                "相关专业",
                                "专业背景不限",
                                "非限定",
                                "非限制",
                                "专业知识",
                                "等方向",
                            ],
                        ))));
        let reason = if denied {
            "明确不接受本专业"
        } else if cs_only {
            "限计算机等相关专业"
        } else {
            "限定其他专业"
        };
        p.gate(
            c,
            "专业",
            m.start(),
            reject,
            &fact,
            Reasons {
                exclude: reason,
                review: if has(s, &["理工", "工科"]) {
                    "列有多个理工科方向，需确认本专业是否在接收范围"
                } else {
                    "专业范围需核实"
                },
                preferred: if cs.is_some() {
                    "计算机相关专业优先"
                } else {
                    "专业为优先条件，未确认该加分项"
                },
            },
        )
    }
}

fn cohort(c: &mut Check<'_>, p: &Part<'_>) {
    let s = p.s.as_str();
    let nav = matches!(p.field, "batch" | "title")
        || has(s, &["栏目", "频道", "链接", "公告标题", "专场", "校招首页"]);
    let grad =
        rx!(r"20[0-9]{2}(?:(?:年|届)?(?:[、/／和及或与]|以及|或者|[-到至—~～–])20[0-9]{2})*年?届")
            .find(s);
    let configured = c.personal && (1990..=2100).contains(&c.rules.year);
    let fact = if configured {
        format!("毕业届别为{}届", c.rules.year)
    } else {
        "毕业时间待确认".to_string()
    };
    if let Some(m)=grad {
        let yr=c.rules.year;
        let list=m.as_str();
        let listed=rx!(r"20[0-9]{2}").find_iter(list).any(|n|n.as_str().parse::<u32>()==Ok(yr))
            || rx!(r"(20\d\d)(?:年|届)?[-到至—~～–](20\d\d)年?届").captures(list).is_some_and(|x|{
                let lo=x[1].parse::<u32>().unwrap_or(u32::MAX);
                let hi=x[2].parse::<u32>().unwrap_or(0);
                (lo..=hi).contains(&yr)
            });
        let denied=has(s,&["不招","不接受","不可申请","不得报名","不得报考","不可报考","不能报考","届除外","不含"]);
        let second_path=s.contains(&format!("{yr}届")) && has(s,&["亦可","也可","可报","可投","均可"]);
        let allowed=!denied && (listed || second_path) && configured;
        let window=rx!(r"届(?:应届)?(?:毕业生|学生|生)?(?:或者?|/|／)毕业(?:后)?([一二两三123])年以?内").captures(s);
        let hard=!nav && configured && (denied && listed || !denied && !listed && !second_path && (
            m.as_str()==s.trim_end_matches("毕业生") || rx!(r"仅限|只招|限定|限招|要求|必须是|面向|限20|仅招|招聘对象[:：]|应聘对象[:：]|届别[:：]").is_match(s)));
        let also=p.next.contains(&format!("{yr}届")) && has(&p.next,&["亦可","可投","可报","也可","均可"]);
        if p.prefer || p.uncertain {
            p.gate(c, "届别", m.start(), false, &fact, Reasons { exclude: "毕业届别不符", review: "核实实际招聘届别", preferred: "毕业届别为优先条件" })
        }else if allowed && !nav {
            p.mark(c,"届别",m.start(),"fit",&fact,"原文接收当前毕业届别")
        }else if hard && window.is_some_and(|x|{
            let years=match &x[1]{"一"|"1"=>1,"二"|"两"|"2"=>2,_=>3};
            c.year_now.checked_sub(yr).is_some_and(|age|age<=years)
        }){
            p.mark(c,"届别",m.start(),"watch",&fact,"另接受近期毕业生，请按毕业时间和报名日期核对期限")
        }else if hard && !also {
            p.mark(c,"届别",m.start(),"hard",&fact,"毕业届别不符")
        }else if !allowed && !also {
            p.mark(c,"届别",m.start(),"watch",&fact,"届别与当前资料不一致，请核实报名范围")
        }
    }else if let Some(m)=rx!(r"20[0-9]{2}年?(?:校招|校园招聘|春招|秋招)|(?:校招|校园招聘|春招|秋招)20[0-9]{2}|[0-9]{2}届|20[0-9]{2}年(?:[0-9]{1,2}月)?(?:[0-9]{1,2}日)?(?:以前|以后|前|后|期间|间)?毕业|毕业(?:时间|日期|区间).{0,8}20[0-9]{2}|毕业.{0,4}年以?内").find(s){
        if !p.prefer {p.mark(c,"届别",m.start(),"watch",&fact,"核实校招栏目、毕业区间和补录范围")}
    }else if has(s,&["不限届","届别不限","不限毕业年份"]) {
        p.mark(c,"届别",0,"fit",&fact,"原文不限制毕业届别")
    }
    if let Some(m) =
        rx!(r"在读|在校生|在校学生|在校实习|学生身份|未毕业学生|非应届|不接受应届|应届生不得")
            .find(s)
    {
        if has(
            s,
            &[
                "或应届",
                "应届或",
                "或毕业生",
                "实习另限",
                "在读优先",
                "不要求在读",
                "不要求在校",
                "无需在读",
                "非在读也可",
                "不限在读",
                "非应届也可",
                "非应届亦可",
            ],
        ) {
            return;
        }
        let hard = c.personal
            && (has(
                s,
                &[
                    "仅限",
                    "只招",
                    "仅招",
                    "必须",
                    "须为",
                    "需为",
                    "限在读",
                    "限在校",
                    "在校实习",
                    "在读实习",
                    "不接受应届",
                    "应届生不得",
                ],
            ) || (s.contains("实习") && has(s, &["面向", "在读学生", "在校生"])));
        p.gate(
            c,
            "学生身份",
            m.start(),
            hard,
            "当前按应届全职路径核对",
            Reasons {
                exclude: "岗位仅限在读实习或不接受应届",
                review: "核实在读要求与毕业身份",
                preferred: "学生身份为优先条件",
            },
        )
    }
}

// Only ignore a mention when the clause itself describes producing a
// deliverable from experience, or a distinct, non-quantified skill bonus.
// A waiver or another eligibility condition anywhere in that clause wins.
enum ExperienceContext {
    Duty,
    SkillBonus,
}
fn experience_context(s: &str) -> Option<ExperienceContext> {
    if !s.contains("经验") || uncertain(s)
        || rx!(r"年|实习|应届|不限|放宽|可抵|替代|代替|免除|可无|不要求|无需|必须|要求|必备|至少|须有|需有|工作经历|工作经验|从业经验|申请|可投").is_match(s) {
        return None
    }
    if rx!(r"^(?:将|把).{0,30}经验(?:沉淀|整理|总结|提炼|转化|归纳|汇编)(?:为|成)|^(?:.{0,12}[:：])?(?:负责|组织|协助)?(?:复盘|总结|沉淀|梳理|分享|提炼|归纳|整理).{0,24}经验").is_match(s) {
        return Some(ExperienceContext::Duty)
    }
    if rx!(r"^(?:有|具备|具有)?[^或否]{2,60}(?:专项|项目|搭建|改造|配置|实施|开发|运营|设计|实操)经验(?:者)?(?:加分|为加分项|优先)$").is_match(s) {
        return Some(ExperienceContext::SkillBonus)
    }
    None
}

// A notice can have an unrelated unrecognised heading. Do not waive that
// warning. Require independent, verbatim row provenance for every minimum
// before deciding the narrower question of experience.
fn attributed_work_rows(
    input: &Input<'_>,
    quality: &Value,
    minima: &[String],
    extra: &[String],
) -> bool {
    let Some(notice) = input.notice else {
        return false;
    };
    if quality["sourceCount"] != 1
        || input.source.is_empty()
        || notice["jd"] != input.jd
        || notice["edited_jd"] != input.jd
        || notice["company"] != input.company
        || notice["title"] != input.title
        || notice["fields"]["experience"] != "conflict"
        || notice["fields"]["scope"] != "conflict"
    {
        return false;
    }
    let Some(reasons) = notice["reasons"].as_array() else {
        return false;
    };
    if !reasons
        .iter()
        .any(|r| r == "未识别栏目，需核对原文适用范围")
        || reasons.iter().any(|r| {
            !matches!(
                r.as_str(),
                Some("未识别栏目，需核对原文适用范围" | "同一字段出现多次，需核对原文")
            )
        })
    {
        return false;
    }
    let Some(proofs) = notice["evidence"].as_array() else {
        return false;
    };
    let mut previous = 0;
    let mut origin = None;
    let mut matched = Vec::new();
    let rows = quality["evidence"]
        .as_array()
        .map_or(&[][..], Vec::as_slice);
    for e in proofs {
        let text = compact(e["text"].as_str().unwrap_or_default());
        if e["field"] == "other" && rx!(r"年限|经验|实习|替代|应届|不限|放宽").is_match(&text)
        {
            if e["scope"] != "job"
                || e["status"] != "extracted"
                || e["source"] != input.source
                || e["version"].as_str().is_none_or(str::is_empty)
                || (!notice["version"].is_null() && e["version"] != notice["version"])
                || !compact(input.jd).contains(&text)
            {
                return false;
            }
            for clause in e["text"]
                .as_str()
                .unwrap_or_default()
                .split(['，', ',', '；', ';', '。', '\n', '\r'])
            {
                let part = compact(clause);
                if rx!(r"年限|经验|实习|替代|应届|不限|放宽|代替|可抵").is_match(&part)
                    && experience_context(&part).is_none()
                {
                    return false;
                }
            }
        }
        if e["field"] != "experience" {
            continue;
        }
        let Some(row) = e["row"].as_u64() else {
            return false;
        };
        let Some(version) = e["version"].as_str().filter(|s| !s.is_empty()) else {
            return false;
        };
        let location = (version, &e["attachment"], &e["sheet"]);
        if e["scope"] != "job"
            || e["status"] != "extracted"
            || e["source"] != input.source
            || origin.is_some_and(|prior| prior != location)
            || row <= previous
            || text.is_empty()
            || !rows.iter().any(|q| {
                q["field"] == "experience"
                    && q["scope"] == "job"
                    && q["row"] == row
                    && q["status"] == "extracted"
                    && q["level"] == "notice"
                    && compact(q["quote"].as_str().unwrap_or_default()) == text
            })
        {
            return false;
        }
        let Some(minimum) = minima.get(matched.len()) else {
            return false;
        };
        let head = text
            .split(['；', ';', '。', '\n', '，', ','])
            .next()
            .unwrap_or_default();
        if head.is_empty() || !minimum.ends_with(head) || !compact(input.jd).contains(&text) {
            return false;
        }
        previous = row;
        origin = Some(location);
        matched.push(text);
    }
    matched.len() == minima.len()
        && extra
            .iter()
            .all(|s| matched.iter().any(|row| row.contains(s)))
}

// A duplicate experience field in a single notice can disagree on the
// duration without disagreeing on *whether* prior work is required. Only
// retain already proven rejections. A review or a missing duration never
// becomes a rejection because another clause contains a larger number.
pub(super) fn all_work_minima_fail(c: &Check<'_>, input: &Input<'_>) -> bool {
    let Some(quality) = input.quality else {
        return false;
    };
    let fields = &quality["fields"];
    if !c.personal
        || !c.rules.no_experience
        || input.title.trim().is_empty()
        || fields["experience"] != "conflict"
        || quality["sourceCount"].as_u64().is_some_and(|n| n != 1)
        || quality["summaryOnly"] == true
        || [
            "title",
            "company",
            "batch",
            "jd",
            "requirements",
            "common_requirements",
        ]
        .iter()
        .any(|key| matches!(fields[*key].as_str(), Some("conflict" | "read_failed")))
    {
        return false;
    }

    let mut minima = Vec::new();
    let mut extra = Vec::new();
    for e in &c.evidence {
        if !matches!(
            e.kind,
            "工作年限" | "工作经验" | "实习经历" | "项目经历" | "实习岗位"
        ) {
            continue;
        }
        if e.field != "jd" {
            return false;
        }
        let s = compact(&e.text);
        // A separate non-numeric skill requirement in the same proven
        // row stays under review. It is not an alternative to tenure.
        if e.kind == "工作经验"
            && e.outcome == "watch"
            && rx!(r"^(?:具备|具有|须有|需有)[\p{Han}a-z]{2,35}相关经验$").is_match(&s)
            && !rx!(r"年|替代|实习|项目|优先|放宽|可选|亦可|不|免|或有|或具备").is_match(&s)
        {
            extra.push(s);
            continue;
        }
        if e.kind != "工作年限" || e.outcome != "hard" {
            return false;
        }
        // A slash in an industry list does not join alternative minima.
        if s.contains(['/', '／'])
            && !rx!(
                r"年(?:及以上|以上)?(?:[\p{Han}a-z]{1,10}[/／]){1,6}[\p{Han}a-z]{1,10}相关工作经验$"
            )
            .is_match(&s)
        {
            return false;
        }
        if optional(&s) || uncertain(&s)
            || rx!(r"实习|项目|校园|实训|实践|兼职|志愿|在校|毕业|不|免|无需|无须|以下|以内|最多|至多|可选|应届|或|替代|代替|放宽|抵扣|等同|优先|加分|可无|择一|二选一|[-~至到—～][0-9]").is_match(&s)
            || !rx!(r"(?:^|[^0-9])(?:[1-9][0-9]?|[一二三四五六七八九十两])年").is_match(&s)
            || !has(&s,&["工作年限","工作经验","工作经历","行业经验","相关经验","从业经历","从业经验","经验要求","经验：","经验:"]) {
            return false
        }
        minima.push(s);
    }
    if minima.len() < 2 || fields["scope"] == "read_failed" {
        return false;
    }
    if (fields["scope"] == "conflict" || !extra.is_empty())
        && !attributed_work_rows(input, quality, &minima, &extra)
    {
        return false;
    }

    // The display list is bounded. Check the original clauses too, so an
    // unrecognised third condition or a cross-line alternative cannot hide.
    for body in [input.jd, input.common] {
        for raw in body.split([
            '。', '；', ';', '\n', '\r', '！', '？', '|', '，', ',', '但', '且', '却',
        ]) {
            let s = compact(raw);
            if rx!(r"替代|代替|可抵|可放宽|无须工作|接受应届|应届.{0,6}(?:可|不限)|实习|^或|^亦可")
                .is_match(&s)
                || (has(&s, &["经验", "工作年限", "工作经历", "从业经历"])
                    && !minima.contains(&s)
                    && !extra.contains(&s)
                    && experience_context(&s).is_none())
            {
                return false;
            }
        }
    }

    // Resolve only same-job quotes already present in the JD. A different
    // version, a common requirement or a conflicting source stays in review.
    quality["evidence"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|e| {
            e["field"] == "experience"
                && !matches!(
                    e["status"].as_str(),
                    Some("watch" | "hard" | "preferred" | "fit")
                )
        })
        .all(|e| {
            let quote = compact(e["quote"].as_str().unwrap_or_default());
            let head = quote
                .split(['；', ';', '。', '\n', '，', ','])
                .next()
                .unwrap_or_default();
            !head.is_empty()
                && compact(input.jd).contains(&quote)
                && e["scope"].as_str().is_none_or(|s| s == "job")
                && !matches!(
                    e["status"].as_str(),
                    Some("unrestricted" | "conflict" | "read_failed" | "not_stated")
                )
                && minima.iter().any(|s| s.contains(head))
        })
}

fn experience(c: &mut Check<'_>, p: &Part<'_>) {
    let s = p.s.as_str();
    match experience_context(s) {
        Some(ExperienceContext::Duty) => return,
        Some(ExperienceContext::SkillBonus) => {
            p.mark(
                c,
                "经验偏好",
                s.find("经验").unwrap_or_default(),
                "preferred",
                "未核实专项经历",
                "专项经历为独立加分项",
            );
            return;
        }
        None => {}
    }
    let fresh=rx!(r"(?:接收|接受|欢迎|招收|可为|含|面向|招|或|包括|允许|限)?应届(?:毕业生|学生|生)?(?:亦可|也可|可投|可报|可申请|可放宽)?").find(s);
    let open=rx!(r"(?:工作|从业|相关)?(?:经验|工作年限|年限|工作经历)[:：]?(?:不限|无要求|不作要求|不限制|不做要求|无限制)|不限(?:工作)?(?:年限|经验)|无(?:工作|相关)?经验(?:亦可|也可|可|均可)|(?:不用|免|不要求|无需|无须|不需要|可无|接受无)(?:有|具备)?(?:相关)?(?:工作|实习|行业)?(?:经验|经历)|0[-~至到—][1-9]|[1一]年以内|noexperiencerequired").find(s);
    let years=rx!(r"(?:[1-9][0-9]*|[一二三四五六七八九十两])(?:[-~至到—][0-9]+)?年(?:及以上|以上|起)?[^限]{0,28}(?:经验|经历|工作年限)|(?:工作年限|经验要求|年限要求|工作经验|从业经历|工作经历)[:：为]?(?:[1-9]|[一二三四五六七八九十两])|[1-9][0-9]*\+?years?.{0,25}experience").find(s);
    // Reverse order in labelled years fields ("工作年限：三年") and
    // quantified requirement text ("相关经验两年以上").
    let years=years.or_else(|| {
        if rx!(r"不要求|不需要|无需|无须|可无|否定|无经验|未满|免除|替代|代替|实习|项目|实践").is_match(s) {
            return None
        }
        rx!(r"(?:相关(?:工作)?经验|行业经验|经验[:：]|工作年限|工作经验)(?:要求)?[:：为]?(?:至少|满|达到|需满)?(?:[1-9][0-9]?|[一二三四五六七八九十两])年(?:及以上|以上|起)?").find(s)
    });
    let internship=rx!(r"实习(?:工作)?(?:经验|经历)|实习(?:或者?|/|／)(?:相关|实际|产品|个人|校园)?项目|(?:必须|须|需|要求|至少|具备|有过|曾有).{0,12}实习(?:过|背景|$)").find(s);
    let work=rx!(r"(?:有|具备|需要|要求|须|需|拥有|具有|需要有).{0,22}(?:工作经历|从业经历|经验)|(?:工作|行业|相关|管理|运营|运维|销售|投放|门店|从业)经验|(?:[一二三四五六两1-9]|十)年(?:以上|及以上)?(?:工作|任职|从业)|项目(?:经历|经验)").find(s);
    let has_exp = years.or(internship).or(work);
    let project = has(s, &["项目经历", "项目经验", "项目实践", "项目背景"]);
    let alternative=rx!(r"(?:或|／|/)(?:接受|接收|欢迎|含|包括|可为)?应届|接受应届|应届(?:毕业生|生)?(?:亦可|也可|可投|可报|可申请|可放宽)|含应届").is_match(s)
        || rx!(r"^(?:或|也|优秀)?(?:接受|接收|欢迎|含)?应届(?:毕业生|生)?(?:亦可|也可|可投|可报|可申请|可放宽|$)").is_match(&p.next);
    let personal = c.personal && c.rules.no_experience;
    let fact = if personal {
        "无正式工作及实习经历"
    } else {
        "工作及实习经历未核实"
    };
    if let Some(m) = fresh {
        if !has(
            s,
            &[
                "不接受应届",
                "非应届",
                "应届生不得",
                "应届生不可",
                "拒绝应届",
                "不招应届",
            ],
        ) {
            let viable =
                c.personal && c.rules.year.abs_diff(c.year_now) <= 1 && c.rules.year <= c.year_now;
            if p.prefer {
                p.mark(
                    c,
                    "应届资格",
                    m.start(),
                    "preferred",
                    "按当前毕业年份核对",
                    "应届毕业生优先",
                )
            } else if !p.uncertain
                && (!c.personal || viable || s.contains(&format!("{}届", c.rules.year)))
            {
                p.mark(
                    c,
                    "应届资格",
                    m.start(),
                    "fit",
                    "按当前毕业年份核对",
                    "原文面向或接受应届毕业生",
                )
            } else {
                p.mark(
                    c,
                    "应届资格",
                    m.start(),
                    "watch",
                    "按当前毕业年份核对",
                    "请确认是否符合本批次应届资格",
                )
            }
        }
    }
    if let Some(m) = open {
        if !p.uncertain
            && !s.contains("不得少于")
            && !s[..m.start()].ends_with("毕业")
            && !s[..m.start()].ends_with("毕业后")
        {
            let kind = if m.as_str().contains("实习") {
                "实习经历"
            } else if m.as_str().contains("年限") {
                "工作年限"
            } else {
                "工作经验"
            };
            p.mark(
                c,
                kind,
                m.start(),
                "fit",
                fact,
                if m.as_str().contains("年限") {
                    "原文未设置最低工作年限"
                } else {
                    "原文未设相应最低经验要求"
                },
            );
            return;
        }
    }
    let Some(m) = has_exp else { return };
    if rx!(r"编程经验|项目经验分享|提高.{0,5}经验|积累.{0,6}经验|分享.{0,6}经验|总结经验|任职资格经验不限").is_match(s) && internship.is_none() && years.is_none(){return}
    let kind = if internship.is_some() {
        "实习经历"
    } else if years.is_some() {
        "工作年限"
    } else {
        "工作经验"
    };
    let replacement = (project
        && has(
            s,
            &["或", "/", "／", "替代", "代替", "抵扣", "等同", "二选一"],
        ))
        || (has(&p.next, &["项目经历", "项目经验", "项目实践"])
            && has(&p.next, &["替代", "代替", "抵扣", "等同", "亦可", "也可"]));
    if replacement
        || (project
            && internship.is_none()
            && !has(s, &["工作经验", "工作经历", "行业经验", "从业经历"]))
    {
        let quote = if replacement && !project {
            p.sentence
        } else {
            p.raw
        };
        c.record(
            "项目经历",
            if p.prefer { "preferred" } else { "watch" },
            Quote {
                field: p.field,
                raw: quote,
                at: 0,
            },
            "项目相关性尚未核实",
            "需核实项目经历及其可替代范围",
        );
    } else if alternative && !p.uncertain && !p.prefer {
        if rx!(r"优秀应届|可放宽").is_match(s) || rx!(r"优秀应届|可放宽").is_match(&p.next)
        {
            c.record(
                kind,
                "watch",
                Quote {
                    field: p.field,
                    raw: p.sentence,
                    at: 0,
                },
                fact,
                "应届放宽附带条件，需核实能否适用",
            )
        } else if fresh.is_none() && !p.next.is_empty() {
            c.record(
                "应届资格",
                "fit",
                Quote {
                    field: p.field,
                    raw: p.sentence,
                    at: 0,
                },
                fact,
                "另有应届毕业生路径",
            )
        }
    } else {
        // A preferred industry inside parentheses does not make the
        // preceding experience optional. Preserve both literal scopes.
        let industry=rx!(r"[（(]([^）)]{1,90}(?:行业|领域|门店|品牌|企业|公司|零售|餐饮|服饰|电商|汽车|互联网)(?:者|背景|经历|经验)?(?:优先|更佳|为佳))[）)]$").captures(p.raw);
        let main = if let Some(group) = industry.as_ref() {
            c.record(
                "行业偏好",
                "preferred",
                Quote {
                    field: p.field,
                    raw: &group[1],
                    at: 0,
                },
                "未核实相关行业经历",
                "括号内的行业经历为优先条件",
            );
            s.split(['（', '(']).next().unwrap_or(s)
        } else {
            s
        };
        let experience_only = years.is_none()
            && internship.is_none()
            && !has(
                main,
                &["工作经验", "工作经历", "从业经历", "全职经验", "正式工作"],
            )
            && rx!(r"(?:须有|需有|必须有|具备|具有|拥有|要求有).{1,18}经验").is_match(main);
        if experience_only
            && !p.prefer
            && !p.uncertain
            && !has(
                main,
                &["不要求", "无需", "不需要", "不必", "或", "替代", "不限"],
            )
        {
            p.mark(
                c,
                kind,
                m.start(),
                "watch",
                if personal {
                    "无正式工作及实习经历，非正式实践未核实"
                } else {
                    "相关实践经历未核实"
                },
                "原文明确要求相关经验，需核实个人实践及岗位认可范围",
            );
            return;
        }
        let specific=years.is_some() || (internship.is_some() && rx!(r"有|具备|必须|须|需|要求|至少|一段").is_match(s))
            || rx!(r"(?:须有|需有|要求有|必须有|必须具备|需具备|要求具备|具有|具备|须具备|拥有).{0,18}(?:工作经验|工作经历|从业经历|行业经验|相关经验|销售经验|门店经验|管理经验)").is_match(s);
        let ambiguous = has(
            main,
            &[
                "或同等",
                "及以下",
                "以内",
                "以下",
                "不超过",
                "不多于",
                "可替代",
                "校内",
                "课程",
                "社团",
                "实践",
                "优先考虑",
                "可以放宽",
            ],
        ) || (optional(main) && !p.prefer)
            || (main.contains("或")
                && !has(
                    s,
                    &[
                        "工作或实习",
                        "实习或工作",
                        "工作经验或实习",
                        "实习经历或工作",
                    ],
                )
                && (years.is_none() || has(s, &["经验或", "经历或", "或具备", "或持有", "或可"])));
        p.gate(
            c,
            kind,
            m.start(),
            personal && specific && !ambiguous,
            fact,
            Reasons {
                exclude: "有最低工作或实习经验要求",
                review: "核实工作或实习经验是否为必需条件",
                preferred: "工作或实习经验优先",
            },
        )
    }
}

fn other(c: &mut Check<'_>, p: &Part<'_>) {
    let s = p.s.as_str();
    if let Some(m)=rx!(r"英语|英文|外语|日语|德语|法语|韩语|粤语|普通话|泰语|俄语|西班牙语|葡萄牙语|cet-?[46]|(?:fluencyin|fluentin|proficientin|native)[a-z]+|english(?:fluency|proficiency)").find(s) {
        let english=rx!(r"(?:英语|英文).{0,12}(?:流利|流畅|无障碍|六级|工作语言|熟练听说)|(?:流利|流畅).{0,6}(?:英语|英文)|cet-?6|fluen(?:cyin|tin)english|nativeenglish").is_match(s);
        let or_language=has(s,&["或","任选","任一","其中一种","其一","之一","均可","/"]);
        if !p.waived(m.as_str()) && !has(s,&["无需英语","英语不限","不要求英语","不限外语"]) && !s.ends_with("语专业"){
            let filtered=c.personal && c.rules.english_support && english && !or_language;
            p.gate(c, "工作语言", m.start(), filtered, if filtered && !p.prefer && !p.uncertain {"当前规则排除英语流利或六级硬性门槛"}else{"个人语言能力未核实"}, Reasons { exclude: "命中英语流利或六级硬性要求排除规则", review: if s.contains("口语") {"需核实口语表达能力及岗位使用场景"}else{"核实语言等级及实际使用要求"}, preferred: "工作语言能力优先" })
        }
    }
    if let Some(m) = rx!(r"长期驻外|常驻海外|长期海外派驻|常驻国外|常驻非洲|长期驻非").find(s)
    {
        if c.personal && !c.rules.overseas && !p.waived(m.as_str()) {
            p.gate(
                c,
                "驻外",
                m.start(),
                true,
                "当前不接受长期驻外",
                Reasons {
                    exclude: "要求长期驻外",
                    review: "核实驻外时长",
                    preferred: "长期驻外为优先条件",
                },
            )
        }
    }
    if let Some(m)=rx!(r"(?:熟练|精通|掌握|具备|能够|独立|熟悉|要求).{0,16}(?:三维软件|建模软件|三维建模|autocad|solidworks|catia|制图|cad|有限元分析|测试标准|加工工艺|硬件测试|独立拆装|erp系统|wms系统|作品集|信息流广告营销|培训授课|投放策略)|拆装维修|独立维修|基础电路|掌握终端指令|电路知识|资格证|驾驶证|驾照|执业资格|职业证书|党员|作品集").find(s){
        if !p.waived(m.as_str()) && !has(s,&["不要求","无需","不限制","不限"]){
            p.gate(c, "实操要求", m.start(), false, "未核实相关技能、证书或身份", Reasons { exclude: "", review: "核实资格证书及实操要求，不能仅凭学历判定符合", preferred: "技能、证书或身份为加分项" })
        }
    }
}
