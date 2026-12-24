//! M06 owns follow-ups and progress. Only M05 can confirm a submission.
//! Mail is a lead until the user verifies the relevant application and progress.
//! Follow-up check-ins live separately from appointments on progress updates.
use crate::{
    domain::*,
    policy::{canonical_date, limit},
};
use serde_json::Value;
use std::collections::HashSet;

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
const MAIL: &str = "track:mail:";

fn finished(stage: &str) -> bool {
    matches!(stage, "已拒绝" | "已撤回" | "流程结束")
}

// Keep the UI's local-id link. A restored workspace can have more than one
// local id for the same external message, even though new imports deduplicate.
fn mail_progress<'a>(s: &'a Workspace, mail: &Entry) -> Option<&'a Entry> {
    let mut ids = HashSet::from([mail.id.as_str()]);
    if !mail.key.is_empty() {
        ids.extend(
            s.messages
                .iter()
                .filter(|m| m.kind == "mail" && m.key == mail.key)
                .map(|m| m.id.as_str()),
        );
    }
    s.messages.iter().find(|m| {
        m.kind == "progress" && m.key.strip_prefix(MAIL).is_some_and(|id| ids.contains(id))
    })
}

pub(crate) fn stage(s: &mut Workspace, job: &str, req: &Value, mail: Option<&Entry>) -> Res<()> {
    // Keep the old signature, but never trust a caller's copy of the mail.
    // All mail-backed updates must pass the same binding and review checks.
    if let Some(m) = mail {
        if get(req, "job")? != job || get(req, "stage")?.is_empty() {
            return Err("请核对邮件对应的岗位及进度".into());
        }
        return review_mail(s, &m.id, req);
    }
    record_stage(s, job, req, None)
}

