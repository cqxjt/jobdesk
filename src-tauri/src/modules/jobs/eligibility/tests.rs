use super::*;
use serde_json::json;

fn profile() -> Rules {
    Rules {
        major: "环境工程".into(),
        year: 2026,
        ..Rules::default()
    }
}

fn job(text: &str) -> Value {
    json!({"company":"样例","title":"产品运营","jd":format!(
        "负责收集用户反馈、推动产品迭代。任职要求：本科及以上，{text}。")})
}

#[test]
fn closed_and_open_major_lists_are_different() {
    let r = profile();
    for (s, level) in [
        ("仅招金融学、经济学、统计学专业", "exclude"),
        ("仅限金融、财务管理或会计学专业", "exclude"),
        ("限定计算机、软件工程专业", "exclude"),
        ("不接受环境工程专业", "exclude"),
        ("金融类专业优先，其他专业可投", "eligible"),
        ("计算机专业优先，无需编程", "eligible"),
        ("计算机、自动化等相关专业", "review"),
        ("要求理工科相关专业", "review"),
        ("仅限计算机或环境工程专业", "eligible"),
    ] {
        let q = evaluate_item(&job(&format!("{s}，经验不限")), &r);
        assert_eq!(q.level, level, "{s} {q:?}");
    }
    let listing = job("仅招金融学、经济学、统计学专业，经验不限");
    assert_eq!(evaluate_item(&listing, &Rules::default()).level, "review");
    let mut another = profile();
    another.major = "经济学".into();
    assert!(evaluate_item(&listing, &another).recommend);
}

#[test]
fn code_gates_do_not_leak_across_clauses_or_alternatives() {
    for (s, level) in [
        ("专业不限，必须熟练使用 Python，需参加编程测试", "exclude"),
        ("专业不限且必须会写代码", "exclude"),
        ("不要求编程，但须现场写代码", "review"),
        ("无需编程，必须掌握 Python", "review"),
        ("编程非必须；需通过机考，内容待核", "review"),
        ("可用 AI 辅助原型验证，无需编程", "eligible"),
        ("会 Java 或 Python 优先", "eligible"),
        ("必须会 Java 或 Python", "exclude"),
        ("必须会 Python 或 Excel 任意一种", "review"),
        ("仅配合软件开发团队梳理需求", "eligible"),
        ("必须能独立编写脚本", "exclude"),
        ("需会使用编程助手", "review"),
    ] {
        let q = evaluate_item(&job(&format!("专业不限，经验不限，{s}")), &profile());
        assert_eq!(q.level, level, "{s} {q:?}");
    }
}

#[test]
fn experience_exceptions_apply_only_to_the_matching_path() {
    for (s, level) in [
        ("2 年经验或接受应届毕业生", "eligible"),
        ("至少两年工作经验，应届毕业生可投", "eligible"),
        ("2年经验或项目经历", "review"),
        ("有实习经历，可用项目经验替代", "review"),
        ("接受应届，必须有相关实习经历", "exclude"),
        ("实习经历优先，仍须两年行业经验", "exclude"),
        ("一年以上工作经验，有平台运维经验者优先", "exclude"),
        ("经验不限。必须有三年工作经验", "review"),
        ("0-2 年工作经验", "eligible"),
        ("两年项目经验", "review"),
        ("未列明工作经验要求", "review"),
    ] {
        let q = evaluate_item(&job(&format!("专业不限，{s}")), &profile());
        assert_eq!(q.level, level, "{s} {q:?}");
    }
}

