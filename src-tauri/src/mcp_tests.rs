use super::*;
use crate::service::{handle, Host};

#[test]
fn queue_uses_collaboration_only_and_isolates_lab() {
    let temp = tempfile::tempdir().unwrap();
    let host = Host::open(temp.path()).unwrap();
    let k = uid();
    let claim = || call(&host, &k, "jobdesk_claim_task", json!({}));
    assert!(claim().is_err());
    let id = host.snapshot().unwrap()["mcp"]["clients"][0]["id"].clone();
    let grant = |access: &str| handle(&host, json!({"op":"mcp_grant","id":id,"access":access}));
    grant("lab").unwrap();
    assert!(call(&host, &k, "jobdesk_summary", json!({})).is_err());
    assert!(claim().is_err());
    assert!(grant("read").is_err());
    assert!(grant("preferences").is_err());
    assert!(grant("write").is_err());
    grant("revoke").unwrap();
    assert!(claim().is_err());
    grant("read").unwrap();
    assert!(claim().is_err());
    let preferences = || call(&host, &k, "jobdesk_preferences", json!({}));
    assert!(preferences().is_err());
    grant("preferences").unwrap();
    assert!(preferences().unwrap().get("major").is_some());
    assert!(claim().is_err());
    grant("read").unwrap();
    assert!(preferences().is_err());
    grant("write").unwrap();
    assert!(preferences().is_ok());
    assert_eq!(claim().unwrap()["available"], false);
    let snapshot = host.snapshot().unwrap();
    let source = &snapshot["scheduling"]["sources"][0]["id"];
    handle(
        &host,
        json!({"op":"queue_start","sources":[source],"mode":"full","drafts":false}),
    )
    .unwrap();
    let task = claim().unwrap();
    assert_eq!(task["available"], true);
    assert!(call(&host,&k,"jobdesk_report_task",json!({"task":task["task"],"lease":task["lease"],"status":"completed","url":task["url"],"note":"empty"})).is_err());
    let fail=call(&host,&k,"jobdesk_report_task",json!({"task":task["task"],"lease":task["lease"],"status":"blocked","url":task["url"],"note":"招聘站点要求登录，已暂停"})).unwrap();
    assert_eq!(fail["status"], "blocked");
    assert!(host.snapshot().unwrap()["jobs"]
        .as_array()
        .unwrap()
        .is_empty());
}