fn record_stage(s: &mut Workspace, job: &str, req: &Value, mail: Option<&Entry>) -> Res<()> {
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
    let current = j.stage.as_str();
    if (mail.is_some() || req.get("expected").is_some()) && current != get(req, "expected")? {
        return Err("进度已变更，请重新核实".into());
    }
    if let Some(m) = mail {
        let rank = |x: &str| STAGES.iter().position(|v| *v == x);
        if finished(current)
            || rank(current).is_none()
            || stage == "已投递"
            || rank(stage) < rank(current)
        {
            return Err("这封邮件与现有进度冲突。可仅关联原信，核实后手动修正进度".into());
        }
        // The inbox can be imported in any order. A same-second tie cannot
        // prove which appointment supersedes the other. Manual edits remain possible.
        let at = canonical_date(&m.at)?;
        if at < j.confirmed
            || at > now()
            || s.messages
                .iter()
                .any(|x| x.job == job && x.kind == "progress" && x.at >= at)
        {
            return Err("邮件时间未晚于已有进度或日期异常，请仅关联原信".into());
        }
        if !next.is_empty() && next <= now() {
            return Err("提醒时间应晚于当前时间".into());
        }
        event.key = format!("{MAIL}{}", m.id);
        event.at = at;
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
    if req["verified"] != true || get(req, "id")? != id {
        return Err("请核对邮件原文、发件人及对应岗位".into());
    }
    let job = get(req, "job")?;
    s.job(job)?;
    let idx = s
        .messages
        .iter()
        .position(|m| m.id == id && m.kind == "mail")
        .ok_or("找不到邮件")?;
    let m = &s.messages[idx];
    if m.done || m.job != get(req, "bound")? || (!m.job.is_empty() && m.job != job) {
        return Err("邮件已办结或关联变更，请回消息中心核实".into());
    }
    let change_stage = !get(req, "stage")?.is_empty();
    if let Some(progress) = mail_progress(s, m) {
        if change_stage || progress.job != job {
            return Err("这封邮件已登记进度，请核对原岗位及进度记录".into());
        }
    }
    if change_stage {
        let source = m.clone();
        record_stage(s, job, req, Some(&source))?;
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
    close_reminders(&mut s.messages, job);
}

fn close_reminders(messages: &mut [Entry], job: &str) {
    for m in messages {
        if m.job == job && m.key.starts_with(FOLLOW) {
            m.done = true;
        }
    }
}

// Created time orders the history. The append position breaks ties for two
// explicit actions in one second, never the due date of the appointment.
fn superseded(s: &Workspace, idx: usize, matches: impl Fn(&Entry) -> bool) -> bool {
    let m = &s.messages[idx];
    s.messages
        .iter()
        .enumerate()
        .any(|(i, x)| x.job == m.job && matches(x) && (&x.at, i) > (&m.at, idx))
}

// Retain the existing prefix for the inbox. A reminder is tied to one attempt
// and phase, including after an unsent decision or a reordered restore.
fn follow_prefix(j: &Job) -> String {
    if j.confirmed.is_empty() {
        format!("{FOLLOW}pending:{}:", j.pending)
    } else {
        format!("{FOLLOW}confirmed:{}:", j.sent_packet)
    }
}

fn current_follow(s: &Workspace, j: &Job, idx: usize) -> bool {
    let Some(suffix) = s.messages[idx].key.strip_prefix(FOLLOW) else {
        return false;
    };
    let same_attempt = if suffix.contains(':') {
        s.messages[idx].key.starts_with(&follow_prefix(j))
    } else {
        // Legacy keys only held a UUID. The first appended receipt marks
        // confirmation, even if the receipt itself was backdated.
        j.confirmed.is_empty()
            || s.messages
                .iter()
                .position(|m| m.job == j.id && m.kind == "receipt")
                .is_none_or(|receipt| idx > receipt)
    };
    same_attempt && !superseded(s, idx, |m| m.key.starts_with(FOLLOW))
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
    let mut active = s
        .messages
        .iter()
        .enumerate()
        .filter(|(_, m)| m.job == job && !m.done && m.key.starts_with(FOLLOW));
    let previous = active.next();
    if previous.map(|(_, m)| m.id.as_str()).unwrap_or("") != get(req, "previous")?
        || active.next().is_some()
        || previous.is_some_and(|(idx, _)| !current_follow(s, j, idx))
    {
        return Err("跟进安排已更新，请重新查看或先办结旧提醒".into());
    }
    let prev = s.messages.len();
    let key = format!("{}{}", follow_prefix(j), uid());
    if !s.add_message(Entry {
        job: job.into(),
        title: note.into(),
        via: "投递追踪".into(),
        kind: "reminder".into(),
        due,
        key,
        read: true,
        ..Default::default()
    })? {
        return Err("提醒已登记".into());
    }
    close_reminders(&mut s.messages[..prev], job);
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
    if field == "bind" && (follow || (m.kind == "mail" && mail_progress(s, m).is_some())) {
        return Err("已登记的跟进提醒或进度依据不能转移岗位".into());
    }
    if field != "done" {
        return Ok(());
    }
    // Both directions of a progress toggle write Job.follow_up. An old
    // appointment-free update can still be open after the next stage is set.
    if m.kind == "progress" {
        let j = s.job(&m.job)?;
        if j.confirmed.is_empty()
            || j.stage != m.title
            || superseded(s, idx, |x| x.kind == "progress")
            || (m.done && !j.follow_up.is_empty())
            || (!m.done && j.follow_up != m.due)
        {
            return Err("旧进度不能更改当前日程，请查看最新进度".into());
        }
    } else if follow && m.done {
        let j = s.job(&m.job)?;
        if finished(&j.stage)
            || (j.pending.is_empty() && j.confirmed.is_empty())
            || s.messages
                .iter()
                .any(|x| x.job == m.job && !x.done && x.key.starts_with(FOLLOW))
            || !current_follow(s, j, idx)
        {
            return Err("旧安排已被替代，请按最新情况新建提醒".into());
        }
    }
    Ok(())
}

impl Workspace {
    pub fn add_message(&mut self, mut m: Entry) -> Res<bool> {
        if !m.key.is_empty() {
            if let Some(existing) = self.messages.iter_mut().find(|x| x.key == m.key) {
                crate::mailbox::supplement_header(existing, m)?;
                return Ok(false);
            }
        }
        if !m.job.is_empty() {
            self.job(&m.job)?;
        }
        limit(&m.title, 1, 300, "消息标题")?;
        limit(&m.body, 0, 12000, "正文")?;
        if m.at.is_empty() {
            m.at = now()
        } else {
            m.at = canonical_date(&m.at)?
        }
        if !m.due.is_empty() {
            m.due = canonical_date(&m.due)?;
        }
        m.id = uid();
        if m.key.is_empty() {
            m.key = m.id.clone()
        }
        self.messages.push(m);
        Ok(true)
    }
}

#[cfg(test)]
mod tests;
