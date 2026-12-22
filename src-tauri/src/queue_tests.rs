use super::*;
#[test]
fn resume_requeues_legacy_partial_and_hands_over_checkpoint() {
    let mut s = start();
    let a = claim(&mut s, "one", &json!({})).unwrap();
    let b = claim(&mut s, "two", &json!({})).unwrap();
    report(&mut s, &mut vec![], "one", &send(&a, "partial")).unwrap();
    report(&mut s, &mut vec![], "two", &send(&b, "blocked")).unwrap();
    // Old snapshots have a partial task without a next_url.
    active(&mut s).unwrap().tasks[0].status = "partial".into();
    for op in ["queue_pause", "queue_resume"] {
        handle(&mut s, &mut vec![], &json!({"op":op,"round":a["round"]})).unwrap();
    }
    let n = claim(&mut s, "three", &json!({"source":a["name"]})).unwrap();
    assert_eq!(n["available"], true);
    assert_eq!(n["last_note"], "已查询页面中的职位清单");
    assert_eq!(current(&s).unwrap().tasks[1].status, "blocked");
    report(&mut s, &mut vec![], "three", &send(&n, "partial")).unwrap();
    assert_eq!(
        claim(&mut s, "four", &json!({})).unwrap()["available"],
        false
    );
}
#[test]
fn same_url_pages_and_inventory_are_resumable_without_false_completion() {
    let mut s = start();
    let first = claim(&mut s, "a", &json!({})).unwrap();
    let mut v = send(&first, "partial");
    v["coverage"] = json!({"scope":"校招和社招","checked":40,"total":81,"cursor":"第 41 条"});
    report(&mut s, &mut vec![], "a", &v).unwrap();
    let mut s: Workspace = serde_json::from_value(json!(s)).unwrap();
    let next = claim(&mut s, "b", &json!({"source":first["name"]})).unwrap();
    assert_eq!(next["coverage"], v["coverage"]);
    let mut v = send(&next, "completed");
    v["end_proof"] = json!("公开清单末页，已到最后一页");
    assert!(report(&mut s, &mut vec![], "b", &v).is_err());
    for n in [10, 79, 82] {
        v["coverage"] = json!({"scope":"校招和社招","checked":n,"total":81,"cursor":""});
        assert!(report(&mut s, &mut vec![], "b", &v).is_err());
    }
    v["coverage"]["checked"] = json!(81);
    report(&mut s, &mut vec![], "b", &v).unwrap();
    assert_eq!(current(&s).unwrap().tasks[0].status, "completed");
}
#[test]
fn a_page_without_next_url_keeps_discovering_until_no_progress() {
    let mut s = start();
    let a = claim(&mut s, "a", &json!({})).unwrap();
    let mut v = send(&a, "partial");
    v["jobs"] = json!([{"company":"校招测试","title":"咨询","jd":"专业不限，无经验要求","source":format!("{}jobs/21",a["url"].as_str().unwrap())}]);
    report(&mut s, &mut vec![], "a", &v).unwrap();
    let b = claim(&mut s, "b", &json!({"source":a["name"]})).unwrap();
    assert_eq!(b["available"], true);
    v["lease"] = b["lease"].clone();
    report(&mut s, &mut vec![], "b", &v).unwrap();
    assert_eq!(current(&s).unwrap().tasks[0].status, "partial");
}
#[test]
fn first_load_has_no_phantom_round() {
    let s = Workspace::default();
    let snap = overview(&s);
    assert!(snap["current"].is_null());
    assert!(snap["sources"].as_array().unwrap().len() >= 22);
}

fn start() -> Workspace {
    let mut s = Workspace::default();
    let ids = sources(&s)
        .into_iter()
        .filter(|x| x.category == "招聘软件")
        .map(|x| x.id)
        .collect::<Vec<_>>();
    assert!(ids.len() >= 2);
    handle(
        &mut s,
        &mut vec![],
        &json!({"op":"queue_start","sources":ids,"mode":"full"}),
    )
    .unwrap();
    s
}
fn send(a: &Value, status: &str) -> Value {
    json!({"task":a["task"],"lease":a["lease"],"status":status,"url":a["url"],"note":"已查询页面中的职位清单"})
}

#[test]
fn seeds_parse_without_loss() {
    let list: Vec<Source> = serde_json::from_str(SEEDS).unwrap();
    assert!(!list.is_empty());
    for i in list {
        source(i).unwrap();
    }
}