#[test]
fn announcement_limits_and_cohorts_are_not_inferred_from_navigation() {
    let mut row = job("专业不限，经验不限");
    row["batch"] = json!("2027 校招栏目");
    assert_eq!(evaluate_item(&row, &profile()).level, "review");
    row["common_requirements"] = json!("仅限 2027 届");
    let q = evaluate_item(&row, &profile());
    assert_eq!(q.level, "exclude");
    assert!(q.evidence.iter().any(|e| e.field == "common_requirements"
        && e.outcome == "hard"
        && e.text == "仅限 2027 届"
        && e.fact.contains("2026")));
    assert_eq!(
        evaluate_item(&job("2027 年校招栏目未明确限制"), &profile()).level,
        "review"
    );
    assert_eq!(
        evaluate_item(&job("面向2026或2027届，专业不限"), &profile()).level,
        "eligible"
    );
    assert_eq!(
        evaluate_item(&job("仅限在读学生实习"), &profile()).level,
        "exclude"
    );
}

#[test]
fn cohort_status_is_structured_and_independent_of_display_text() {
    for (text, expected) in [
        ("面向 2026 届本科毕业生", "fit"),
        ("校招 2027 届", "watch"),
        ("仅限 2027 届毕业生", "hard"),
        ("2027 届优先", "preferred"),
    ] {
        let q = evaluate_item(&job(text), &profile());
        let outcomes = q
            .evidence
            .iter()
            .filter(|e| e.kind == "届别")
            .map(|e| e.outcome)
            .collect::<Vec<_>>();
        assert_eq!(outcomes, vec![expected], "{text} {q:?}");
    }
}

#[test]
fn candidate_evidence_never_replaces_or_changes_source() {
    let mut row = job("经验不限，专业不限，必须掌握 Python");
    row["notes"] = json!("面经说需要三年工作经验");
    let source = row.clone();
    let q = evaluate_item(&row, &profile());
    assert_eq!(q.level, "exclude");
    assert!(q.complete && !q.recommend);
    for e in &q.evidence {
        assert!(row[e.field].as_str().unwrap().contains(&e.text));
        assert!(!e.text.is_empty() && !e.fact.is_empty() && !e.reason.is_empty());
        assert_ne!(e.field, "notes");
    }
    let changed = Rules {
        no_code: false,
        ..profile()
    };
    assert!(evaluate_item(&row, &changed).hard.is_empty());
    assert_eq!(row, source);
    let j: Job = serde_json::from_value(row.clone()).unwrap();
    assert_eq!(evaluate(&j, &profile()).to_screen(), q.to_screen());
    assert_eq!(screen(&j.title, &j.jd, &profile()).hard, q.hard);
}

#[test]
fn direction_is_a_separate_duties_test() {
    for (work, dir) in [
        ("负责用户增长和产品迭代", "match"),
        ("负责维护边缘机房，分配算力及存储资源，维护网络", "low"),
        ("负责产品销售、陌生客户拜访和销售业绩", "low"),
        ("负责门店拓展与招商", "low"),
        ("负责售前方案和招投标支持", "excluded"),
        ("无需参与售前。负责用户调研和需求分析", "match"),
        ("负责机器人现场交付和用户培训", "related"),
        ("负责传统污水处理设施巡检", "low"),
    ] {
        let row = json!({"title":"产品运营","jd":format!("{work}。本科，专业不限，经验不限")});
        let q = evaluate_item(&row, &profile());
        assert_eq!(q.level, "eligible", "{work} {q:?}");
        assert_eq!(q.direction, dir, "{work} {q:?}");
        assert_eq!(q.recommend, matches!(dir, "match" | "related"), "{work}");
    }
    let q = evaluate_item(
        &json!({"title":"产品运营","jd":"本科，专业不限，经验不限"}),
        &profile(),
    );
    assert_eq!(q.direction, "unknown");
    assert!(!q.complete && !q.recommend);
    let copy = evaluate_item(
        &json!({"title":"产品运营经理","jd":"产品运营经理。专业不限，本科，经验不限"}),
        &profile(),
    );
    assert!(!copy.complete && !copy.recommend);
}

