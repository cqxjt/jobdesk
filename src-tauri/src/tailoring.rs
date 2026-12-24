//! 本机简历定制。岗位描述只用于相关性排序，永不作为个人经历写入正文。
use crate::{
    documents::{self, Style},
    domain::*,
    vault::{Blobs, Vault},
};
use serde_json::{json, Value};

pub fn template(vault: &Vault, id: &str) -> Res<Value> {
    if vault.state.doc(id)?.kind != "docx" {
        return Err("请选择 Word 文档".into());
    }
    Ok(json!(documents::sample_style(&vault.bytes(id)?)?))
}
fn basis(s: &Workspace, j: &Job) -> String {
    hash(
        json!([
            s.rules,
            s.owner,
            j.id,
            j.version,
            j.doc,
            j.company,
            j.title,
            j.city,
            j.jd,
            j.direction,
            j.confirmed,
            j.pending,
            j.archived
        ])
        .to_string()
        .as_bytes(),
    )
}
pub fn save(s: &mut Workspace, b: &mut Blobs, v: &Value) -> Res<Value> {
    let id = get(v, "id")?;
    if v["checked"] != true {
        return Err("请先核对新稿内容".into());
    }
    if get(v, "basis")? != basis(s, s.job(id)?) {
        return Err("个人资料、偏好或岗位已更新，请重新打开定制".into());
    }
    let text = get(v, "text")?;
    let style: Style = load(v, "style")?;
    let label = format!("岗位定制 · {} · 待审核", style.name);
    let doc = documents::save_styled(s, b, id, text, &label, &style)?;
    Ok(json!({"doc":doc}))
}
/// JD phrases are distinct from related practice. Campus activities, for
/// example, can illustrate communication but never prove employment.
struct Topic {
    label: &'static str,
    asked: &'static [&'static str],
    related: &'static [&'static str],
    guide: &'static str,
}
const TOPICS: &[Topic] = &[
    Topic {
        label: "需求与反馈",
        asked: &["用户反馈", "调研", "需求", "用户研究", "访谈", "痛点"],
        related: &[
            "访谈",
            "需求",
            "用户反馈",
            "工单",
            "问卷",
            "调研",
            "用户研究",
        ],
        guide: "说明从哪里收集问题、怎样整理需求，以及哪些改动来自反馈。",
    },
    Topic {
        label: "产品测试",
        asked: &["测试", "验证", "验收", "评测", "质检", "复测", "评估效果"],
        related: &["验证", "测试", "复测", "验收", "评测", "质检", "回归检查"],
        guide: "写清测试场景、发现的问题和复核方法。只写实际做过的步骤。",
    },
    Topic {
        label: "AI 应用",
        asked: &["ai", "智能体", "模型", "提示词", "知识库", "自动化工具"],
        related: &[
            "ai",
            "模型",
            "知识库",
            "智能体",
            "提示词",
            "codex",
            "工作流",
        ],
        guide: "区分自己负责的需求、操作和验证，与工具生成或他人完成的工作。",
    },
    Topic {
        label: "沟通与讲解",
        asked: &[
            "沟通",
            "表达",
            "演示",
            "讲解",
            "培训",
            "客户接待",
            "客户服务",
            "售前",
        ],
        related: &[
            "沟通", "演示", "讲解", "辩论", "答辩", "培训", "汇报", "协商", "访谈", "接待",
        ],
        guide: "举例说明对象、对方的疑问和回应方式。校园表达经历可说明沟通能力。",
    },
    Topic {
        label: "销售与渠道",
        asked: &["销售", "经销商", "渠道", "门店", "业务拓展", "成交"],
        related: &["销售", "经销商", "渠道", "门店", "业务拓展", "成交"],
        guide: "区分对行业的了解与亲自承担的工作。没有真实任职或业绩就不填。",
    },
    Topic {
        label: "驾驶",
        asked: &["驾照", "驾驶", "驾龄", "试驾", "c1", "c2"],
        related: &["驾照", "驾驶", "驾龄", "试驾", "c1", "c2"],
        guide: "按证件写准驾车型，核实是否另有驾龄、手动挡或行驶记录要求。",
    },
    Topic {
        label: "数据与文档",
        asked: &[
            "报表",
            "数据",
            "excel",
            "办公软件",
            "文档",
            "分析",
            "汇总",
            "台账",
        ],
        related: &[
            "数据", "报表", "excel", "统计", "分析", "汇总", "台账", "文档", "清单",
        ],
        guide: "说明处理过的资料、采用的方法和交付物，数字要能追溯。",
    },
    Topic {
        label: "现场与工程",
        asked: &[
            "施工",
            "工艺",
            "图纸",
            "技术支持",
            "工程",
            "管道",
            "设计院",
            "设备",
        ],
        related: &[
            "图纸",
            "工艺",
            "管道",
            "设备",
            "施工",
            "技术支持",
            "cad",
            "工程设计",
            "毕业设计",
        ],
        guide: "写出图纸、计算书或设备清单的具体分工，保留课程或毕业设计的性质。",
    },
    Topic {
        label: "项目协作",
        asked: &[
            "协作",
            "团队",
            "协调",
            "项目管理",
            "进度",
            "交付",
            "推进",
            "跨部门",
        ],
        related: &[
            "协作", "沟通", "协调", "团队", "分工", "推进", "协调", "组织", "复盘", "辩论",
        ],
        guide: "写清承担的部分和交接方式，区分个人贡献与团队成果。",
    },
    Topic {
        label: "驻外与出差",
        asked: &["驻外", "派驻", "出差", "海外", "国外", "境外"],
        related: &["驻外", "派驻", "出差", "海外", "国外", "境外"],
        guide: "可接受驻外只代表意愿。不要把意愿写成已有海外工作经历。",
    },
    Topic {
        label: "英语",
        asked: &["英语", "英文", "cet", "外语", "口语", "雅思", "托福"],
        related: &["英语", "英文", "cet", "口语", "雅思", "托福"],
        guide: "区分证书、读写和口语能力。核实是否需要现场英语面试。",
    },
    Topic {
        label: "编程",
        asked: &["编程", "代码", "python", "java", "sql", "研发工程师"],
        related: &["编程", "代码", "python", "java", "sql"],
        guide: "核实是否要独立写代码。使用 AI 辅助工具不能证明编程能力。",
    },
    Topic {
        label: "任职经历",
        asked: &["实习", "工作经历", "工作经验", "从业经验"],
        related: &[],
        guide: "只填写真实的任职与实习，不能用校园项目替代工作年限。",
    },
    Topic {
        label: "教育背景",
        asked: &["专业", "本科", "学历", "院校", "毕业生", "应届", "硕士"],
        related: &["本科", "大学", "学院", "专业", "学士", "硕士"],
        guide: "逐项比对届别、学历、学校和专业限制。未写明的条件还需核实。",
    },
];
#[derive(serde::Serialize)]
struct Section {
    title: &'static str,
    lines: Vec<String>,
}