#[test]
fn assignment_exclusive_paused_and_expired_leases_rejected() {
    let mut s = start();
    let a = claim(&mut s, "a", &json!({})).unwrap();
    let b = claim(&mut s, "b", &json!({})).unwrap();
    assert_ne!(a["task"], b["task"]);
    assert!(report(&mut s, &mut vec![], "a", &send(&b, "blocked")).is_err());
    for op in ["queue_pause", "queue_resume"] {
        handle(&mut s, &mut vec![], &json!({"op":op,"round":a["round"]})).unwrap();
        assert!(report(&mut s, &mut vec![], "a", &send(&a, "failed")).is_err());
        if op == "queue_pause" {
            assert_eq!(claim(&mut s, "z", &json!({})).unwrap()["available"], false);
        }
    }
    let a = claim(&mut s, "a", &json!({})).unwrap();
    active(&mut s).unwrap().tasks[0].expires = 1;
    assert!(report(&mut s, &mut vec![], "a", &send(&a, "partial")).is_err());
    let a2 = claim(&mut s, "c", &json!({"source":a["name"]})).unwrap();
    assert_eq!(a2["task"], a["task"]);
    assert_ne!(a2["lease"], a["lease"]);
}
#[test]
fn empty_report_requires_proof_and_blocked_is_retryable() {
    let mut s = start();
    let a = claim(&mut s, "a", &json!({})).unwrap();
    let mut v = send(&a, "completed");
    assert!(report(&mut s, &mut vec![], "a", &v).is_err());
    v["end_proof"] = json!("无法看到末页");
    assert!(report(&mut s, &mut vec![], "a", &v).is_err());
    for text in [
        "总共1000条，当前第1页",
        "hasMore = true，列表总计 20 条",
        "无法确认，已到最后一页",
    ] {
        v["end_proof"] = json!(text);
        assert!(report(&mut s, &mut vec![], "a", &v).is_err());
    }
    report(&mut s, &mut vec![], "a", &send(&a, "blocked")).unwrap();
    assert_eq!(current(&s).unwrap().tasks[0].status, "blocked");
    handle(
        &mut s,
        &mut vec![],
        &json!({"op":"queue_retry","round":a["round"],"id":a["task"]}),
    )
    .unwrap();
    let retry = claim(&mut s, "b", &json!({"source":a["name"]})).unwrap();
    let mut v = send(&retry, "completed");
    v["end_proof"] = json!("总计 0 条职位，已到末页");
    report(&mut s, &mut vec![], "b", &v).unwrap();
    assert_eq!(current(&s).unwrap().tasks[0].status, "completed");
    assert!(!current(&s).unwrap().closed);
}
#[test]
fn duplicate_and_page_checkpoint_survive_reload() {
    let mut s = start();
    let a = claim(&mut s, "a", &json!({})).unwrap();
    let mut v = send(&a, "partial");
    v["jobs"] = json!([{"company":"示例","title":"交付顾问","jd":"专业不限，接受应届","source":format!("{}jobs/1",a["url"].as_str().unwrap())}]);
    v["next_url"] = a["url"].clone();
    assert!(report(&mut s, &mut vec![], "a", &v).is_err());
    v["next_url"] = json!(format!("{}jobs?page=2", a["url"].as_str().unwrap()));
    let output = report(&mut s, &mut vec![], "a", &v).unwrap();
    assert_eq!(output["added"], 1);
    let mut s: Workspace = serde_json::from_value(json!(s)).unwrap();
    let second = claim(&mut s, "b", &json!({"source":a["name"]})).unwrap();
    assert_eq!(second["page"], 2);
    assert_eq!(second["next_url"], v["next_url"]);
    let mut vv = send(&second, "partial");
    vv["url"] = v["next_url"].clone();
    vv["jobs"] = v["jobs"].clone();
    assert_eq!(
        report(&mut s, &mut vec![], "b", &vv).unwrap()["duplicate"],
        1
    );
    assert_eq!(s.jobs.len(), 1);
    assert_eq!(s.confirmed(), 0);
    assert!(s.jobs[0].approval.is_empty());
}

#[test]
fn large_page_is_chunked_and_changes_preserve_original() {
    let mut s = start();
    let a = claim(&mut s, "a", &json!({})).unwrap();
    let mut v = send(&a, "partial");
    let jobs=(1..=85).map(|i|json!({"company":"示例","title":format!("交付顾问 {i}"),"jd":"专业不限，接受应届","source":format!("{}jobs/{i}",a["url"].as_str().unwrap())})).collect::<Vec<_>>();
    v["jobs"] = json!(jobs);
    let result = report(&mut s, &mut vec![], "a", &v).unwrap();
    assert_eq!(result["added"], 85);
    assert!(report(&mut s, &mut vec![], "a", &v).is_err());
    let first = s.jobs[0].clone();
    s.jobs[0].approval = "先前的审核".into();
    handle(
        &mut s,
        &mut vec![],
        &json!({"op":"queue_retry","round":a["round"],"id":a["task"]}),
    )
    .unwrap();
    let b = claim(&mut s, "b", &json!({"source":a["name"]})).unwrap();
    let mut second = send(&b, "partial");
    second["jobs"] = json!([jobs[0]]);
    second["jobs"][0]["jd"] = json!("专业不限，需接受夜班安排");
    report(&mut s, &mut vec![], "b", &second).unwrap();
    assert_eq!(s.jobs[0].jd, first.jd);
    assert!(s.jobs[0].approval.is_empty());
    let changes = &current(&s).unwrap().tasks[0].pages.last().unwrap().changes;
    assert!(changes[0].contains("夜班") && changes[0].contains("应届"));
}

#[test]
fn exploratory_lane_has_no_interests_and_no_feedback() {
    let mut s = start();
    s.rules.directions = "我的独特兴趣".into();
    s.rules.cities = "我的城市".into();
    let first = claim(&mut s, "a", &json!({})).unwrap();
    let last = claim(&mut s, "b", &json!({})).unwrap();
    assert!(first["brief"].as_str().unwrap().contains("我的独特兴趣"));
    assert!(last["explore"] == true && !last.to_string().contains("我的"));
    assert!(last["floor_preference"].is_null());
}