#[test]
fn missing_conflicting_expired_or_exited_evidence_cannot_promote() {
    let row = job("专业不限，接受应届，薪资面议");
    let q = evaluate_item(&row, &profile());
    assert!(q.complete && q.recommend, "{q:?}");
    for (field, data) in [
        ("conflict", json!(true)),
        ("summary_only", json!(true)),
        ("incomplete", json!(true)),
        ("expired", json!(true)),
        ("deadline", json!("2000-01-01")),
        ("decision", json!("reject")),
        ("status", json!("applied")),
        ("status", json!("missing")),
        ("quality", json!({"state":"exited"})),
        ("decision", json!("dismiss")),
        ("complete", json!(false)),
    ] {
        let mut copy = row.clone();
        copy[field] = data;
        let q = evaluate_item(&copy, &profile());
        assert!(!q.recommend, "{field} {q:?}");
        assert!(q.hard.is_empty());
    }
    let mut j: Job = serde_json::from_value(row).unwrap();
    j.archived = true;
    assert!(!evaluate(&j, &profile()).recommend);
}

#[test]
fn separate_gates_and_unknown_alternatives_stay_independent() {
    for (text, expected) in [
        (
            "专业不限，必须有一年以上工作经验，另接受应届生的实习材料",
            "exclude",
        ),
        ("必须有两年工作经验或持有职业资格证", "review"),
        ("计算机专业或具有营销项目经历者可报名", "review"),
        ("仅限金融学、经济学或统计学专业", "exclude"),
        ("熟练掌握 Python、Excel 其中一种", "review"),
        ("必须掌握 Python 或提供等效的实际项目", "review"),
        (
            "专业不限，必须熟练掌握 Python 或 Java 中任意一种",
            "exclude",
        ),
        ("仅限硕士及以上或有两年行业经验", "exclude"),
        ("仅限硕士及以上或具备相关专业证书", "review"),
        ("会编程非必要条件", "eligible"),
        ("要求编程，C++、Python 中至少熟悉一种", "exclude"),
        ("不要求编程经验，但必须参加现场编程测试", "exclude"),
        ("必须有实习经验，正式工作经验不限", "exclude"),
        ("工作经验不限，必须有一次互联网行业实习经历", "exclude"),
        ("年限不限，能够熟练使用办公软件", "eligible"),
        ("仅招2027届毕业生（2026届亦可）", "eligible"),
        ("2027年1月至2027年12月毕业", "review"),
        ("仅限2027届或2028届毕业生", "exclude"),
        ("2026届不得报考", "exclude"),
        ("非计算机专业也可报名", "eligible"),
        ("需熟练掌握 Python（非必需）", "eligible"),
    ] {
        let q = evaluate_item(&job(text), &profile());
        assert_eq!(q.level, expected, "{text} {q:?}");
    }
}

#[test]
fn same_gate_conflicts_are_not_overridden_by_unrelated_gates() {
    let mut item = job("仅限计算机相关专业，经验不限");
    item["common_requirements"] = json!("专业不限");
    let q = evaluate_item(&item, &profile());
    assert_eq!(q.level, "review");
    assert!(q
        .evidence
        .iter()
        .any(|e| e.field == "common_requirements" && e.outcome == "watch"));
    item["common_requirements"] = json!("专业不限。须独立编写代码");
    assert_eq!(evaluate_item(&item, &profile()).level, "exclude");
    item["common_requirements"] = json!("");
    item["conflict"] = json!(true);
    item["quality"] = json!({"fields":{"major":"conflict"}});
    assert_eq!(evaluate_item(&item, &profile()).level, "review");
    item["quality"] = json!({"fields":{"fixed":"conflict"}});
    assert_eq!(evaluate_item(&item, &profile()).level, "exclude");
}

