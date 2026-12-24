use crate::{domain::*, mailbox::parse_message};
use serde_json::{json, Value};

fn fixture() -> (Workspace, String, String) {
    let mut s = Workspace::default();
    let job = s
        .add_job(Job {
            company: "合成测试".into(),
            title: "海外顾问".into(),
            ..Default::default()
        })
        .unwrap();
    let raw = b"From: hr@example.org\r\nMessage-ID: <fake-id@example.org>\r\nSubject: Interview\r\nDate: Fri, 3 May 2024 08:30:00 +0800\r\n\r\n";
    s.add_message(parse_message(raw, "QQ 邮箱 · 标题").unwrap())
        .unwrap();
    let mail = s.messages[0].id.clone();
    (s, job, mail)
}
fn decision(job: &str, mail: &str) -> Value {
    json!({"op":"track_mail","id":mail,"job":job,"verified":true,"stage":"面试中",
        "note":"对照面试通知原文","expected":"已投递","due":"2099-01-02T15:00","bound":""})
}

#[test]
fn requires_verification_never_proves_an_application_and_preserves_source() {
    let (mut s, job, mail) = fixture();
    let req = decision(&job, &mail);
    assert!(s.apply(req.clone()).is_err());
    assert_eq!(s.confirmed(), 0);
    s.confirm(&job, "官网", "已确认测试回执", "2024-04-01 12:00")
        .unwrap();
    let mut bad = req.clone();
    bad["verified"] = json!(false);
    assert!(s.apply(bad).is_err());
    assert!(!s.messages[0].done);
    s.apply(req.clone()).unwrap();
    let j = s.job(&job).unwrap();
    assert_eq!(j.stage, "面试中");
    assert!(j.approval.is_empty());
    assert_eq!(s.messages[0].job, job);
    assert!(s.messages[0].done);
    let event = s.messages.last().unwrap();
    assert_eq!(event.at, s.messages[0].at);
    assert!(event.via.contains("QQ 邮箱"));
    assert_eq!(event.due, "2099-01-02 15:00:00");
    assert!(s.apply(req).is_err());
    s.confirm(&job, "邮箱", "之前的送达回执", "2024-04-02 12:00")
        .unwrap();
    assert_eq!(s.confirmed(), 1);
    assert_eq!(s.job(&job).unwrap().stage, "面试中");
    assert_eq!(
        s.messages.iter().filter(|m| m.kind == "progress").count(),
        1
    );
}

#[test]
fn old_mail_cannot_rewind_progress_but_can_be_linked_without_changing_it() {
    let (mut s, job, mail) = fixture();
    s.confirm(&job, "官网", "已确认测试回执", "2024-04-01 12:00")
        .unwrap();
    s.apply(json!({"op":"stage","id":job,"stage":"面试中","note":"面试已约定","due":"2099-01-01T10:30"})).unwrap();
    let mut req = decision(&job, &mail);
    req["expected"] = json!("面试中");
    req["stage"] = json!("已拒绝");
    assert!(s.apply(req.clone()).is_err());
    assert!(!s.messages[0].done);
    req["stage"] = json!("");
    req["due"] = json!("");
    s.apply(req).unwrap();
    assert!(s.messages[0].done);
    assert_eq!(s.job(&job).unwrap().stage, "面试中");
    assert_eq!(s.job(&job).unwrap().follow_up, "2099-01-01 10:30:00");
}

#[test]
fn eml_enriches_the_original_header_without_losing_the_match_or_reopening_it() {
    let (mut s, job, mail) = fixture();
    s.messages[0].job = job.clone();
    s.messages[0].done = true;
    let raw=b"From: hr@example.org\r\nMessage-ID: <fake-id@example.org>\r\nSubject: Interview\r\nDate: Fri, 3 May 2024 08:30:00 +0800\r\n\r\nFake interview body";
    let full = parse_message(raw, "EML 导入").unwrap();
    assert!(!s.add_message(full.clone()).unwrap());
    assert_eq!(s.messages.len(), 1);
    assert!(s.messages[0].body.contains("Fake interview body"));
    assert!(s.messages[0].done);
    assert_eq!(s.messages[0].id, mail);
    assert_eq!(s.messages[0].job, job);
    let mut bad = full;
    bad.body = "Other content".into();
    assert!(!s.add_message(bad).unwrap());
    assert!(s.messages[0].body.contains("Fake interview body"));
}

