use super::*;

fn job(s: &mut Workspace, i: usize, title: &str) -> String {
    let id = s
        .add_job(Job {
            company: format!("企业{i}"),
            title: title.into(),
            city: "重庆".into(),
            jd: "全日制本科，专业不限，经验不限，负责客户服务。".into(),
            batch_run: format!("batch{}", i % 2),
            ..Default::default()
        })
        .unwrap();
    s.job_mut(&id).unwrap().qualification_ok = true;
    id
}
fn rate(s: &mut Workspace, id: &str, reason: &str) {
    handle(s,&json!({"op":"learn_rate","id":id,"kind":"偏好","stars":1,"reasons":[reason],"scope":"本岗","version":1,"note":""})).unwrap();
}
#[test]
fn old_vault_without_learning_loads_safely() {
    let s: Workspace = serde_json::from_str("{}").unwrap();
    assert_eq!(s.learning.base, DEFAULT);
    assert_eq!(overview(&s)["mix"], json!([]));
}
#[test]
fn a_rating_must_not_change_eligibility_or_other_roles() {
    let mut s = Workspace::default();
    let id = job(&mut s, 1, "电话销售");
    let other = job(&mut s, 2, "汽车海外渠道");
    let old = overview(&s)["rows"][&other].clone();
    let jobs = serde_json::to_value(&s.jobs).unwrap();
    rate(&mut s, &id, "电话获客");
    assert_eq!(overview(&s)["rows"][&other], old);
    assert_eq!(serde_json::to_value(&s.jobs).unwrap(), jobs);
    assert!(s.learning.delta.is_empty());
    assert!(handle(&mut s,&json!({"op":"learn_rate","id":id,"kind":"偏好","stars":5,"scope":"本岗","version":9,"reasons":[],"note":""})).is_err());
}
#[test]
fn repeated_narrow_cause_is_bounded_and_reversible() {
    let mut s = Workspace::default();
    let mut votes = vec![];
    for i in 0..12 {
        let k = job(&mut s, i, "电话销售顾问");
        rate(&mut s, &k, "电话获客");
        votes.push(s.learning.votes.last().unwrap().id.clone());
        if i < 2 {
            assert!(s.learning.delta.is_empty());
        }
        if i == 2 {
            assert_eq!(s.learning.delta["电话获客"], -2);
        }
    }
    assert_eq!(s.learning.delta["电话获客"], -5);
    let other = job(&mut s, 55, "海外渠道销售");
    let row = overview(&s)["rows"][&other].clone();
    assert_eq!(row["weights"], json!(DEFAULT));
    for id in votes {
        handle(&mut s, &json!({"op":"learn_undo","id":id})).unwrap();
    }
    assert!(s.learning.delta.is_empty());
}
#[test]
fn repeated_company_or_single_batch_cannot_drive_learning() {
    let mut s = Workspace::default();
    for i in 0..6 {
        let id = job(&mut s, i * 2, "客户培训");
        rate(&mut s, &id, "客户培训");
    }
    assert!(s.learning.delta.is_empty());
    for r in &mut s.learning.votes {
        r.company = "相同企业".into();
        r.round = r.job.clone()
    }
    assert!(replay(&s.learning.votes).is_empty());
}
#[test]
fn fallback_never_includes_hard_exclusions_and_exploration_is_reserved() {
    let mut s = Workspace::default();
    s.rules.directions = "汽车".into();
    for i in 0..25 {
        job(&mut s, i, ["汽车顾问", "客户培训", "公益协调"][i % 3]);
    }
    let mut rows = evaluate(&s);
    for row in rows.values_mut() {
        row.bucket = "open".into();
    }
    rows.get_mut(&s.jobs[0].id).unwrap().bucket = "excluded".into();
    let x = mix(&s, &rows, false);
    assert_eq!(x.len(), 10);
    assert!(!x.contains(&s.jobs[0].id));
    for (t, n) in [("熟悉", 4), ("相邻", 3), ("探索", 3)] {
        assert_eq!(x.iter().filter(|k| rows[*k].lane == t).count(), n);
    }
}
#[test]
fn unknown_evidence_is_a_range_and_hard_conditions_dominate() {
    let mut s = Workspace::default();
    s.rules.floor = 5000;
    let id = job(&mut s, 0, "环保顾问");
    let r = evaluate(&s);
    assert!(r[&id].high - r[&id].low >= 25.);
    s.job_mut(&id).unwrap().check.hard.push("学校不符".into());
    assert_eq!(evaluate(&s)[&id].bucket, "excluded");
}
#[test]
fn multiple_pages_are_one_round_and_multiple_reasons_share_two_points() {
    let mut s = Workspace::default();
    let keys = (1..=4)
        .map(|i| job(&mut s, i, "汽车渠道产品演示"))
        .collect::<Vec<_>>();
    s.queue = serde_json::from_value(json!({"rounds":[
        {"id":"a","tasks":[{"pages":[{"jobs":[keys[0]]},{"jobs":[keys[1],keys[2]]}]}]},
        {"id":"b","tasks":[{"pages":[{"jobs":[keys[3]]}]}]}
    ]}))
    .unwrap();
    for id in &keys {
        handle(&mut s,&json!({"op":"learn_rate","id":id,"kind":"偏好","stars":5,"reasons":["产品演示","汽车渠道","应届机会"],"scope":"本岗","version":1,"note":""})).unwrap();
        if id != &keys[3] {
            assert!(s.learning.delta.is_empty());
        }
    }
    assert_eq!(s.learning.delta.values().copied().sum::<i8>(), 2);
    assert_eq!(s.learning.history.len(), 1);
    assert!(handle(
        &mut s,
        &json!({"op":"learn_config","base":[99,10,1,2,3,4],"frozen":true})
    )
    .is_err());
    assert!(!s.learning.frozen);
}
#[test]
fn risk_report_leaves_the_mix_and_undo_does_not_grant_approval() {
    let mut s = Workspace::default();
    let id = job(&mut s, 8, "服务顾问");
    let j = s.job_mut(&id).unwrap();
    j.source_ok = true;
    j.source_kind = "公司官网".into();
    j.source = "https://example.org/jobs/1".into();
    j.jd = "本科，专业不限，经验不限".into();
    assert_eq!(overview(&s)["mix"], json!([id]));
    handle(&mut s,&json!({"op":"learn_rate","id":id,"kind":"风险","stars":3,"reasons":[],"scope":"本岗","version":1,"note":"要求保证金"})).unwrap();
    assert_eq!(overview(&s)["mix"], json!([]));
    let summary = feedback_summary(&s);
    assert_eq!(summary["risk_flags"], 1);
    for key in [id.as_str(), "要求保证金", "企业8", "服务顾问"] {
        assert!(!summary.to_string().contains(key));
    }
    let k = s.learning.votes[0].id.clone();
    handle(&mut s, &json!({"op":"learn_undo","id":k})).unwrap();
    assert_eq!(overview(&s)["mix"], json!([id]));
    assert!(s.jobs[0].approval.is_empty());
    assert!(s.learning.delta.is_empty());
}
#[test]
fn conflict_freeze_and_rescoring_do_not_delete_jobs() {
    let mut s = Workspace::default();
    let ids = (1..=4)
        .map(|i| job(&mut s, i, "客户服务"))
        .collect::<Vec<_>>();
    for id in &ids[0..3] {
        rate(&mut s, id, "固定底薪");
    }
    let weights = evaluate(&s)[&ids[3]].weights;
    assert_eq!(weights, [23, 20, 20, 17, 10, 10]);
    assert_eq!(weights.iter().sum::<u8>(), 100);
    handle(
        &mut s,
        &json!({"op":"learn_config","base":DEFAULT,"frozen":true}),
    )
    .unwrap();
    assert_eq!(feedback_summary(&s)["factors"], json!({}));
    assert_eq!(evaluate(&s)[&ids[3]].weights, DEFAULT);
    handle(
        &mut s,
        &json!({"op":"learn_config","base":DEFAULT,"frozen":false}),
    )
    .unwrap();
    handle(&mut s,&json!({"op":"learn_rate","id":ids[3],"kind":"偏好","stars":5,"reasons":["固定底薪"],"scope":"本岗","version":1,"note":""})).unwrap();
    assert!(s.learning.delta.is_empty());
    assert_eq!(evaluate(&s)[&ids[3]].weights, DEFAULT);
    rate(&mut s, &ids[3], "固定底薪");
    assert_eq!(s.learning.votes.iter().filter(|v| v.active).count(), 4);
    assert_eq!(s.jobs.len(), 4);
}
