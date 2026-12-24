use crate::domain::*;
use serde_json::json;

const AT: &str = "2024-02-01 09:00";

fn ready() -> (Workspace, String) {
    let mut s = Workspace::default();
    let id = s
        .add_job(Job {
            company: "示例公司".into(),
            title: "产品培训助理".into(),
            source: "https://example.org/jobs/42".into(),
            jd: "面向本科应届，专业不限，协助产品培训".into(),
            ..Default::default()
        })
        .unwrap();
    s.files.push(Document {
        id: "draft".into(),
        name: "示例.pdf".into(),
        digest: hash(b"fixture"),
        ..Default::default()
    });
    s.bind(&id, "draft").unwrap();
    check(&mut s, &id);
    (s, id)
}

fn check(s: &mut Workspace, id: &str) {
    s.apply(json!({"op":"check","id":id,"source_ok":true,"qualification_ok":true}))
        .unwrap();
}

#[test]
fn only_current_owner_approval_can_start_one_attempt() {
    let (mut s, id) = ready();
    let sig = s.signature(&id).unwrap();
    assert!(s.begin_dispatch(&id, "web", &sig).is_err());
    assert!(s.apply(json!({"op":"mode","mode":"managed"})).is_err());
    assert!(s.apply(json!({"op":"dispatch","id":id,"sig":sig})).is_err());
    s.apply(json!({"op":"approve","id":id,"sig":sig})).unwrap();
    assert!(s.approve(&id, &sig).is_err());
    assert!(s.packets.is_empty());
    assert!(s.begin_dispatch(&id, "mail", &sig).is_err());
    let packet = s.begin_dispatch(&id, "web", &sig).unwrap();
    assert_eq!(s.job(&id).unwrap().pending, packet.id);
    assert!(s.job(&id).unwrap().approval.is_empty());
    assert_eq!(s.confirmed(), 0);
    assert!(s.begin_dispatch(&id, "web", &sig).is_err());
    assert!(s.approve(&id, &s.signature(&id).unwrap()).is_err());
    assert_eq!(s.packets.len(), 1);

    let unsent = json!({"op":"unsent","id":id,"packet":packet.id,"note":"官网没有申请记录"});
    s.apply(unsent.clone()).unwrap();
    assert!(s.apply(unsent.clone()).is_err());
    assert!(!s.job(&id).unwrap().source_ok);
    check(&mut s, &id);
    assert!(s.approve(&id, &sig).is_err());
    assert!(s.begin_dispatch(&id, "web", &sig).is_err());
    assert_eq!(s.packets.len(), 1);
    assert_eq!(s.confirmed(), 0);

    let next = s.signature(&id).unwrap();
    s.approve(&id, &next).unwrap();
    let retry = s.begin_dispatch(&id, "web", &next).unwrap();
    assert!(s.apply(unsent).is_err());
    assert_eq!(s.job(&id).unwrap().pending, retry.id);
    s.confirm(&id, "官网", "第二次申请回执", AT).unwrap();
    assert_eq!(s.job(&id).unwrap().sent_packet, retry.id);
    assert_eq!(s.packets.len(), 2);
    assert_eq!(s.confirmed(), 1);
    s.validate().unwrap();
}

#[test]
fn unsent_binds_the_attempt_even_when_two_decisions_have_the_same_note() {
    let (mut s, id) = ready();
    let sig = s.signature(&id).unwrap();
    s.approve(&id, &sig).unwrap();
    let first = s.begin_dispatch(&id, "web", &sig).unwrap();
    let mut request = json!({"op":"unsent","id":id,"note":"官网没有申请记录"});
    let before = s.audit.len();
    assert!(s.apply(request.clone()).unwrap_err().contains("刷新"));
    request["packet"] = json!("");
    assert!(s.apply(request.clone()).unwrap_err().contains("刷新"));
    assert_eq!(s.audit.len(), before);
    assert_eq!(s.job(&id).unwrap().pending, first.id);
    request["packet"] = json!(first.id);
    s.apply(request.clone()).unwrap();

    check(&mut s, &id);
    let sig = s.signature(&id).unwrap();
    s.approve(&id, &sig).unwrap();
    let second = s.begin_dispatch(&id, "web", &sig).unwrap();
    let before = s.audit.len();
    let mut stale = request.clone();
    stale["note"] = json!("旧窗口更改了核实说明");
    assert!(s.apply(stale).unwrap_err().contains("刷新"));
    assert!(s.apply(request.clone()).is_err());
    assert_eq!(s.audit.len(), before);
    assert_eq!(s.job(&id).unwrap().pending, second.id);
    assert_eq!(s.job(&id).unwrap().pending_doc, second.doc);
    request["packet"] = json!(second.id);
    s.apply(request).unwrap();
    assert!(s.job(&id).unwrap().pending.is_empty());
    assert_eq!(s.confirmed(), 0);
    assert_eq!(s.packets.len(), 2);
}

