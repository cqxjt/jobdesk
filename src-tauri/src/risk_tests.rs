use super::*;

fn sample(text: &str) -> (Workspace, String) {
    let mut s = Workspace::default();
    let id = s
        .add_job(Job {
            company: "测试智造".into(),
            title: "售前顾问".into(),
            city: "重庆".into(),
            source: "https://jobs.example.org/jobs/101".into(),
            source_kind: "公司官网".into(),
            jd: text.into(),
            ..Default::default()
        })
        .unwrap();
    (s, id)
}
fn checked(s: &mut Workspace, id: &str) {
    let j = s.job_mut(id).unwrap();
    j.source_ok = true;
    j.qualification_ok = true;
    j.doc = "mock".into();
    s.files.push(Document {
        id: "mock".into(),
        ..Default::default()
    });
}
fn add(s: &mut Workspace, id: &str, src: &str, text: &str) {
    crate::research::suggest(
        s,
        &json!({"job":id,"url":src,"topic":"reputation","kind":"community","text":text}),
    )
    .unwrap();
}
#[test]
fn risk_never_trusts_unsourced_or_mirrored_claims() {
    let (mut s, id) = sample("专业不限，本科及以上，双一流优先");
    assert_eq!(grade(&s, &s.jobs[0]), "unknown");
    assert!(s.jobs[0].check.hard.is_empty());
    let text = "听说该公司的另一家分店曾经拖欠工资";
    add(&mut s, &id, "https://one.example.org/post/1", text);
    add(&mut s, &id, "https://another.example.org/post/7", text);
    let out = overview(&s, &s.jobs[0]);
    assert_eq!(out["events"], 1);
    assert_ne!(out["grade"], "E");
    assert_ne!(out["grade"], "D");
    assert!(s.jobs[0].check.hard.is_empty());
    assert_eq!(s.research.len(), 2);
}
#[test]
fn risk_charges_stop_only_the_affected_job() {
    for danger in [
        "确认录用前必须先交保证金",
        "签约前先办培训贷方能上岗",
        "交押金后才安排入职",
        "入职要缴纳2000元设备押金",
        "报名费需先转私人账号",
        "需办理培训贷后入职",
        "入职前先交2000元押金",
        "必须扣押护照原件",
    ] {
        let (mut s, id) = sample(danger);
        checked(&mut s, &id);
        assert_eq!(grade(&s, &s.jobs[0]), "E", "{danger}");
        assert!(s.approve(&id, &s.signature(&id).unwrap()).is_err());
        let id2 = s
            .add_job(Job {
                company: "测试智造".into(),
                title: "销售支持".into(),
                jd: "不要求交押金，拒绝培训贷".into(),
                ..Default::default()
            })
            .unwrap();
        assert!(!suspended(&s, s.job(&id2).unwrap()));
    }
    for caution in [
        "公司不会收取任何保证金和押金",
        "入职后由公司支付培训费，员工可免费参加",
        "报名费无需转账到私人账号",
        "无需交纳押金",
        "警惕冒名要求先交押金的行为",
        "应聘者请勿办理培训贷",
        "客户办理车辆贷款，负责催收客户保证金",
    ] {
        let (s, _) = sample(caution);
        assert!(!suspended(&s, &s.jobs[0]), "{caution}");
    }
}
#[test]
fn risk_duplicate_red_flag_revokes_without_overwriting_or_reopening() {
    let (mut s, id) = sample("本科专业不限，接受应届");
    checked(&mut s, &id);
    let original = s.jobs[0].clone();
    let sig = s.signature(&id).unwrap();
    s.approve(&id, &sig).unwrap();
    let mut incoming = original.clone();
    incoming.jd.push_str("。本次招聘需先交押金");
    assert!(note_update(&mut s, &id, &incoming));
    assert_eq!(s.jobs[0].jd, original.jd);
    assert_eq!(s.jobs[0].doc, original.doc);
    assert!(!s.can_dispatch(&id));
    assert!(s.jobs[0].approval.is_empty());
    let o = overview(&s, &s.jobs[0]);
    assert_eq!(o["grade"], "D");
    assert!(o["notices"][0]["text"].as_str().unwrap().contains("交押金"));
    assert!(!note_update(&mut s, &id, &incoming));
    assert_eq!(s.research.len(), 1);
    handle(&mut s,&json!({"op":"risk_review","id":id,"basis":o["basis"],"grade":"B","note":"已向官网核对原文，发现系误报","checked":o["checks"]})).unwrap();
    assert!(!note_update(&mut s, &id, &incoming));
    assert!(!suspended(&s, &s.jobs[0]));
    assert!(!s.can_dispatch(&id));
    incoming.jd = "应届生仅限985高校毕业生".into();
    assert!(note_update(&mut s, &id, &incoming));
    assert!(suspended(&s, &s.jobs[0]));
}
#[test]
fn risk_duplicate_other_sites_are_leads_only_and_history_is_immutable() {
    let (mut s, id) = sample("本科不限专业，招应届生");
    checked(&mut s, &id);
    let mut new = s.jobs[0].clone();
    new.jd = "不限专业，应届优先，双一流优先".into();
    assert!(!note_update(&mut s, &id, &new));
    new.pay = "月薪5000元，签约前先交保证金".into();
    let old_link = new.source.clone();
    new.source = "https://other.example.org/jobs/1".into();
    assert!(note_update(&mut s, &id, &new));
    assert_eq!(grade(&s, &s.jobs[0]), "C");
    assert!(!suspended(&s, &s.jobs[0]));
    new.source = old_link;
    s.jobs[0].pending = now();
    assert!(!note_update(&mut s, &id, &new));
    assert_eq!(s.research.len(), 1);
}
#[test]
fn risk_review_scoped_to_evidence_not_attachment() {
    let (mut s, id) = sample("工作地点上海，项目需要长期驻外");
    s.jobs[0].source = "https://www.zhipin.com/job_detail/abc.html".into();
    checked(&mut s, &id);
    let out = overview(&s, &s.jobs[0]);
    assert_eq!(out["platform"], true);
    assert_eq!(out["abroad"], true);
    assert_eq!(out["grade"], "unknown");
    let mut req = json!({"op":"risk_review","id":id,"basis":out["basis"],"grade":"B","note":"经核对实际主体及工作许可","checked":[]});
    assert!(handle(&mut s, &req).is_err());
    req["checked"] = out["checks"].clone();
    handle(&mut s, &req).unwrap();
    assert_eq!(grade(&s, &s.jobs[0]), "B");
    s.jobs[0].unapprove();
    assert_eq!(grade(&s, &s.jobs[0]), "B");
    add(
        &mut s,
        &id,
        "https://example.org/test",
        "官方公告未查到培训贷问题",
    );
    assert!(handle(&mut s, &req).is_err());
    assert!(overview(&s, &s.jobs[0])["stale"].as_bool().unwrap());
}
#[test]
fn risk_user_flag_revokes_and_never_restores_approval() {
    let (mut s, id) = sample("本科，专业不限，经验不限");
    checked(&mut s, &id);
    assert_eq!(grade(&s, &s.jobs[0]), "B");
    let sig = s.signature(&id).unwrap();
    s.approve(&id, &sig).unwrap();
    assert!(s.can_dispatch(&id));
    flag(&mut s, &id, "feedback001", "面试要求交押金").unwrap();
    assert!(s.jobs[0].approval.is_empty());
    assert!(suspended(&s, &s.jobs[0]));
    assert!(s.begin_dispatch(&id, "web", &sig).is_err());
    unflag(&mut s, "feedback001");
    assert!(!s.can_dispatch(&id));
    assert!(!suspended(&s, &s.jobs[0]));
}