fn call(host: &Host, key: &str, tool: &str, args: Value) -> Res<Value> {
    host.mcp_call(&json!({"key":key,"client":"Test","tool":tool,"args":args}))
}
#[test]
fn pairing_is_per_session_and_locked_desk_rejects_all() {
    let temp = tempfile::tempdir().unwrap();
    let h = Host::open(temp.path()).unwrap();
    let key = uid();
    let list = || call(&h, &key, "jobdesk_summary", json!({}));
    assert!(list().is_err());
    let id = h.snapshot().unwrap()["mcp"]["clients"][0]["id"].clone();
    assert_ne!(id, key);
    let grant = |access: &str| handle(&h, json!({"op":"mcp_grant","id":id,"access":access}));
    assert!(grant("submit").is_err());
    grant("read").unwrap();
    assert_eq!(list().unwrap()["confirmed"], 0);
    let other = uid();
    assert!(call(&h, &other, "jobdesk_summary", json!({})).is_err());
    let row = json!({"jobs":[{"company":"示例","title":"交付顾问","jd":"专业不限，接受应届","source":"https://example.org/jobs/1"}]});
    let add = || call(&h, &key, "jobdesk_import_jobs", row.clone());
    assert!(add().is_err());
    grant("write").unwrap();
    for name in [
        "dispatch",
        "approve",
        "approve_many",
        "state",
        "backup",
        "stage",
        "confirm",
        "mcp_grant",
        "jobdesk_submit",
    ] {
        assert!(call(&h, &key, name, json!({})).is_err());
    }
    let mut forged = row.clone();
    forged["jobs"][0]["source_ok"] = json!(true);
    assert!(call(&h, &key, "jobdesk_import_jobs", forged).is_err());
    assert_eq!(add().unwrap()["added"], 1);
    assert_eq!(add().unwrap()["added"], 0);
    let snapshot = h.snapshot().unwrap();
    let j = &snapshot["jobs"][0];
    assert_eq!(j["approved"], false);
    assert_eq!(j["source_ok"], false);
    assert!(snapshot["packets"].as_array().unwrap().is_empty());
    let job = &j["id"];
    let suggest = || {
        call(
            &h,
            &key,
            "jobdesk_suggest_resume",
            json!({"job":job,"version":j["version"],"text":"建议用真实项目说明如何收集一线反馈。"}),
        )
    };
    suggest().unwrap();
    assert!(suggest().is_err());
    assert_eq!(h.snapshot().unwrap()["jobs"][0], *j);
    assert_eq!(h.snapshot().unwrap()["proposals"][0]["resolved"], false);
    let mut edited = j.clone();
    edited["jd"] = json!("岗位职责变动，重新核实");
    handle(&h, json!({"op":"edit","job":edited})).unwrap();
    let after = h.snapshot().unwrap();
    assert!(handle(&h,json!({"op":"save_draft","id":job,"version":after["jobs"][0]["version"],
      "proposal":after["proposals"][0]["id"],"text":"在岗位要求更新后尝试使用早于该变更的已过期改稿建议。"})).is_err());
    assert!(h.snapshot().unwrap()["files"]
        .as_array()
        .unwrap()
        .is_empty());
    grant("revoke").unwrap();
    assert!(list().is_err());
    grant("read").unwrap();
    handle(&h, json!({"op":"pin","old":"","pin":"123456789"})).unwrap();
    handle(&h, json!({"op":"lock"})).unwrap();
    assert!(list().is_err());
    handle(&h, json!({"op":"unlock","pin":"123456789"})).unwrap();
    assert!(list().is_err());
}
#[test]
fn scheduled_public_sources_are_pinned_before_network_access() {
    let temp = tempfile::tempdir().unwrap();
    let h = Host::open(temp.path()).unwrap();
    handle(
        &h,
        json!({"op":"feed","feed":{"name":"示例","url":"https://example.org/jobs","active":true}}),
    )
    .unwrap();
    for subset in [json!([]), json!([["wrong-id", "https://example.org/jobs"]])] {
        assert!(handle(
            &h,
            json!({"op":"run","local":false,"online":true,"scheduled_sources":subset})
        )
        .is_err());
    }
    assert!(h.snapshot().unwrap().get("task").is_none());
}
#[test]
fn desktop_and_mcp_mask_sensitive_fields_without_altering_source() {
    let mut s = Workspace::default();
    s.owner.header = "PrivateName".into();
    let jd = format!(
        "岗位助理，PrivateName，微信：DemoChat，住址：测试街区，姓名：示例甲，\
         API_KEY = sample-value，Authorization: Bearer TestBearer，sk-{}，test@example.invalid",
        "FictionalKey".repeat(3)
    );
    let id = s
        .add_job(Job {
            company: "示例公司".into(),
            title: "采购".into(),
            jd: jd.clone(),
            ..Default::default()
        })
        .unwrap();
    let prompt = model::build_prompt(&s, &id, "assess", &jd).unwrap();
    let result = read(&s, "jobdesk_get_job", &json!({"job":id})).unwrap();
    for out in [prompt.user, result.to_string()] {
        assert!(out.contains("岗位助理"));
        for marker in [
            "PrivateName",
            "DemoChat",
            "测试街区",
            "示例甲",
            "sample-value",
            "TestBearer",
            "FictionalKey",
            "example.invalid",
        ] {
            assert!(!out.contains(marker), "{marker}");
        }
    }
    assert_eq!(s.job(&id).unwrap().jd, jd);
}

#[test]
fn projections_exclude_unrelated_private_data() {
    let mut s = Workspace::default();
    s.owner.header = "SensitiveName".into();
    s.owner.facts = "DoNotShare".into();
    s.rules.note = "DoNotShare".into();
    s.rules.college = "DoNotShare".into();
    let id = s
        .add_job(Job {
            company: "示例公司".into(),
            title: "交付".into(),
            jd: "SensitiveName 17733332222 abc@private.example".into(),
            source: "https://example.org/jobs/DoNotShare".into(),
            notes: "DoNotShare".into(),
            recipient: "abc@private.example".into(),
            body: "DoNotShare".into(),
            ..Default::default()
        })
        .unwrap();
    s.add_message(Entry {
        job: id.clone(),
        title: "DoNotShare".into(),
        due: "2030-05-01 08:30".into(),
        body: "DoNotShare".into(),
        ..Default::default()
    })
    .unwrap();
    for (name, args) in [
        ("jobdesk_summary", json!({})),
        ("jobdesk_preferences", json!({})),
        ("jobdesk_list_jobs", json!({})),
        ("jobdesk_get_job", json!({"job":id})),
        ("jobdesk_progress", json!({})),
    ] {
        let out = read(&s, name, &args).unwrap().to_string();
        for private in [
            "SensitiveName",
            "DoNotShare",
            "17733332222",
            "abc@private.example",
        ] {
            assert!(!out.contains(private), "{name}");
        }
    }
    assert!(read(&s, "jobdesk_summary", &json!({"op":"dispatch"})).is_err());
}
