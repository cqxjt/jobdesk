//! M05 owns approval, the immutable attempt snapshot and verified receipts.
//! The service retains the native confirmation and all channel I/O.
use crate::{
    domain::*,
    feeds::check_web_link,
    policy::{canonical_date, limit, valid_email},
};
use serde_json::json;

#[cfg(test)]
mod tests;

pub(crate) fn check(
    s: &mut Workspace,
    id: &str,
    source_ok: bool,
    qualification_ok: bool,
) -> Res<()> {
    let j = s.job_mut(id)?;
    if !j.pending.is_empty() || !j.confirmed.is_empty() {
        return Err("该岗位已发起过提交".into());
    }
    if check_web_link(&j.source).is_err() {
        return Err("需先补全官网 HTTPS 网址".into());
    }
    j.source_ok = source_ok;
    j.qualification_ok = qualification_ok;
    j.unapprove();
    j.filed_at = now();
    s.event(id, "更新核实情况", "来源与资格由本人核对", "");
    Ok(())
}

pub(crate) fn unapprove(s: &mut Workspace, id: &str) -> Res<()> {
    s.job_mut(id)?.unapprove();
    s.event(id, "撤回审核", "不影响已经发出的申请", "");
    Ok(())
}

pub(crate) fn unsent(s: &mut Workspace, id: &str, packet: &str, note: &str) -> Res<()> {
    if packet.trim().is_empty() {
        return Err("缺少提交编号，请刷新后重新核实本次投递".into());
    }
    let j = s.job(id)?;
    if j.pending != packet || !j.confirmed.is_empty() {
        return Err("待核实的提交已变更，请刷新后重新核实本次投递".into());
    }
    limit(note, 4, 1000, "确认未投递的依据")?;
    verify_link(s, j)?;
    let j = s.job_mut(id)?;
    j.pending.clear();
    j.pending_doc.clear();
    j.stage.clear();
    j.source_ok = false;
    j.unapprove();
    crate::tracking::close_follow(s, id);
    s.event(id, "确认未投出", note, "");
    Ok(())
}

pub(crate) fn managed_preview(s: &mut Workspace, p: Managed) -> Res<()> {
    if !(1..=50).contains(&p.limit) || !(1..=30).contains(&p.days) || p.minimum > 1_000_000 {
        return Err("每轮 1 到 50 份，核实有效期 1 到 30 天，请检查薪资".into());
    }
    text_check(&p.companies, 5000)?;
    s.managed = p;
    s.event("", "调整全托管演练条件", "不授予发送权限或改变模式", "");
    Ok(())
}

pub(crate) fn mode(s: &mut Workspace, mode: &str) -> Res<()> {
    if !["review", "manual"].contains(&mode) {
        return Err("全托管须另行核准，当前版本只支持演练".into());
    }
    s.mode = mode.into();
    s.clear_approvals();
    s.event("", "运行模式变更", mode, "");
    Ok(())
}

// Resolve only the snapshot linked to this job. Earlier attempts remain in
// history after an explicit unsent decision and cannot supply a later receipt.
fn verify_link(s: &Workspace, j: &Job) -> Res<()> {
    let (id, doc) = if !j.pending.is_empty() {
        if !j.confirmed.is_empty() || !j.sent_packet.is_empty() {
            return Err("待核实记录与已投状态冲突".into());
        }
        let doc = if j.pending_doc.is_empty() {
            &j.doc
        } else {
            &j.pending_doc
        };
        if doc.is_empty() {
            return Err("待核实投递缺少材料".into());
        }
        (&j.pending, doc)
    } else if !j.sent_packet.is_empty() {
        if j.confirmed.is_empty() {
            return Err("历史投递缺少确认记录".into());
        }
        (&j.sent_packet, &j.sent_doc)
    } else {
        return Ok(());
    };
    if !s
        .packets
        .iter()
        .any(|p| p.id == *id && p.job == j.id && p.doc == *doc)
    {
        return Err("投递快照与岗位或材料关联无效".into());
    }
    Ok(())
}

pub(crate) fn validate(s: &Workspace) -> Res<()> {
    let mut ids = std::collections::HashSet::new();
    for p in &s.packets {
        if p.id.is_empty() || !ids.insert(&p.id) {
            return Err("投递快照编号缺失或重复".into());
        }
        s.job(&p.job)?;
        if !p.doc.is_empty() {
            s.doc(&p.doc)?;
        }
    }
    for j in &s.jobs {
        verify_link(s, j)?;
    }
    Ok(())
}

impl Workspace {
    pub fn confirmed(&self) -> usize {
        self.jobs.iter().filter(|j| !j.confirmed.is_empty()).count()
    }

    // Keep the v1 order of signed fields for existing reviews and snapshots.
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
        if !j.source_ok || check_web_link(&j.source).is_err() {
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
        if !matches!(j.channel.as_str(), "web" | "mail") {
            a.push("不支持的投递渠道".into())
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
        if j.approval == sig {
            return Err("此版本已经审核通过".into());
        }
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

    /// The service commits this state before opening the site or using mail.
    pub fn begin_dispatch(&mut self, id: &str, channel: &str, sig: &str) -> Res<Packet> {
        let job = self.job(id)?;
        if job.channel != channel || job.approval != sig || !self.can_dispatch(id) {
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
        let via = via.trim();
        let proof = proof.trim();
        let key = hash(format!("{id}:{via}:{proof}").as_bytes());
        // Earlier records may include padding in the source. A replay must
        // abort the transaction, even when the caller changes the timestamp.
        if self.messages.iter().any(|m| {
            m.key == key
                || (m.kind == "receipt"
                    && m.job == id
                    && m.via.trim() == via
                    && m.body.trim() == proof)
        }) {
            return Err("此岗位已登记相同回执".into());
        }
        let j = self.job(id)?;
        verify_link(self, j)?;
        if j.confirmed.is_empty() {
            let packet = if j.pending.is_empty() {
                // An owner may record an external application without a résumé.
                let sig = if j.doc.is_empty() {
                    String::new()
                } else {
                    self.signature(id)?
                };
                let p = self.packet(id, &sig)?;
                let packet_id = p.id.clone();
                self.packets.push(p);
                packet_id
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
            body: proof.into(),
            kind: "receipt".into(),
            key,
            read: true,
            ..Default::default()
        });
        self.event(id, "核实回执", via, "");
        Ok(())
    }

    pub fn clear_approvals(&mut self) {
        for j in &mut self.jobs {
            if !j.approval.is_empty() {
                j.unapprove()
            }
            j.refresh(&self.rules)
        }
    }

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