#[test]
fn active_profile_controls_toggles_without_claiming_unverified_skills() {
    let r = Rules {
        no_code: false,
        no_experience: false,
        english_support: false,
        ..profile()
    };
    let row = job("掌握 Python，至少三年工作经验，要求英语口语流利");
    let q = evaluate_item(&row, &r);
    assert_eq!(q.level, "review");
    assert!(!q.recommend && q.hard.is_empty());
    let q = evaluate_item(&row, &profile());
    assert_eq!(q.hard.len(), 3);
    let mut j: Job = serde_json::from_value(job("专业不限，经验不限")).unwrap();
    j.salary = 1000;
    j.city = "其他".into();
    assert!(
        evaluate(
            &j,
            &Rules {
                floor: 5000,
                cities: "甲市".into(),
                ..r
            }
        )
        .recommend
    );
}

#[test]
fn named_discipline_and_degree_are_separate_conditions() {
    for (s, expected) in [
        ("任职要求：\n1、法学本科及以上学历，英语较好", "hard"),
        ("要求全日制金融学专业本科及以上学历，持证者优先", "hard"),
        ("经济学、财务管理或会计学本科以上学历", "hard"),
        ("医学学士学位", "hard"),
        ("环境工程本科及以上学历", "fit"),
        ("法学或环境工程专业本科及以上学历", "fit"),
        ("法学本科或环境工程本科", "fit"),
        ("法学本科优先，其他专业也可报名", "preferred"),
        ("专业不限，法学本科及以上学历优先", "preferred"),
        ("不要求法学本科学历", "fit"),
        ("不接受环境工程本科毕业生", "hard"),
        (
            "任职条件：\n法学本科及以上学历。\n工作经验不限，英语较好者优先",
            "hard",
        ),
        ("法学本科及以上学历或有相关执业资格", "watch"),
        ("法学本科，或持有相关证书", "watch"),
        ("法学本科及以上学历\n或具备相关工作经验", "watch"),
        ("法学等相关专业本科及以上学历", "watch"),
    ] {
        let row = json!({"title":"业务助理","jd":s});
        let q = evaluate_item(&row, &profile());
        assert!(
            q.evidence
                .iter()
                .any(|e| e.kind == "专业" && e.outcome == expected && s.contains(e.text.as_str())),
            "{s} {q:?}"
        );
        assert_eq!(q.level == "exclude", expected == "hard", "{s} {q:?}");
        assert!(!q.hard.iter().any(|r| r.contains("学历")), "{s}");
    }
}

#[test]
fn degree_alone_and_unverified_major_never_imply_a_mismatch() {
    for text in [
        "学历要求：普通高等学校全日制大学本科及以上学历",
        "大学本科及以上学历，专业不限",
        "本科学历，法学知识优先",
        "负责法学本科生课程运营。应聘者学历不限",
        "专业不限。法学本科者优先考虑",
        "未明确是否要求法学本科及以上学历",
        "法学本科非必需条件",
        "优先条件：\n法学本科及以上学历",
        "负责审核法学本科生提交的文档",
    ] {
        assert!(
            screen("业务专员", text, &profile()).hard.is_empty(),
            "{text}"
        );
    }
    let row = json!({"title":"法务","jd":"任职要求：法学本科及以上学历"});
    let r = evaluate_item(&row, &Rules::default());
    assert_eq!(r.level, "review");
    assert!(r.hard.is_empty());
    let r = evaluate_item(&row, &profile());
    assert!(r
        .evidence
        .iter()
        .any(|e| e.kind == "学历" && e.outcome == "fit"));
    assert!(r
        .evidence
        .iter()
        .any(|e| e.kind == "专业" && e.outcome == "hard"));
}