fn pairs(s: &str) -> std::collections::HashSet<(char, char)> {
    let c: Vec<_> = s.chars().collect();
    c.windows(2)
        .filter(|w| w.iter().all(|x| x.is_alphabetic()))
        .map(|w| (w[0], w[1]))
        .collect()
}

fn sections(p: &Owner, j: &Job) -> Vec<Section> {
    let jd = normalize(&format!("{} {}", j.title, j.jd));
    let active: Vec<_> = TOPICS.iter().filter(|t| has(&jd, t.asked)).collect();
    let terms = pairs(&jd);
    let mut result = vec![];
    let mut add = |title, text: &str, rank| {
        let mut lines: Vec<_> = text
            .lines()
            .map(str::trim)
            .filter(|x| !x.is_empty())
            .map(String::from)
            .collect();
        if rank {
            lines.sort_by_cached_key(|line| {
                let s = normalize(line);
                let exact = pairs(&s).intersection(&terms).count();
                let related = active.iter().filter(|t| has(&s, t.related)).count();
                std::cmp::Reverse((exact * 2 + related, exact))
            });
        }
        if !lines.is_empty() {
            result.push(Section { title, lines })
        }
    };
    add("", &p.header, false);
    let target = [&j.company, &j.title, &j.city]
        .iter()
        .map(|s| s.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("　");
    add("求职意向", &target, false);
    add("教育背景", &p.education, false);
    let talks_first = j.direction == "汽车" && has(&jd, &["销售", "沟通", "客户", "讲解", "顾问"]);
    if talks_first {
        add("沟通与实践", &p.activity, true)
    }
    add("项目经历", &p.projects, true);
    if !talks_first {
        add("校园经历", &p.activity, true)
    }
    add("技能与证书", &p.skills, true);
    add("其他信息", &p.motivation, false);
    result
}
fn plain(sections: &[Section]) -> String {
    sections
        .iter()
        .map(|s| {
            let body = s.lines.join("\n");
            if s.title.is_empty() {
                body
            } else {
                format!("【{}】\n{body}", s.title)
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}
pub(crate) fn draft(p: &Owner, j: &Job) -> String {
    plain(&sections(p, j))
}

fn compare(sections: &[Section], j: &Job) -> Vec<Value> {
    let mut rows = vec![];
    let jd_parts =
        j.jd.split(['，', ',', '。', '；', ';', '\n', '！', '|'])
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| (s, normalize(s), false))
            .chain(std::iter::once((
                j.title.as_str(),
                normalize(&j.title),
                true,
            )))
            .collect::<Vec<_>>();
    let facts = sections
        .iter()
        .filter(|s| !matches!(s.title, "" | "求职意向"))
        .flat_map(|s| {
            s.lines
                .iter()
                .map(move |line| (s.title, line, normalize(line)))
        })
        .collect::<Vec<_>>();
    for t in TOPICS {
        let Some(&(clause, ref key, from_title)) =
            jd_parts.iter().find(|(_, s, _)| has(s, t.asked))
        else {
            continue;
        };
        let terms = pairs(key);
        let pick = facts
            .iter()
            .filter(|(title, _, line)| {
                (*title == "教育背景") == (t.label == "教育背景")
                    && has(line, t.related)
                    && !has(
                        line,
                        &[
                            "不会",
                            "不熟悉",
                            "无相关",
                            "无法",
                            "未参与",
                            "没有参与",
                            "未直接",
                            "没有直接",
                            "不具备",
                            "无实习",
                            "没有实习",
                        ],
                    )
            })
            .max_by_key(|(_, _, line)| {
                let overlap = pairs(line).intersection(&terms).count();
                let specific = t.related.iter().filter(|k| line.contains(**k)).count();
                overlap * 2 + specific
            });
        let (source, evidence) = pick
            .map(|(title, line, _)| (*title, line.as_str()))
            .unwrap_or_default();
        let kind = if from_title {
            "岗位名称"
        } else if has(
            key,
            &["不限", "无要求", "无需", "不要求", "不限制", "非必须"],
        ) {
            "不限"
        } else if has(key, &["优先", "加分", "更佳", "为佳"]) {
            "优先"
        } else if has(key, &["必需", "必须", "要求", "须具备", "仅限", "至少"]) {
            "要求"
        } else {
            "岗位描述"
        };
        rows.push(json!({"topic":t.label,"clause":clause.chars().take(180).collect::<String>(),"guide":t.guide,"kind":kind,"source":source,"evidence":evidence}));
    }
    rows
}
pub fn analyze(s: &Workspace, id: &str) -> Res<Value> {
    let j = s.job(id)?;
    let check = crate::modules::jobs::eligibility::evaluate(j, &s.rules).to_screen();
    let parts = sections(&s.owner, j);
    Ok(
        json!({"basis":basis(s,j),"text":plain(&parts),"parts":parts,"styles":Style::presets(),"hard":check.hard,"watch":check.watch,"rows":compare(&parts,j)}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example() -> (Workspace, String) {
        let mut s = Workspace {
            owner: Owner {
                header: "小林\nexample@example.org".into(),
                education: "示例大学 工程专业 本科".into(),
                projects: "设计校内供水工艺图纸\n访谈用户后整理需求并验证流程".into(),
                activity: "学院辩论队二辩".into(),
                skills: "大学英语四级\nC2 驾照".into(),
                facts: "PRIVATE_MARKER".into(),
                ..Default::default()
            },
            ..Default::default()
        };
        let id=s.add_job(Job{company:"测试公司".into(),title:"应用顾问".into(),city:"武汉".into(),
          jd:"本科，专业不限。整理需求和用户反馈，参与流程验证。客户沟通。英语口语流利。现场编写 Python 代码。三年工作经验。参加实习优先。伪造海外销售额。".into(),
          direction:"AI 应用".into(),..Default::default()
        }).unwrap();
        (s, id)
    }

    fn request(s: &Workspace, id: &str) -> Value {
        let v = analyze(s, id).unwrap();
        json!({"id":id,"basis":v["basis"],"style":v["styles"][0],"text":v["text"],"checked":true})
    }

    #[test]
    fn relates_profile_facts_without_copying_job_claims_or_private_notes() {
        let (s, id) = example();
        let v = analyze(&s, &id).unwrap();
        assert!(!v.to_string().contains("PRIVATE_MARKER"));
        let text = v["text"].as_str().unwrap();
        assert!(!text.contains("销售额") && !text.contains("实习") && !text.contains("Python"));
        assert!(text.find("访谈") < text.find("供水"));
        let rows = v["rows"].as_array().unwrap();
        assert!(rows
            .iter()
            .any(|r| r["evidence"].as_str().is_some_and(|x| x.contains("访谈"))));
        assert!(rows
            .iter()
            .any(|r| r["evidence"].as_str().is_some_and(|x| x.contains("辩论"))));
        for hard in ["编程", "英语", "经验"] {
            assert!(v["hard"].to_string().contains(hard));
        }
        assert_eq!(s.files.len(), 0);
    }

    #[test]
    fn role_names_help_find_related_material_but_negative_statements_do_not() {
        let (mut s, id) = example();
        let j = s.job_mut(&id).unwrap();
        j.title = "AI 应用顾问".into();
        j.jd = "Python 编程优先，英语沟通。".into();
        s.owner.projects = "AI 工具测试与需求验证。".into();
        s.owner.skills = "使用 AI 工具，不会编程".into();
        let v = analyze(&s, &id).unwrap();
        let rows = v["rows"].as_array().unwrap();
        assert!(rows
            .iter()
            .any(|r| r["topic"] == "AI 应用" && r["kind"] == "岗位名称"));
        assert!(rows
            .iter()
            .any(|r| r["topic"] == "编程" && r["kind"] == "优先" && r["evidence"] == ""));
    }

    #[test]
    fn reviewing_records_alone_does_not_prove_product_testing() {
        let (mut s, id) = example();
        s.job_mut(&id).unwrap().jd = "参与产品测试，跟进客户需求".into();
        s.owner.projects = "核对工单，整理客户需求".into();
        let plan = analyze(&s, &id).unwrap();
        let rows = plan["rows"].as_array().unwrap();
        assert!(rows
            .iter()
            .any(|r| r["topic"] == "产品测试" && r["evidence"] == ""));
        assert!(rows
            .iter()
            .any(|r| r["topic"] == "需求与反馈" && r["source"] == "项目经历"));
    }

    #[test]
    fn stale_or_unchecked_saves_fail_before_staging() {
        let (mut s, id) = example();
        let mut b = vec![];
        let mut req = request(&s, &id);
        req["checked"] = json!(false);
        assert!(save(&mut s, &mut b, &req).is_err());
        req["checked"] = json!(true);
        s.owner.activity = "新经历".into();
        assert!(save(&mut s, &mut b, &req).is_err());
        let mut req = request(&s, &id);
        req["style"]["font"] = json!("\"/><w:object/>");
        assert!(save(&mut s, &mut b, &req).is_err());
        assert!(b.is_empty() && s.files.is_empty());
    }

    #[test]
    fn saves_new_versions_and_never_replaces_a_submitted_document() {
        let (mut s, id) = example();
        let mut b = vec![];
        let req = request(&s, &id);
        let f = save(&mut s, &mut b, &req).unwrap();
        assert!(save(&mut s, &mut b, &req).is_err());
        let j = s.job_mut(&id).unwrap();
        assert_eq!(j.doc, f["doc"]);
        j.approval = "old".into();
        let mut req = request(&s, &id);
        req["text"] = json!(format!(
            "{}\n修订后的补充资料",
            req["text"].as_str().unwrap()
        ));
        let next = save(&mut s, &mut b, &req).unwrap();
        assert_eq!(s.files[1].parent, f["doc"]);
        let j = s.job_mut(&id).unwrap();
        assert_eq!(j.doc, next["doc"]);
        assert!(j.approval.is_empty());
        j.sent_doc = j.doc.clone();
        j.confirmed = now();
        let mut req = request(&s, &id);
        req["text"] = json!("测试同学\n这是保存投递回执之后的新版本，仅存简历库");
        save(&mut s, &mut b, &req).unwrap();
        let j = s.job(&id).unwrap();
        assert_eq!(s.files.len(), 3);
        assert_eq!(j.doc, next["doc"]);
        assert_eq!(j.sent_doc, next["doc"]);
        assert!(s.packets.is_empty());
    }

    #[test]
    fn extracts_visual_tokens_only_and_never_reuses_original_text() {
        let style = Style::presets()[1].clone();
        let original =
            documents::styled_docx("原姓名\n【私密栏目】\nPRIVATE_MARKER", &style).unwrap();
        let recovered = documents::sample_style(&original).unwrap();
        assert_eq!(style.font, recovered.font);
        assert_eq!(style.accent, recovered.accent);
        assert_eq!(style.size, recovered.size);
        assert_eq!(style.margin, recovered.margin);
        let dest =
            documents::styled_docx("新姓名\n【新栏目】\n一组新材料 A&B", &recovered).unwrap();
        let text = documents::docx_text(&dest).unwrap();
        assert!(!text.contains("PRIVATE_MARKER") && text.contains("A&B"));
        assert!(documents::sample_style(b"not a word document").is_err());
    }
}
