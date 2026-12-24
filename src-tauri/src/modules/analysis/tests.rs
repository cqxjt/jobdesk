use super::*;
use serde_json::json;

#[test]
fn only_public_fields_survive_candidate_parsing() {
    let answer = json!([
        {"company":" 样例公司 ","title":"AI 产品","jd":"专业不限","source":"https://example.org/jobs/1",
         "approval":"forged","confirmed":"forged","source_ok":true,"salary":9999,"recipient":"invalid"},
        {"company":"样例","title":"销售","jd":"应届","source":"https://example.org/?token=invalid"}
    ]);
    let p = crate::domain::Provider {
        name: "演示".into(),
        ..Default::default()
    };
    let jobs = crate::model::candidates(&format!("语料\n```json\n{answer}\n```"), &p).unwrap();
    assert_eq!(jobs.len(), 1);
    let j = &jobs[0];
    assert_eq!(j.company, "样例公司");
    assert_eq!(j.direction, "AI 应用");
    assert!(j.origin.contains("演示"));
    assert!(!j.source_ok && j.approval.is_empty() && j.confirmed.is_empty());
    assert!(j.recipient.is_empty() && j.salary == 0);
    assert!(candidates("[]").unwrap().is_empty());
    for invalid in ["NO_WEB_SEARCH", "[", "[{}]", "not JSON", "[x]"] {
        assert!(candidates(invalid).is_err());
    }
}

#[test]
fn rejects_bad_envelopes_and_does_not_echo_content() {
    for input in [
        r#"{"v":2,"task":{"parse":{"answer":"[]"}}}"#,
        r#"{"v":1,"task":{"parse":{"answer":"[]","key":"secret-marker"}}}"#,
        r#"{"v":1,"task":{"shell":"secret-marker"}}"#,
        r#"{"v":1,"task":{"parse":{"answer":"[]"}}}{}"#,
        "secret-marker",
    ] {
        let reply = respond(input.as_bytes()).unwrap();
        assert!(!String::from_utf8_lossy(&reply).contains("secret-marker"));
        assert!(decode(&reply).is_err());
    }
    assert!(decode(br#"{"v":2,"result":{"Ok":{"candidates":[]}}}"#).is_err());
    assert!(decode(br#"{"v":1,"result":{"Err":"secret-marker"}}"#).is_err());
    assert!(read_limited(&vec![0; LIMIT + 1][..]).is_err());
    assert!(candidates(&"x".repeat(MAX_ANSWER + 1)).is_err());
}

#[test]
fn scores_preserve_uncertainty_and_limit_feedback() {
    let base = [25, 20, 20, 15, 10, 10];
    let mut input = ScoreInput {
        points: [Some(2), None, Some(1), Some(0), None, Some(2)],
        weights: [23, 20, 20, 17, 10, 10],
        bonus: 8,
        shift: -4,
    };
    let rows = scores(base, vec![input]).unwrap();
    let r = &rows[0];
    assert_eq!((r.base, r.low, r.high), (45., 43., 73.));
    assert_eq!((r.limited, r.priority), (3, 42.));
    let mut unknown = input;
    unknown.points = [None; 6];
    let mixed = scores(base, vec![unknown, input]).unwrap();
    assert_eq!((mixed[0].low, mixed[0].high), (0., 100.));
    assert_eq!(mixed[1].priority, 42.);
    assert_eq!(scores(base, vec![unknown]).unwrap()[0].low, 0.);
    input.points[0] = Some(3);
    assert!(scores(base, vec![input]).is_err());
    input.points[0] = Some(2);
    input.weights = [255; 6];
    assert!(scores(base, vec![input]).is_err());
    assert!(scores([0; 6], vec![input]).is_err());
}

#[test]
fn invalid_scoring_preserves_jobs_and_stops_rotation() {
    use crate::{domain::Workspace, learning};
    let mut s = Workspace {
        learning: serde_json::from_value(json!({"base":[0,0,0,0,0,0]})).unwrap(),
        ..Default::default()
    };
    let mut job = Job {
        id: "example".into(),
        company: "示例".into(),
        title: "客户支持".into(),
        jd: "经验不限".into(),
        ..Default::default()
    };
    job.check.hard.push("模拟硬性限制".into());
    s.jobs.push(job);
    let before = serde_json::to_value(&s).unwrap();
    let view = learning::overview(&s);
    assert!(view["error"].is_string());
    assert_eq!(view["rows"]["example"]["bucket"], "excluded");
    assert_eq!(view["mix"], json!([]));
    assert!(learning::handle(&mut s, &json!({"op":"learn_rotate"})).is_err());
    assert_eq!(serde_json::to_value(&s).unwrap(), before);
}