#[test]
fn industry_preference_only_modifies_the_parenthesis() {
    for s in [
        "工作年限不限。具备零售经验（餐饮/珠宝 行业优先）",
        "需有门店销售经验(服装行业优先)",
        "须具备用户运营经验（互联网行业优先）",
    ] {
        let q = evaluate_item(&job(s), &profile());
        assert_eq!(q.level, "review", "{q:?}");
        assert!(
            q.evidence.iter().any(|e| e.kind == "工作经验"
                && e.outcome == "watch"
                && e.reason.contains("明确要求")
                && e.fact.contains("非正式")
                && e.text.contains("经验")),
            "{q:?}"
        );
        assert!(
            q.evidence.iter().any(|e| e.outcome == "preferred"
                && e.text.contains("行业优先")
                && !e.text.contains("具备")),
            "{q:?}"
        );
        assert!(!q.recommend && q.hard.is_empty());
    }
    for (text, expected) in [
        ("具备零售经验优先", "eligible"),
        ("有零售经验者优先（餐饮行业优先）", "eligible"),
        ("必须具备两年工作经验（餐饮行业优先）", "exclude"),
        ("需有门店实习经历（服饰行业优先）", "exclude"),
        ("必须具备零售工作经验（汽车行业优先）", "exclude"),
        ("必须具备零售工作经验，汽车行业优先", "exclude"),
        (
            "工作年限不限。必须具备零售工作经验（汽车行业优先）",
            "exclude",
        ),
        (
            "工作年限不限。必须具备零售工作经验，汽车行业优先",
            "exclude",
        ),
        ("工作年限不限，必须有两年工作经验（餐饮行业优先）", "review"),
        ("不要求工作经验（零售行业优先）", "eligible"),
    ] {
        assert_eq!(
            evaluate_item(&job(text), &profile()).level,
            expected,
            "{text}"
        );
    }
}

#[test]
fn oral_expression_is_not_an_inferred_language_mismatch() {
    let row = job("中英文口语表达标准流畅");
    {
        let q = evaluate_item(
            &row,
            &Rules {
                english_support: false,
                ..profile()
            },
        );
        assert_eq!(q.level, "review");
        assert!(q.evidence.iter().any(|e| e.kind == "工作语言"
            && e.outcome == "watch"
            && e.fact.contains("未核实")
            && e.reason.contains("口语")
            && e.text.contains("标准流畅")));
        assert!(q.hard.is_empty() && !q.recommend);
    }
    assert_eq!(
        evaluate_item(&job("中英文口语表达流畅者优先"), &profile()).level,
        "eligible"
    );
    assert_eq!(
        evaluate_item(&job("要求英语六级"), &profile()).level,
        "exclude"
    );
}

#[test]
fn english_degree_hard_gate_is_distinct_from_skill_alternatives() {
    for (jd, status) in [
        (
            "Bachelor's degree in Computer Science or related fields is required.",
            "hard",
        ),
        (
            "A degree in Computer Science or a related field is mandatory.",
            "hard",
        ),
        (
            "A Bachelor's degree in Computer Science is preferred.",
            "preferred",
        ),
        ("A degree in computer science is not required.", "fit"),
        (
            "A degree in computer science or equivalent practical experience is required.",
            "watch",
        ),
        (
            "Bachelor’s degree in Computer Science or Economics is required.",
            "watch",
        ),
        (
            "Bachelors degree in computer science, or an equivalent qualification, is required.",
            "watch",
        ),
        (
            "Graduate or senior undergraduate students in Computer Science or related fields.",
            "watch",
        ),
    ] {
        let q = evaluate_item(&json!({"title":"Researcher","jd":jd}), &profile());
        assert!(
            q.evidence
                .iter()
                .any(|e| e.kind == "专业" && e.outcome == status),
            "{jd} {q:?}"
        );
        assert_eq!(q.level == "exclude", status == "hard", "{jd} {q:?}");
    }
    let row = json!({"title":"Researcher","jd":"Strong coding and engineering skills, or a solid theoretical foundation."});
    let q = evaluate_item(&row, &profile());
    assert_eq!(q.level, "review");
    assert!(q
        .evidence
        .iter()
        .any(|e| e.kind == "编程" && e.outcome == "watch" && e.text.contains("theoretical")));
    let row = json!({"title":"Researcher","jd":"Bachelor's degree in Computer Science or related fields is required."});
    assert_eq!(
        evaluate_item(
            &row,
            &Rules {
                no_code: false,
                ..profile()
            }
        )
        .level,
        "review"
    );
    assert_eq!(
        evaluate_item(
            &row,
            &Rules {
                major: "计算机科学与技术".into(),
                ..profile()
            }
        )
        .level,
        "eligible"
    );
}