#[test]
fn duplicate_proof_cannot_change_the_application_or_its_progress() {
    let (mut s, id) = ready();
    let sig = s.signature(&id).unwrap();
    s.approve(&id, &sig).unwrap();
    let packet = s.begin_dispatch(&id, "web", &sig).unwrap();
    s.apply(json!({"op":"confirm","id":id,"via":"官网","proof":"示例回执 42","at":AT}))
        .unwrap();
    let before = s.audit.len();
    assert!(s.confirm(&id, " 官网 ", "示例回执 42 ", AT).is_err());
    assert_eq!(s.audit.len(), before);
    assert_eq!(s.messages.len(), 1);
    assert!(s
        .apply(json!({"op":"message","id":s.messages[0].id,"field":"bind","job":""}))
        .is_err());
    s.job_mut(&id).unwrap().stage = "面试中".into();
    s.confirm(&id, "邮件", "第二份凭证", "2024-01-31 08:00")
        .unwrap();
    let j = s.job(&id).unwrap();
    assert_eq!(j.confirmed, "2024-02-01 09:00:00");
    assert_eq!(j.stage, "面试中");
    assert_eq!(j.sent_packet, packet.id);
    assert_eq!(j.sent_doc, packet.doc);
    assert!(j.pending.is_empty() && j.pending_doc.is_empty());
    assert_eq!(s.packets.len(), 1);
    assert_eq!(s.messages.len(), 2);
    assert_eq!(s.confirmed(), 1);
    assert!(!s.can_dispatch(&id));
    s.validate().unwrap();
}

#[test]
fn broken_attempt_links_cannot_be_promoted_to_receipts() {
    let (mut s, id) = ready();
    let sig = s.signature(&id).unwrap();
    s.approve(&id, &sig).unwrap();
    s.begin_dispatch(&id, "web", &sig).unwrap();
    s.validate().unwrap();
    for fault in ["missing", "job", "doc"] {
        let mut broken = s.clone();
        match fault {
            "missing" => broken.packets.clear(),
            "job" => broken.packets[0].job = "other".into(),
            _ => broken.packets[0].doc.clear(),
        }
        assert!(broken.validate().is_err());
        assert!(broken.confirm(&id, "官网", "示例回执 42", AT).is_err());
        assert_eq!(broken.confirmed(), 0);
        assert!(broken.messages.is_empty());
        assert!(!broken.job(&id).unwrap().pending.is_empty());
    }
}

#[test]
fn manual_receipt_without_a_document_is_history_only() {
    let mut s = Workspace::default();
    let id = s
        .add_job(Job {
            company: "示例公司".into(),
            title: "历史岗位".into(),
            ..Default::default()
        })
        .unwrap();
    assert!(s.confirm(&id, "官网", "编号", AT).is_err());
    assert!(s
        .confirm(&id, "官网", "示例回执 42", "2999-01-01 00:00")
        .is_err());
    assert!(s.packets.is_empty());
    s.confirm(&id, "官网", "示例回执 42", AT).unwrap();
    assert_eq!(s.confirmed(), 1);
    assert!(s.packets[0].doc.is_empty());
    assert!(s.job(&id).unwrap().approval.is_empty());
    assert!(!s.can_dispatch(&id));
    s.validate().unwrap();
}