#[test]
fn retiming_follow_up_keeps_history_and_other_appointments() {
    let (mut s, job, _) = fixture();
    let mut follow = json!({"op":"track_follow","id":job,"due":"2099-05-07T10:00","note":"回看官网","previous":""});
    assert!(s.apply(follow.clone()).is_err());
    s.confirm(&job, "官网", "已确认测试回执", "2024-04-01 12:00")
        .unwrap();
    s.apply(json!({"op":"stage","id":job,"stage":"面试中","note":"面试已约定","due":"2099-01-01T10:30"})).unwrap();
    s.apply(follow.clone()).unwrap();
    assert!(s.apply(follow.clone()).is_err());
    let prev = s.messages.last().unwrap().id.clone();
    follow["previous"] = json!(prev);
    follow["due"] = json!("2099-01-02T16:00");
    s.apply(follow).unwrap();
    assert_eq!(
        s.messages
            .iter()
            .filter(|m| !m.due.is_empty() && !m.done)
            .count(),
        2
    );
    assert!(s.messages.iter().any(|m| m.id == prev && m.done));
    assert_eq!(s.job(&job).unwrap().follow_up, "2099-01-01 10:30:00");
    assert_eq!(s.confirmed(), 1);
}

fn confirmed() -> (Workspace, String, String) {
    let (mut s, job, mail) = fixture();
    s.confirm(&job, "官网", "测试回执编号", "2024-04-01 12:00")
        .unwrap();
    (s, job, mail)
}

fn unchanged_on_error(s: &mut Workspace, request: Value) {
    let before = serde_json::to_value(&*s).unwrap();
    assert!(s.apply(request).is_err());
    assert_eq!(serde_json::to_value(&*s).unwrap(), before);
}

#[test]
fn duplicate_mail_cannot_be_used_twice_even_with_another_local_id() {
    let (mut s, job, mail) = confirmed();
    let mut copy = s.messages[0].clone();
    assert!(!s.add_message(copy.clone()).unwrap());
    s.apply(decision(&job, &mail)).unwrap();
    // A legacy backup can contain two rows for one external Message-ID.
    copy.id = uid();
    copy.at = "2024-05-10 08:30:00".into();
    let mut replay = decision(&job, &copy.id);
    s.messages.push(copy);
    replay["expected"] = json!("面试中");
    replay["stage"] = json!("收到录用");
    unchanged_on_error(&mut s, replay.clone());
    let other = s
        .add_job(Job {
            company: "合成测试".into(),
            title: "另一岗位".into(),
            ..Default::default()
        })
        .unwrap();
    replay["job"] = json!(other);
    replay["stage"] = json!("");
    replay["due"] = json!("");
    unchanged_on_error(&mut s, replay);
    unchanged_on_error(
        &mut s,
        json!({"op":"message","id":mail,"field":"bind","job":""}),
    );
    assert_eq!(s.job(&job).unwrap().stage, "面试中");
    assert_eq!(s.confirmed(), 1);
}

#[test]
fn unordered_and_simultaneous_mail_can_be_kept_without_overwriting_the_appointment() {
    let (mut s, job, mail) = confirmed();
    s.apply(decision(&job, &mail)).unwrap();
    let appointment = s.job(&job).unwrap().follow_up.clone();
    let at = s.messages[0].at.clone();
    for time in ["2024-04-20 08:00:00", at.as_str(), "2099-03-01 12:00:00"] {
        // Distinct Message-IDs with the same subject are still distinct leads.
        let mut other = s.messages[0].clone();
        other.at = time.into();
        other.key = format!("message:{}", uid());
        other.job.clear();
        other.done = false;
        assert!(s.add_message(other).unwrap());
        let id = s.messages.last().unwrap().id.clone();
        let mut req = decision(&job, &id);
        req["expected"] = json!("面试中");
        req["stage"] = json!("已拒绝");
        req["due"] = json!("");
        unchanged_on_error(&mut s, req.clone());
        req["stage"] = json!("");
        s.apply(req).unwrap();
        assert!(s.messages.last().unwrap().done);
        assert_eq!(s.job(&job).unwrap().stage, "面试中");
        assert_eq!(s.job(&job).unwrap().follow_up, appointment);
    }
}

#[test]
fn stale_progress_cannot_clear_or_restore_a_newer_appointment() {
    let (mut s, job, _) = confirmed();
    for (stage, due) in [
        ("筛选中", ""),
        ("测评中", "2099-02-01T11:00"),
        ("面试中", "2099-03-01T09:30"),
    ] {
        s.apply(json!({"op":"stage","id":job,"stage":stage,"note":"已核实最新安排","due":due}))
            .unwrap();
    }
    let old = s
        .messages
        .iter()
        .filter(|m| m.kind == "progress")
        .take(2)
        .map(|m| m.id.clone())
        .collect::<Vec<_>>();
    for id in old {
        unchanged_on_error(&mut s, json!({"op":"message","id":id,"field":"done"}));
    }
    let id = s.messages.last().unwrap().id.clone();
    let toggle = json!({"op":"message","id":id,"field":"done"});
    s.apply(toggle.clone()).unwrap();
    assert!(s.job(&job).unwrap().follow_up.is_empty());
    s.apply(toggle).unwrap();
    assert_eq!(s.job(&job).unwrap().follow_up, "2099-03-01 09:30:00");
}