#[test]
fn oral_equivalents_are_governed_by_the_active_filter() {
    for wording in ["流畅", "流利"] {
        let row = job(&format!("中英文口语表达标准{wording}"));
        let q = evaluate_item(&row, &profile());
        assert!(q.evidence.iter().any(|e| e.kind == "工作语言"
            && e.outcome == "hard"
            && e.fact.contains("排除")
            && e.text.contains(wording)));
        assert_eq!(public_preview(&row).level, "review");
        assert_eq!(
            evaluate_item(
                &row,
                &Rules {
                    english_support: false,
                    ..profile()
                }
            )
            .level,
            "review"
        );
    }
}

fn conflicting_tenure(first: &str, second: &str) -> Value {
    json!({
        "title":"产品运营","company":"样例科技",
        "jd":format!("{first}\n岗位职责：跟进用户反馈，优化产品体验。\n任职要求：本科，专业不限。\n{second}"),
        "conflict":true, "incomplete":true,
        "quality":{"sourceCount":1,"fields":{"experience":"conflict"},
        "evidence":[
            {"field":"experience","level":"notice","scope":"job","status":"extracted","quote":first},
            {"field":"experience","level":"notice","scope":"job","status":"extracted","quote":second}
        ]}
    })
}

#[test]
fn all_reported_work_minima_exclude_zero_even_if_the_numbers_conflict() {
    let rules = profile();
    for (first, second) in [
        ("工作年限：3 年", "具备相关经验 2 年以上"),
        ("经验要求：3年", "2. 相关工作经验至少两年"),
        ("至少三年工作经验", "须有两年及以上行业工作经验"),
        ("工作经验：五年", "任职要求：互联网产品相关经验 2 年以上"),
    ] {
        let mut row = conflicting_tenure(first, second);
        let direct = screen("产品运营", row["jd"].as_str().unwrap(), &rules);
        let q = evaluate_item(&row, &rules);
        assert_eq!(direct.level, "exclude", "{first} / {second}");
        assert_eq!(q.level, "exclude", "{first} / {second} {q:?}");
        assert!(!q.recommend && q.watch.iter().any(|s| s.contains("冲突")));
        for quote in [first, second] {
            assert!(
                q.evidence.iter().any(|e| e.kind == "工作年限"
                    && e.outcome == "hard"
                    && e.text == quote
                    && e.fact.contains("无正式")),
                "{quote} {q:?}"
            );
        }
        row["quality"]["evidence"][0]["quote"] = json!("工作经验不限");
        assert_eq!(evaluate_item(&row, &rules).level, "review");
    }
}

#[test]
fn disputed_experience_needs_unambiguous_comparable_minima() {
    for text in [
        "工作经验不限",
        "相关经验 2 年以上优先",
        "接受应届生",
        "相关经验 2 年以上或可用项目经历替代",
        "要求两年实习经历",
        "有两年项目经验",
        "无需两年工作经验",
        "工作经验 0-2 年",
        "相关经验两年以内",
        "毕业两年以上",
        "相关经验未说明",
        "仅需两年社会实践经验",
        "相关经验 2 年以上，或接受应届生",
        "需工作满2年（优秀者可放宽）",
        "两年工作经验\n另可用校园项目替代",
        "具备零售经验",
        "工作经验两年以下",
    ] {
        let row = conflicting_tenure("工作年限：3年", text);
        let q = evaluate_item(&row, &profile());
        assert!(
            q.hard.is_empty() && q.level == "review" && !q.recommend,
            "{text} {q:?}"
        );
    }
    let mut row = conflicting_tenure("工作年限：3年", "至少两年工作经验");
    assert_eq!(
        evaluate_item(
            &row,
            &Rules {
                no_experience: false,
                ..profile()
            }
        )
        .level,
        "review"
    );
    assert_eq!(public_preview(&row).level, "review");
    for field in ["scope", "requirements", "jd", "title", "company", "batch"] {
        row["quality"]["fields"][field] = json!("conflict");
        assert_eq!(evaluate_item(&row, &profile()).level, "review", "{field}");
        row["quality"]["fields"][field] = json!("extracted");
    }
    row["quality"]["sourceCount"] = json!(2);
    assert_eq!(evaluate_item(&row, &profile()).level, "review");
    row["quality"]["sourceCount"] = json!(1);
    row["quality"]["evidence"][1]["scope"] = json!("common");
    assert_eq!(evaluate_item(&row, &profile()).level, "review");
}

