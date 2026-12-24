//! A page is an observation. A series of pages fetched in different daily
//! batches must never certify a complete current listing or imply removals.
use super::*;

fn restricted(message: &str) -> bool {
    let lower = message.to_lowercase();
    [
        "登录",
        "验证码",
        "验证",
        "禁止",
        "限制",
        "受阻",
        "受限",
        "权限",
        "拒绝",
        "拦截",
        "跳转",
        "401",
        "403",
        "405",
        "429",
        "captcha",
        "login",
        "forbidden",
        "access denied",
        "rate limit",
    ]
    .iter()
    .any(|word| lower.contains(word))
}

impl State {
    fn fail(&mut self, reason: &str, stop: bool) {
        self.failures = self.failures.saturating_add(1);
        let limited = restricted(reason);
        self.paused = stop || limited || self.failures >= 3;
        self.status = if self.paused { "paused" } else { "failed" }.into();
        // Do not persist free-form upstream error text, private URLs or IDs.
        self.reason = if limited {
            "登录、跳转或访问受限，已停止"
        } else if reason.contains("重复") {
            "出现重复页或重复岗位，需重新核对"
        } else if reason.contains("清单") || reason.contains("分页") {
            "清单范围或分页回执异常"
        } else if reason.contains("超时") {
            "公开页读取超时"
        } else if self.paused {
            "读取受阻或连续失败，已暂停"
        } else {
            "本页读取失败，未推进断点"
        }
        .into();
        self.retry_at = if self.paused {
            0
        } else {
            Local::now().timestamp() + 3600 * (1_i64 << (self.failures.min(3) - 1))
        };
    }

    fn advance(&mut self, t: &Target, out: &Output) -> Res<()> {
        let listing = public_search::inventory().validate_coverage(&t.url, out)?;
        let page = &out.page;
        let n = page.jobs.len() as u64;
        let c = &mut self.cursor;
        if page.scope.trim().is_empty()
            || page.scope.chars().count() > 180
            || n > 500
            || page.missing > page.jobs.len()
            || (t.page > 1 && c.scope != page.scope)
        {
            return Err("清单范围变化或回执字段无效".into());
        }
        let end = c.checked.checked_add(n).ok_or("清单数量异常")?;
        let more = if listing {
            if page.offset != c.checked
                || page.total < end
                || (n == 0 && (page.total > 0 || t.page != 1))
            {
                return Err("清单行数、总数或页码异常".into());
            }
            page.total > end
        } else {
            // The host checks same-origin and Moka tenant/path constraints.
            // Also detect loops across nonadjacent pages, reordered queries
            // and tracking-only variants of a previously visited address.
            if !out.next.is_empty() {
                let here = if t.next.is_empty() { &t.url } else { &t.next };
                c.visited.insert(source_key(feeds::check_web_link(here)?));
                let next = feeds::check_web_link(&out.next)?;
                if next.fragment().is_some() || c.visited.contains(&source_key(next)) {
                    return Err("分页地址重复或无效".into());
                }
            }
            !out.next.is_empty()
        };
        let mut missing = page.missing > 0;
        let base = feeds::check_web_link(&t.url)?;
        for job in &page.jobs {
            let url = job["source"].as_str().ok_or("清单缺少岗位链接")?;
            let link = feeds::check_web_link(url)?;
            if job["title"]
                .as_str()
                .is_none_or(|title| title.trim().is_empty())
            {
                return Err("清单缺少岗位标题".into());
            }
            // External references are not evidence of a complete accessible
            // list. The caller independently checks every usable detail URL.
            missing |= base.origin() != link.origin();
            if !c.posts.insert(source_key(link)) {
                return Err("清单含重复岗位链接".into());
            }
            if let Some(id) = job["external_id"].as_str().filter(|id| !id.is_empty()) {
                if !c.posts.insert(hash(format!("posting:{id}").as_bytes())) {
                    return Err("清单含重复职位编号".into());
                }
            }
        }
        c.drifted |= t.page > 1 && c.total != page.total;
        self.cycle_complete = listing && !more && !c.drifted;
        let complete = self.cycle_complete && t.page == 1 && !missing;
        self.read = n;
        self.status = if !complete {
            "partial"
        } else if n == 0 {
            "empty"
        } else {
            "complete"
        }
        .into();
        if complete {
            // An outage, a fragment or a keyword-only result is never
            // negative evidence for the employer activity window.
            if page.jobs.iter().any(crate::catalog::potential) {
                self.unmatched = 0;
            } else {
                self.unmatched = self.unmatched.saturating_add(1);
            }
        }
        self.retry_at = 0;
        self.paused = false;
        self.failures = 0;
        self.reason.clear();
        if more {
            c.page = t.page.checked_add(1).ok_or("分页序号异常")?;
            c.next = out.next.clone();
            c.scope = page.scope.clone();
            c.total = page.total;
            c.checked = end;
        } else {
            *c = Cursor::default();
        }
        Ok(())
    }
}

pub(in super::super) fn record(
    tx: &Records,
    t: &Target,
    stamp: &str,
    result: Result<&Output, &str>,
) -> Res<()> {
    let book = Registry::read(tx)?;
    let mut state = State::load(tx, &t.id)?;
    if state.status != "reading"
        || state.stamp != stamp
        || !t.enabled
        || book
            .rows
            .get(&t.id)
            .and_then(|e| e.target(&book, &state))
            .as_ref()
            != Some(t)
    {
        return Err("来源已撤销、批次已改变或本页已处理".into());
    }
    match result {
        Err(message) => state.fail(message, false),
        Ok(out) => {
            if let Err(message) = state.advance(t, out) {
                // Invalid page geometry cannot be resumed from its new
                // offset. Recheck from the first page after backoff.
                state.cursor = Cursor::default();
                state.fail(&message, false);
                state.save(tx, &t.id)?;
                return Err(message);
            }
        }
    }
    state.save(tx, &t.id)
}

pub(in super::super) fn pause(tx: &Records, t: &Target, reason: &str) -> Res<()> {
    let mut state = State::load(tx, &t.id)?;
    if state.version != t.version || state.attempted_page != t.page {
        return Err("已变更的入口不能再写入旧回执".into());
    }
    state.fail(reason, true);
    state.save(tx, &t.id)
}