#[test]
fn pending_check_in_cannot_be_reactivated_after_confirmation() {
    let (mut s, job, _) = fixture();
    let packet = Packet {
        id: uid(),
        job: job.clone(),
        doc: "fixture".into(),
        ..Default::default()
    };
    s.files.push(Document {
        id: packet.doc.clone(),
        ..Default::default()
    });
    let j = s.job_mut(&job).unwrap();
    j.doc = packet.doc.clone();
    j.pending_doc = packet.doc.clone();
    j.pending = packet.id.clone();
    j.stage = "结果待核实".into();
    s.packets.push(packet.clone());
    s.validate().unwrap();
    let mut follow = json!({"op":"track_follow","id":job,"note":"核实回执","due":"2099-01-03T12:00","previous":""});
    s.apply(follow.clone()).unwrap();
    let id = s.messages.last().unwrap().id.clone();
    s.confirm(&job, "官网", "确认测试回执", "2024-04-01 12:00")
        .unwrap();
    // A restore can put the backdated receipt before the pending reminder.
    s.messages.reverse();
    follow["previous"] = json!(id);
    unchanged_on_error(&mut s, follow);
    let toggle = json!({"op":"message","id":id,"field":"done"});
    if !s.messages.iter().find(|m| m.id == id).unwrap().done {
        s.apply(toggle.clone()).unwrap();
    }
    unchanged_on_error(&mut s, toggle);
    let j = s.job(&job).unwrap();
    assert_eq!(j.confirmed, "2024-04-01 12:00:00");
    assert_eq!(j.sent_packet, packet.id);
    assert_eq!(j.sent_doc, packet.doc);
    assert!(j.pending.is_empty());
    assert_eq!(j.stage, "已投递");
    assert_eq!(s.confirmed(), 1);
    s.validate().unwrap();
}

#[test]
fn a_second_receipt_does_not_cancel_a_post_confirmation_follow_up() {
    let (mut s, job, _) = confirmed();
    let mut follow = json!({"op":"track_follow","id":job,"note":"核对面试安排","due":"2099-01-03T12:00","previous":""});
    s.apply(follow.clone()).unwrap();
    // The pre-module key has no submission snapshot in its suffix.
    s.messages.last_mut().unwrap().key = format!("track:follow:{}", uid());
    let id = s.messages.last().unwrap().id.clone();
    s.confirm(&job, "邮件", "另一份历史回执", "2024-03-31 10:00")
        .unwrap();
    follow["previous"] = json!(id);
    follow["due"] = json!("2099-01-04T12:00");
    s.apply(follow).unwrap();
    unchanged_on_error(&mut s, json!({"op":"message","id":id,"field":"done"}));
    assert_eq!(s.messages.last().unwrap().due, "2099-01-04 12:00:00");
    assert_eq!(s.job(&job).unwrap().confirmed, "2024-04-01 12:00:00");
    assert_eq!(s.confirmed(), 1);
}

#[test]
fn legacy_stage_uses_the_live_mail_and_requires_an_unchanged_binding() {
    let (mut s, job, mail) = confirmed();
    let mut stale = s.messages[0].clone();
    stale.at = "2024-04-10 12:00:00".into();
    s.messages[0].job = job.clone();
    let mut req = decision(&job, &mail);
    assert!(crate::tracking::stage(&mut s, &job, &req, Some(&stale)).is_err());
    req["bound"] = json!(job);
    crate::tracking::stage(&mut s, &job, &req, Some(&stale)).unwrap();
    assert_eq!(s.messages.last().unwrap().at, s.messages[0].at);
    assert!(s.messages[0].done);
    unchanged_on_error(
        &mut s,
        json!({
            "op":"stage","id":job,"stage":"筛选中","expected":"已投递","note":"旧页面记录","due":""
        }),
    );
}

#[test]
fn out_of_order_history_keeps_the_latest_same_stage_appointment() {
    let (mut s, job, _) = confirmed();
    for day in ["01", "02"] {
        s.apply(json!({
            "op":"stage","id":job,"stage":"面试中","note":"已核实改期",
            "due":format!("2099-02-{day}T10:00")
        }))
        .unwrap();
        s.messages.last_mut().unwrap().at = format!("2024-05-{day} 08:00:00");
    }
    let n = s.messages.len();
    s.messages.swap(n - 1, n - 2);
    let current = s.messages[n - 2].id.clone();
    let old = s.messages[n - 1].id.clone();
    let toggle = json!({"op":"message","id":current,"field":"done"});
    s.apply(toggle.clone()).unwrap();
    unchanged_on_error(&mut s, json!({"op":"message","id":old,"field":"done"}));
    s.apply(toggle).unwrap();
    assert_eq!(s.job(&job).unwrap().follow_up, "2099-02-02 10:00:00");
}