#[test]
fn notice_field_quotes_do_not_override_the_jd_or_other_conflicts() {
    let mut row = conflicting_tenure("工作经验要求：3 年", "经验：含产品运营相关经验 2 年以上");
    row["quality"]["evidence"] = json!([
        {"field":"experience","quote":"工作经验要求：3 年","status":"extracted"},
        {"field":"experience","level":"notice","scope":"job","status":"extracted","quote":"3 年"},
        {"field":"experience","level":"notice","scope":"job","status":"extracted","quote":"含产品运营相关经验 2 年以上"}
    ]);
    let q = evaluate_item(&row, &profile());
    assert_eq!(q.level, "exclude", "{q:?}");
    assert_eq!(
        q.evidence
            .iter()
            .filter(|e| e.kind == "工作年限" && e.outcome == "hard")
            .count(),
        2
    );
    let jd = row["jd"].as_str().unwrap().to_owned();
    for extra in [
        "工作经验不限",
        "相关经验可用实习替代",
        "经验要求：三年优先",
        "两年社团经验也可",
        "或无经验可申请",
    ] {
        row["jd"] = json!(format!("{jd}\n{extra}"));
        assert_eq!(evaluate_item(&row, &profile()).level, "review", "{extra}");
    }
    row["jd"] = json!(format!("{jd}\n仅招会计学专业"));
    row["quality"]["fields"]["major"] = json!("conflict");
    let q = evaluate_item(&row, &profile());
    assert_eq!(q.level, "exclude");
    assert!(q
        .evidence
        .iter()
        .any(|e| e.kind == "专业" && e.outcome == "watch"));
    assert!(q
        .evidence
        .iter()
        .all(|e| e.outcome != "hard" || e.kind == "工作年限"));
}

