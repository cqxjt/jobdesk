use crate::{domain::*, feeds::check_web_link, modules::applications};
use chrono::NaiveDateTime;
use serde_json::Value;

pub(crate) fn canonical_date(raw: &str) -> Res<String> {
    let input = raw.replace('T', " ");
    for fmt in ["%Y-%m-%d %H:%M:%S", "%Y-%m-%d %H:%M"] {
        if let Ok(t) = NaiveDateTime::parse_from_str(&input, fmt) {
            return Ok(t.format("%Y-%m-%d %H:%M:%S").to_string());
        }
    }
    Err("时间格式请使用 年-月-日 时:分".into())
}
pub(crate) fn limit(val: &str, min: usize, max: usize, key: &str) -> Res<()> {
    if val.trim().chars().count() < min {
        return Err(format!("请补充{key}"));
    }
    text_check(val, max)
}
pub fn valid_email(s: &str) -> bool {
    !s.trim().is_empty()
        && s.len() <= 254
        && !s.contains(['\r', '\n', '<', '>', ' ', ',', ';'])
        && s.parse::<lettre::Address>().is_ok()
}
fn checked_job(j: &mut Job) -> Res<()> {
    j.company = j.company.trim().to_owned();
    j.title = j.title.trim().to_owned();
    limit(&j.company, 1, 120, "公司")?;
    limit(&j.title, 1, 160, "岗位")?;
    for v in [
        &j.city,
        &j.recipient,
        &j.subject,
        &j.batch,
        &j.direction,
        &j.source_kind,
        &j.source_date,
        &j.pay,
    ] {
        text_check(v, 350)?
    }
    for v in [&j.notes, &j.body, &j.jd] {
        text_check(v, 18000)?
    }
    for uri in [&j.source, &j.progress_url] {
        if !uri.is_empty() {
            check_web_link(uri)?;
        }
    }
    if j.channel.is_empty() {
        j.channel = "web".into()
    }
    if !["web", "mail"].contains(&j.channel.as_str()) {
        return Err("不支持的投递渠道".into());
    }
    if j.subject.contains(['\n', '\r'])
        || j.company.contains(['\n', '\r'])
        || j.title.contains(['\n', '\r'])
    {
        return Err("名称或主题包含不可用的换行符".into());
    }
    if !j.recipient.is_empty() && !valid_email(&j.recipient) {
        return Err("请核对唯一的收件邮箱".into());
    }
    if !j.deadline.is_empty() {
        j.deadline = canonical_date(&j.deadline)?
    }
    Ok(())
}
impl Workspace {
    pub fn job(&self, id: &str) -> Res<&Job> {
        self.jobs
            .iter()
            .find(|j| j.id == id)
            .ok_or("未找到岗位".into())
    }
    pub fn job_mut(&mut self, id: &str) -> Res<&mut Job> {
        self.jobs
            .iter_mut()
            .find(|j| j.id == id)
            .ok_or("未找到岗位".into())
    }
    pub fn doc(&self, id: &str) -> Res<&Document> {
        self.files
            .iter()
            .find(|j| j.id == id)
            .ok_or("请先绑定投递材料".into())
    }
    pub fn event(&mut self, job: &str, what: &str, detail: &str, sig: &str) {
        self.audit.push(Event {
            at: now(),
            what: what.into(),
            job: job.into(),
            detail: detail.into(),
            hash: sig.into(),
        });
    }
    pub(crate) fn add_manual_job(&mut self, j: Job) -> Res<String> {
        if !crate::catalog::evidence::formal_code(&j).is_empty() {
            return Err("手工登记不能指定公告原文编号，请从已核对的公告导入".into());
        }
        self.add_job(j)
    }
    pub fn add_job(&mut self, mut j: Job) -> Res<String> {
        checked_job(&mut j)?;
        if self.jobs.iter().any(|x| x.duplicate(&j)) {
            return Err("库里已有同一公司、岗位和城市的记录，请检查历史或归档".into());
        }
        let id = uid();
        j.id = id.clone();
        j.edited = now();
        j.added = j.edited.clone();
        j.version = 1;
        if j.origin.is_empty() {
            j.origin = "手动添加".into()
        }
        j.pending.clear();
        j.pending_doc.clear();
        j.approval.clear();
        j.approved_at.clear();
        j.source_ok = false;
        j.qualification_ok = false;
        j.confirmed.clear();
        j.sent_doc.clear();
        j.sent_packet.clear();
        j.stage.clear();
        j.doc.clear();
        j.archived = false;
        j.follow_up.clear();
        j.filed_at.clear();
        j.date_only = false;
        j.refresh(&self.rules);
        self.jobs.push(j);
        Ok(id)
    }
    pub fn update_job(&mut self, mut incoming: Job) -> Res<()> {
        checked_job(&mut incoming)?;
        let old = self.job(&incoming.id)?.clone();
        if !old.confirmed.is_empty() || !old.pending.is_empty() {
            return Err("已提交或结果未明，原投递记录只读".into());
        }
        if incoming.version != old.version {
            return Err("记录已更新，请返回重开".into());
        }
        // The editor may omit the origin. Only the stored, matched row can
        // distinguish two otherwise identical openings on the same notice.
        incoming.origin.clone_from(&old.origin);
        if self
            .jobs
            .iter()
            .any(|x| x.id != old.id && x.duplicate(&incoming))
        {
            return Err("已存在相同岗位".into());
        }
        let mut j = Job {
            company: incoming.company,
            title: incoming.title,
            city: incoming.city,
            direction: incoming.direction,
            jd: incoming.jd,
            source: incoming.source,
            progress_url: incoming.progress_url,
            salary: incoming.salary,
            pay: incoming.pay,
            channel: incoming.channel,
            recipient: incoming.recipient,
            subject: incoming.subject,
            body: incoming.body,
            batch: incoming.batch,
            source_kind: incoming.source_kind,
            deadline: incoming.deadline,
            source_date: incoming.source_date,
            notes: incoming.notes,
            ..old
        };
        let id = j.id.clone();
        j.unapprove();
        j.source_ok = false;
        j.qualification_ok = false;
        j.refresh(&self.rules);
        *self.job_mut(&id)? = j;
        self.event(&id, "更新岗位", "重新核实条件与投递材料", "");
        Ok(())
    }
    pub fn bind(&mut self, id: &str, doc: &str) -> Res<()> {
        self.doc(doc)?;
        let rules = self.rules.clone();
        let j = self.job_mut(id)?;
        if !j.confirmed.is_empty() || !j.pending.is_empty() {
            return Err("历史与待核实附件不能替换，生成的新稿只保存到简历库".into());
        }
        if j.doc == doc {
            return Ok(());
        }
        j.doc = doc.into();
        j.unapprove();
        j.refresh(&rules);
        self.event(id, "选择材料", "旧版本保留，原审核失效", "");
        Ok(())
    }
    pub fn apply(&mut self, v: Value) -> Res<()> {
        let op = get(&v, "op")?;
        let id = v["id"].as_str().unwrap_or("");
        match op {
            "create" => {
                self.add_manual_job(load(&v, "job")?)?;
            }
            "edit" => self.update_job(load(&v, "job")?)?,
            "bind" => self.bind(id, get(&v, "doc")?)?,
            "check" => applications::check(
                self,
                id,
                load(&v, "source_ok")?,
                load(&v, "qualification_ok")?,
            )?,
            "approve" => self.approve(id, get(&v, "sig")?)?,
            "unapprove" => applications::unapprove(self, id)?,
            "confirm" => self.confirm(id, get(&v, "via")?, get(&v, "proof")?, get(&v, "at")?)?,
            "unsent" => applications::unsent(
                self,
                id,
                v["packet"].as_str().unwrap_or_default(),
                get(&v, "note")?,
            )?,
            "stage" => crate::tracking::stage(self, id, &v, None)?,
            "track_mail" => crate::tracking::review_mail(self, id, &v)?,
            "track_follow" => crate::tracking::follow(self, id, &v)?,
            "archive" => {
                let j = self.job_mut(id)?;
                if !j.pending.is_empty() {
                    return Err("请先核实投递结果".into());
                }
                j.archived = !j.archived;
                j.unapprove();
                self.event(id, "调整归档", "保留材料与投递历史", "");
            }
            "note" => {
                let mut m: Entry = load(&v, "entry")?;
                m.via = "手工登记".into();
                m.read = true;
                m.kind = "note".into();
                m.key.clear();
                self.add_message(m)?;
            }
            "message" => {
                let field = get(&v, "field")?;
                let job = v["job"].as_str().unwrap_or("");
                if field == "bind" && !job.is_empty() {
                    self.job(job)?;
                }
                crate::tracking::guard_message(self, id, field)?;
                let m = self
                    .messages
                    .iter_mut()
                    .find(|x| x.id == id)
                    .ok_or("没有此消息")?;
                match field {
                    "read" => m.read = !m.read,
                    "done" => {
                        m.done = !m.done;
                        if m.done {
                            m.read = true
                        }
                    }
                    "bind" if m.kind != "receipt" && m.kind != "progress" => m.job = job.into(),
                    _ => return Err("此操作不适用".into()),
                }
                if field == "done" && m.kind == "progress" {
                    let target = m.job.clone();
                    let due = if m.done { String::new() } else { m.due.clone() };
                    self.job_mut(&target)?.follow_up = due;
                }
            }
            "rules" => {
                let r: Rules = load(&v, "rules")?;
                if r.year < 1990 || r.year > 2100 || r.floor > 1_000_000 {
                    return Err("请核对年份和薪资".into());
                }
                if r != self.rules {
                    self.rule_history.push((now(), self.rules.clone()));
                    self.rules = r;
                    self.clear_approvals();
                    self.event("", "偏好已更新", "保留历史版本，待发送材料重新审核", "")
                }
            }
            "owner" => {
                let p: Owner = load(&v, "owner")?;
                if serde_json::to_vec(&p).map_err(|_| "资料格式无效")?.len() > 48000 {
                    return Err("个人资料过长".into());
                }
                self.owner = p;
                self.event("", "个人资料已更新", "已生成的版本保持不变", "");
            }
            "managed_preview" => applications::managed_preview(self, load(&v, "settings")?)?,
            "mode" => applications::mode(self, get(&v, "mode")?)?,
            "dismiss" => {
                let a = self
                    .proposals
                    .iter_mut()
                    .find(|x| x.id == id)
                    .ok_or("没有该修改建议")?;
                a.resolved = true;
            }
            "feed" => {
                let mut f: Feed = load(&v, "feed")?;
                check_web_link(&f.url)?;
                limit(&f.name, 1, 80, "来源名称")?;
                if self.feeds.iter().any(|x| x.url == f.url) {
                    return Err("已存在同一来源".into());
                }
                f.id = uid();
                f.success.clear();
                f.last.clear();
                f.state = "未读取".into();
                self.feeds.push(f);
            }
            "toggle_feed" => {
                let f = self
                    .feeds
                    .iter_mut()
                    .find(|x| x.id == id)
                    .ok_or("来源不存在")?;
                f.active = !f.active;
            }
            "drop_feed" => self.feeds.retain(|x| x.id != id),
            _ => return Err("无效操作，未进行任何提交".into()),
        }
        for j in &mut self.jobs {
            j.refresh(&self.rules)
        }
        Ok(())
    }
    pub fn validate(&self) -> Res<()> {
        if self.version != 1 || !["manual", "review"].contains(&self.mode.as_str()) {
            return Err("数据版本或运行模式不兼容，保留原库".into());
        }
        if self.jobs.len() > 10000 || self.files.len() > 5000 || self.messages.len() > 100000 {
            return Err("记录过多，无法安全恢复".into());
        }
        for j in &self.jobs {
            for d in [&j.doc, &j.sent_doc, &j.pending_doc] {
                if !d.is_empty() {
                    self.doc(d)?;
                }
            }
        }
        for m in &self.messages {
            if !m.job.is_empty() {
                self.job(&m.job)?;
            }
        }
        applications::validate(self)
    }
}