#[test]
fn risk_evidence_for_a_needs_recent_distinct_support_and_personal_review() {
    let (mut s, id) = sample("工作地深圳，本科，专业不限");
    checked(&mut s, &id);
    let text = "公示的用工主体与招聘页面一致";
    add(&mut s, &id, "https://one.example.org/post/101", text);
    add(
        &mut s,
        &id,
        "https://two.example.org/copy/1",
        &format!("{text}。"),
    );
    let request = |state: &Workspace| {
        let o = overview(state, &state.jobs[0]);
        json!({"op":"risk_review","grade":"A","basis":o["basis"],"id":id,"checked":o["checks"],"note":"比对公开登记及同岗招聘信息"})
    };
    let mut req = request(&s);
    assert!(handle(&mut s, &req).is_err());
    add(
        &mut s,
        &id,
        "https://two.example.org/post/2",
        "同岗位的薪资构成和试用期限均有说明",
    );
    req = request(&s);
    assert!(handle(&mut s, &req).is_err());
    s.research[0].published = Local::now().date_naive().to_string();
    req = request(&s);
    assert_eq!(grade(&s, &s.jobs[0]), "B");
    handle(&mut s, &req).unwrap();
    assert_eq!(grade(&s, &s.jobs[0]), "A");
    s.jobs[0].city = "成都".into();
    assert_eq!(grade(&s, &s.jobs[0]), "unknown");
}
#[test]
fn risk_official_eligibility_conflicts_prompt_a_recheck_without_changing_job_facts() {
    let (mut s, id) = sample("专业不限，接受普通本科，工作经验不限");
    checked(&mut s, &id);
    crate::research::suggest(&mut s,&json!({"job":id,"url":"https://example.org/portal/1","topic":"education","kind":"official","text":"仅限985高校毕业生"})).unwrap();
    let view = overview(&s, &s.jobs[0]);
    assert_eq!(view["grade"], "C");
    assert!(view["notices"][0]["why"].as_str().unwrap().contains("资格"));
    assert!(s.jobs[0].check.hard.is_empty());
    assert!(s.jobs[0].qualification_ok);
}