fn notice_with_column_issue() -> Value {
    let first = "工作经验：3 年";
    let second =
        "工作经验：有2年以上客服/电商/物流相关工作经验；具备用户回访或运营相关经验，希望长期发展";
    let mut row = conflicting_tenure(first, second);
    row["quality"]["fields"]["scope"] = json!("conflict");
    row["source"] = json!("https://example.org/vacancy");
    let evidence = json!([
        {"field":"experience","level":"notice","scope":"job","status":"extracted","row":3,"source":row["source"],"version":"test","text":"3 年"},
        {"field":"experience","level":"notice","scope":"job","status":"extracted","row":6,"source":row["source"],"version":"test","text":second.trim_start_matches("工作经验：")},
        {"field":"other","scope":"job","status":"extracted","row":4,"text":"办公地址：甲地"}
    ]);
    row["notice"] = json!({"company":row["company"],"title":row["title"],"jd":row["jd"],"edited_jd":row["jd"],
        "fields":row["quality"]["fields"],"evidence":evidence,
        "reasons":["未识别栏目，需核对原文适用范围","同一字段出现多次，需核对原文"]});
    for (e, raw) in row["quality"]["evidence"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .zip(evidence.as_array().unwrap())
    {
        e["quote"] = raw["text"].clone();
        e["row"] = raw["row"].clone();
    }
    row
}

#[test]
fn unrelated_column_warning_does_not_erase_attributed_same_job_evidence() {
    let mut row = notice_with_column_issue();
    let direct = screen("产品运营", row["jd"].as_str().unwrap(), &profile());
    assert_eq!(direct.level, "exclude");
    for stored in [false, true] {
        if stored {
            let notice = row["notice"].take();
            row["_proof"] = json!({"notice":notice});
        }
        let q = evaluate_item(&row, &profile());
        assert_eq!(q.level, direct.level, "{q:?}");
        assert!(q.watch.iter().any(|s| s.contains("冲突")));
        assert_eq!(
            q.evidence
                .iter()
                .filter(|e| e.kind == "工作年限" && e.outcome == "hard")
                .count(),
            2
        );
        assert!(!q.recommend);
    }
}

#[test]
fn a_real_notice_scope_conflict_blocks_inference() {
    for (path, value) in [
        ("/notice/edited_jd", json!("改写的岗位要求")),
        ("/notice/title", json!("另一个岗位")),
        ("/notice/reasons/0", json!("存在未分配文字，请核对段落边界")),
        ("/notice/evidence/1/scope", json!("common")),
        ("/notice/evidence/1/row", json!(3)),
        (
            "/notice/evidence/1/source",
            json!("https://example.org/other"),
        ),
        ("/notice/evidence/1/version", json!("different")),
        ("/notice/evidence/0/text", json!("2年实习经历")),
        ("/notice/evidence/2/text", json!("工作年限：不限")),
        ("/quality/evidence/1/scope", json!("common")),
        ("/quality/sourceCount", json!(2)),
    ] {
        let mut row = notice_with_column_issue();
        *row.pointer_mut(path).unwrap() = value;
        let q = evaluate_item(&row, &profile());
        assert!(q.hard.is_empty() && q.level == "review", "{path} {q:?}");
    }
}

#[test]
fn experience_in_duties_or_independent_skill_bonuses_does_not_waive_work_years() {
    let mut row = notice_with_column_issue();
    let notice = row["notice"].clone();
    for (other, reject) in [
        (
            "负责实施运营改版，将团队的项目经验沉淀为培训手册，推进改进",
            true,
        ),
        (
            "整理运营数据；有语音菜单设计、客服工具改造专项经验者加分",
            true,
        ),
        ("团队复盘：总结产品试点经验并编制操作指南", true),
        ("具备三年项目经验并将经验沉淀为手册", false),
        ("有客服专项经验者加分，或可用项目经验代替年限要求", false),
        ("同类项目经验优先，工作经验不作要求", false),
        ("两年工作经验优先", false),
        ("有运营能力者可用校园项目经验替代工作经验", false),
        ("实习经历可抵工作年限", false),
        ("实际经验要求待核", false),
    ] {
        row["notice"] = notice.clone();
        let jd = format!("{}\n{other}", notice["jd"].as_str().unwrap());
        row["jd"] = json!(jd);
        row["notice"]["jd"] = json!(jd);
        row["notice"]["edited_jd"] = json!(jd);
        row["notice"]["evidence"][2] = json!({"field":"other","row":7,"text":other,"source":row["source"],"scope":"job","version":"test","status":"extracted"});
        let q = evaluate_item(&row, &profile());
        assert_eq!(q.level == "exclude", reject, "{other} {q:?}");
        if reject {
            assert!(!q
                .evidence
                .iter()
                .any(|e| e.kind == "项目经历" && other.contains(&e.text)));
            if other.contains("加分") {
                assert!(q
                    .evidence
                    .iter()
                    .any(|e| e.outcome == "preferred" && e.text.contains("加分")))
            }
            row["notice"]["evidence"][2]["scope"] = json!("common");
            assert_eq!(evaluate_item(&row, &profile()).level, "review");
        }
    }
}
