use crate::{domain::*, feeds::check_web_link};
use chrono::NaiveDateTime;
use serde_json::{json, Value};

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
    pub fn confirmed(&self) -> usize {
        self.jobs.iter().filter(|j| !j.confirmed.is_empty()).count()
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
    pub fn signature(&self, id: &str) -> Res<String> {
        let j = self.job(id)?;
        let d = self.doc(&j.doc)?;
        let input = json!([
            j.id,
            j.version,
            j.company,
            j.title,
            j.city,
            j.source,
            j.source_kind,
            j.progress_url,
            j.channel,
            j.recipient,
            j.subject,
            j.body,
            j.salary,
            j.pay,
            j.jd,
            j.batch,
            j.notes,
            j.direction,
            j.source_ok,
            j.qualification_ok,
            j.deadline,
            d.id,
            d.digest,
            d.name,
            d.size,
            self.mailbox,
            self.rules
        ]);
        Ok(hash(
            &serde_json::to_vec(&input).map_err(|_| "材料摘要生成失败")?,
        ))
    }
    pub fn blockers(&self, j: &Job) -> Vec<String> {
        let mut a = vec![];
        if !j.confirmed.is_empty() {
            a.push("已投过，禁止重复发送".into())
        }
        if !j.pending.is_empty() {
            a.push("结果待核实，禁止重复发起".into())
        }
        if j.archived {
            a.push("已归档".into())
        }
        if !j.check.hard.is_empty() {
            a.extend(j.check.hard.clone())
        }
        if crate::risk::suspended(self, j) {
            a.push("此岗位因招聘风险暂停，请先核对风险来源并复核".into())
        }
        if j.jd.trim().is_empty() {
            a.push("缺少岗位要求".into())
        }
        if j.source.is_empty() || !j.source_ok {
            a.push("未确认最新官方来源".into())
        }
        if !j.qualification_ok {
            a.push("学历、专业、届别和个人情况尚未核实".into())
        }
        if !j.deadline.is_empty() && j.deadline < now() {
            a.push("报名时间已过".into())
        }
        if self.doc(&j.doc).is_err() {
            a.push("尚未绑定简历".into())
        }
        if j.channel == "mail" {
            if !valid_email(&j.recipient) || j.subject.trim().is_empty() || j.body.trim().is_empty()
            {
                a.push("邮件收件人、主题或正文不完整".into())
            }
            if !valid_email(&self.mailbox) {
                a.push("未配置本人发件邮箱".into())
            }
        }
        if self.mode != "review" && self.mode != "manual" {
            a.push("全托管尚未授权".into())
        }
        a
    }
    pub fn approve(&mut self, id: &str, sig: &str) -> Res<()> {
        let issues = self.blockers(self.job(id)?);
        if !issues.is_empty() {
            return Err(issues.join(" · "));
        }
        if self.signature(id)? != sig {
            return Err("材料发生变化，须重新审核".into());
        }
        let j = self.job_mut(id)?;
        j.approval = sig.into();
        j.approved_at = now();
        self.event(id, "审核通过", "只批准当前版本，尚未提交", sig);
        Ok(())
    }
    pub fn can_dispatch(&self, id: &str) -> bool {
        self.job(id).is_ok_and(|j| {
            !j.approval.is_empty()
                && self.blockers(j).is_empty()
                && self.signature(id).is_ok_and(|s| s == j.approval)
        })
    }
    fn packet(&self, id: &str, sig: &str) -> Res<Packet> {
        let j = self.job(id)?;
        Ok(Packet {
            id: uid(),
            job: id.into(),
            company: j.company.clone(),
            city: j.city.clone(),
            title: j.title.clone(),
            when: now(),
            hash: sig.into(),
            doc: j.doc.clone(),
            channel: j.channel.clone(),
            target: if j.channel == "mail" {
                j.recipient.clone()
            } else {
                j.source.clone()
            },
            subject: j.subject.clone(),
            body: j.body.clone(),
            jd: j.jd.clone(),
        })
    }
    pub fn begin_dispatch(&mut self, id: &str, channel: &str, sig: &str) -> Res<Packet> {
        if !self.can_dispatch(id) || self.job(id)?.channel != channel || self.signature(id)? != sig
        {
            return Err("未通过本次材料审核，或已发起过该操作".into());
        }
        let packet = self.packet(id, sig)?;
        self.packets.push(packet.clone());
        let j = self.job_mut(id)?;
        j.pending = packet.id.clone();
        j.pending_doc = j.doc.clone();
        j.unapprove();
        j.stage = "结果待核实".into();
        j.check.level = "pending".into();
        self.event(id, "发起提交", "等待渠道凭证，禁止自动重试", sig);
        Ok(packet)
    }
    pub fn confirm(&mut self, id: &str, via: &str, proof: &str, at: &str) -> Res<()> {
        limit(proof, 4, 2500, "回执文字或编号")?;
        limit(via, 1, 80, "证据来源")?;
        let at = canonical_date(at)?;
        if at > now() {
            return Err("投递时间不能晚于现在".into());
        }
        let key = hash(format!("{id}:{via}:{}", proof.trim()).as_bytes());
        if self.messages.iter().any(|m| m.key == key) {
            return Ok(());
        }
        let j = self.job(id)?.clone();
        if j.confirmed.is_empty() {
            let packet = if j.pending.is_empty() {
                let p = self.packet(id, &self.signature(id).unwrap_or_default())?;
                self.packets.push(p.clone());
                p.id
            } else {
                j.pending.clone()
            };
            let x = self.job_mut(id)?;
            x.sent_doc = if x.pending_doc.is_empty() {
                x.doc.clone()
            } else {
                x.pending_doc.clone()
            };
            x.confirmed = at.clone();
            x.sent_packet = packet;
            x.pending.clear();
            x.pending_doc.clear();
            x.unapprove();
            x.check.level = "submitted".into();
            if x.stage.is_empty() || x.stage == "结果待核实" {
                x.stage = "已投递".into();
            }
        }
        self.messages.push(Entry {
            id: uid(),
            job: id.into(),
            at,
            via: via.into(),
            title: "已核实投递回执".into(),
            body: proof.trim().into(),
            kind: "receipt".into(),
            key,
            read: true,
            ..Default::default()
        });
        self.event(id, "核实回执", via, "");
        Ok(())
    }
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
    pub fn clear_approvals(&mut self) {
        for j in &mut self.jobs {
            if !j.approval.is_empty() {
                j.unapprove()
            }
            j.refresh(&self.rules)
        }
    }
    pub fn apply(&mut self, v: Value) -> Res<()> {
        let op = get(&v, "op")?;
        let id = v["id"].as_str().unwrap_or("");
        match op {
            "create" => {
                self.add_job(load(&v, "job")?)?;
            }
            "edit" => self.update_job(load(&v, "job")?)?,
            "bind" => self.bind(id, get(&v, "doc")?)?,
            "check" => {
                let j = self.job_mut(id)?;
                if !j.pending.is_empty() || !j.confirmed.is_empty() {
                    return Err("该岗位已发起过提交".into());
                }
                if check_web_link(&j.source).is_err() {
                    return Err("需先补全官网 HTTPS 网址".into());
                }
                j.source_ok = load(&v, "source_ok")?;
                j.qualification_ok = load(&v, "qualification_ok")?;
                j.unapprove();
                self.job_mut(id)?.filed_at = now();
                self.event(id, "更新核实情况", "来源与资格由本人核对", "");
            }
            "approve" => self.approve(id, get(&v, "sig")?)?,
            "unapprove" => {
                self.job_mut(id)?.unapprove();
                self.event(id, "撤回审核", "不影响已经发出的申请", "");
            }
            "confirm" => self.confirm(id, get(&v, "via")?, get(&v, "proof")?, get(&v, "at")?)?,
            "unsent" => {
                let note = get(&v, "note")?;
                limit(note, 4, 1000, "确认未投递的依据")?;
                let j = self.job_mut(id)?;
                if j.pending.is_empty() || !j.confirmed.is_empty() {
                    return Err("该申请不在待核实状态".into());
                }
                j.pending.clear();
                j.pending_doc.clear();
                j.stage.clear();
                j.source_ok = false;
                j.unapprove();
                crate::tracking::close_follow(self, id);
                self.event(id, "确认未投出", note, "");
            }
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
            "managed_preview" => {
                let p: Managed = load(&v, "settings")?;
                if !(1..=50).contains(&p.limit)
                    || !(1..=30).contains(&p.days)
                    || p.minimum > 1_000_000
                {
                    return Err("每轮 1 到 50 份，核实有效期 1 到 30 天，请检查薪资".into());
                }
                text_check(&p.companies, 5000)?;
                self.managed = p;
                self.event("", "调整全托管演练条件", "不授予发送权限或改变模式", "");
            }
            "mode" => {
                let mode = get(&v, "mode")?;
                if !["review", "manual"].contains(&mode) {
                    return Err("全托管须另行核准，当前版本只支持演练".into());
                }
                self.mode = mode.into();
                self.clear_approvals();
                self.event("", "运行模式变更", mode, "");
            }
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
            if !j.sent_packet.is_empty()
                && !self
                    .packets
                    .iter()
                    .any(|p| p.id == j.sent_packet && p.job == j.id)
            {
                return Err("历史投递材料关联无效".into());
            }
        }
        for m in &self.messages {
            if !m.job.is_empty() {
                self.job(&m.job)?;
            }
        }
        for p in &self.packets {
            self.job(&p.job)?;
            if !p.doc.is_empty() {
                self.doc(&p.doc)?;
            }
        }
        Ok(())
    }
}
impl Workspace {
    pub fn simulate(&self, mail_ready: bool) -> Vec<Projection> {
        let spec = &self.managed;
        let since = (chrono::Local::now() - chrono::Duration::days(spec.days.clamp(1, 30) as i64))
            .format("%Y-%m-%d %H:%M:%S")
            .to_string();
        let mut used = 0;
        let allowed: std::collections::HashSet<_> = spec
            .companies
            .split(['，', '、', ',', ';', '；', '\n'])
            .map(normalize)
            .filter(|s| !s.is_empty())
            .collect();
        self.jobs
            .iter()
            .map(|j| {
                let mut reasons = self.blockers(j);
                let mut route = if !j.pending.is_empty() {
                    "核实回执"
                } else if !j.confirmed.is_empty() {
                    "只跟进"
                } else if j.archived || !j.check.hard.is_empty() {
                    "排除"
                } else {
                    ""
                };
                if route.is_empty() {
                    if !allowed.contains(&normalize(&j.company)) {
                        reasons.push("不在指定公司名单中".into())
                    }
                    if j.salary == 0 || j.salary < spec.minimum.max(self.rules.floor) {
                        reasons.push("固定月薪未知或低于下限".into())
                    }
                    if j.source_ok && (j.filed_at < since || j.filed_at > now()) {
                        reasons.push("官网核实已过期".into())
                    }
                    if j.channel == "web" {
                        reasons.push("官网需本人完成网申".into())
                    } else if !mail_ready {
                        reasons.push("发件邮箱未连接".into())
                    }
                    if reasons.is_empty() {
                        if used >= spec.limit {
                            route = "超出上限";
                            reasons.push("本轮名额已用完".into())
                        } else {
                            route = "模拟通过";
                            used += 1;
                        }
                    } else {
                        route = "转为人工"
                    }
                }
                Projection {
                    route: route.into(),
                    reasons,
                }
            })
            .collect()
    }
}
