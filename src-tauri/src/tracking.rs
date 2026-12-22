//! Mail is a lead until the user verifies the relevant application and progress.
//! Follow-up check-ins live separately from appointments on progress updates.
use crate::{
    domain::*,
    policy::{canonical_date, limit},
};
use serde_json::Value;

const STAGES: [&str; 8] = [
    "已投递",
    "筛选中",
    "测评中",
    "面试中",
    "收到录用",
    "已拒绝",
    "已撤回",
    "流程结束",
];
const FOLLOW: &str = "track:follow:";

fn finished(stage: &str) -> bool {
    matches!(stage, "已拒绝" | "已撤回" | "流程结束")
}
fn mail_event(id: &str) -> String {
    format!("track:mail:{id}")
}

pub(crate) fn stage(s: &mut Workspace, job: &str, req: &Value, mail: Option<&Entry>) -> Res<()> {
    let stage = get(req, "stage")?;
    let note = get(req, "note")?.trim();
    let due = get(req, "due")?;
    if !STAGES.contains(&stage) {
        return Err("未知进度".into());
    }
    limit(note, 2, 1800, "进度依据")?;
    let j = s.job(job)?;
    if j.confirmed.is_empty() {
        return Err("请先登记投递凭证".into());
    }
    let next = if due.is_empty() {
        String::new()
    } else {
        canonical_date(due)?
    };
    let mut event = Entry {
        job: job.into(),
        via: "本人核对".into(),
        kind: "progress".into(),
        title: stage.into(),
        body: note.into(),
        due: next.clone(),
        read: true,
        ..Default::default()
    };
    if let Some(m) = mail {
        let current = j.stage.as_str();
        if current != get(req, "expected")? {
            return Err("进度已变更，请重新核实".into());
        }
        let rank = |x: &str| STAGES.iter().position(|v| *v == x);
        if finished(current) || rank(stage) < rank(current) {
            return Err("这封邮件与现有进度冲突。可仅关联原信，核实后手动修正进度".into());
        }
        if m.at < j.confirmed
            || m.at > now()
            || s.messages
                .iter()
                .any(|x| x.job == job && x.kind == "progress" && x.at > m.at)
        {
            return Err("邮件早于已有进度或日期异常，请仅关联原信".into());
        }
        if !next.is_empty() && next <= now() {
            return Err("提醒时间应晚于当前时间".into());
        }
        event.key = mail_event(&m.id);
        event.at = m.at.clone();
        event.via = format!("{} · 本人核对", m.via);
    }
    let prev = s.messages.len();
    if !s.add_message(event)? {
        return Err("进度已登记".into());
    }
    for m in &mut s.messages[..prev] {
        if m.job == job && m.kind == "progress" && !m.due.is_empty() {
            m.done = true;
        }
    }
    if finished(stage) {
        close_follow(s, job);
    }
    let j = s.job_mut(job)?;
    j.stage = stage.into();
    j.follow_up = next;
    s.event(job, "进度更新", stage, "");
    Ok(())
}

pub(crate) fn review_mail(s: &mut Workspace, id: &str, req: &Value) -> Res<()> {
    if req["verified"] != true {
        return Err("请核对邮件原文、发件人及对应岗位".into());
    }
    let job = get(req, "job")?;
    s.job(job)?;
    let idx = s
        .messages
        .iter()
        .position(|m| m.id == id && m.kind == "mail")
        .ok_or("找不到邮件")?;
    let m = s.messages[idx].clone();
    if m.done || m.job != get(req, "bound")? || (!m.job.is_empty() && m.job != job) {
        return Err("邮件已办结或关联变更，请回消息中心核实".into());
    }
    if !get(req, "stage")?.is_empty() {
        stage(s, job, req, Some(&m))?;
    } else if !get(req, "due")?.is_empty() {
        return Err("仅关联时请另设跟进提醒".into());
    }
    let m = &mut s.messages[idx];
    m.job = job.into();
    m.done = true;
    m.read = true;
    s.event(job, "核对招聘邮件", "已由本人关联原信", "");
    Ok(())
}

pub(crate) fn close_follow(s: &mut Workspace, job: &str) {
    for m in &mut s.messages {
        if m.job == job && m.key.starts_with(FOLLOW) {
            m.done = true;
        }
    }
}

pub(crate) fn follow(s: &mut Workspace, job: &str, req: &Value) -> Res<()> {
    let j = s.job(job)?;
    if j.pending.is_empty() && j.confirmed.is_empty() || finished(&j.stage) {
        return Err("只给在跟进的申请设置提醒".into());
    }
    let due = canonical_date(get(req, "due")?)?;
    if due <= now() {
        return Err("请选择将来的提醒时间".into());
    }
    let note = get(req, "note")?.trim();
    limit(note, 2, 160, "提醒内容")?;
    let previous = s
        .messages
        .iter()
        .find(|m| m.job == job && !m.done && m.key.starts_with(FOLLOW));
    if previous.map(|m| m.id.as_str()).unwrap_or("") != get(req, "previous")? {
        return Err("跟进安排已更新，请重新查看".into());
    }
    close_follow(s, job);
    s.add_message(Entry {
        job: job.into(),
        title: note.into(),
        via: "投递追踪".into(),
        kind: "reminder".into(),
        due,
        key: format!("{FOLLOW}{}", uid()),
        read: true,
        ..Default::default()
    })?;
    s.event(job, "设置跟进提醒", "保存在今日安排", "");
    Ok(())
}

// The inbox can mark items done, but must not detach the evidence from a
// confirmed update, or resurrect reminders superseded by a new appointment.
pub(crate) fn guard_message(s: &Workspace, id: &str, field: &str) -> Res<()> {
    let Some((idx, m)) = s.messages.iter().enumerate().find(|(_, x)| x.id == id) else {
        return Err("没有此消息".into());
    };
    let follow = m.key.starts_with(FOLLOW);
    if field == "bind" {
        let key = mail_event(id);
        if follow || s.messages.iter().any(|x| x.key == key) {
            return Err("已登记的跟进提醒或进度依据不能转移岗位".into());
        }
    }
    if field == "done" && m.done {
        let later = &s.messages[idx + 1..];
        if (m.kind == "progress" && later.iter().any(|x| x.job == m.job && x.kind == "progress"))
            || (follow
                && (later
                    .iter()
                    .any(|x| x.job == m.job && x.key.starts_with(FOLLOW))
                    || s.job(&m.job).is_ok_and(|j| {
                        finished(&j.stage) || (j.pending.is_empty() && j.confirmed.is_empty())
                    })))
        {
            return Err("旧安排已被替代，请按最新情况新建提醒".into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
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
}
