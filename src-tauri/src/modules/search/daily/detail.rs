//! Public provider rows only. Never follow an action link, another tenant or a
//! callback. Keeping a posting URL is distinct from verifying availability.
use super::*;
use crate::public_search;
use chrono::{NaiveDate, NaiveDateTime};

// feeds::extract_jobs substitutes the request name when the posting omits
// its hiring organization. Never let that substitute pass an identity check.
pub(super) const UNSTATED_COMPANY: &str = "官网详情未列明招聘主体";

fn beisen_category(part: &str) -> Option<u32> {
    match part {
        "social" => Some(1),
        "campus" => Some(2),
        "intern" => Some(3),
        _ => part
            .parse::<u32>()
            .ok()
            .filter(|n| *n != 0 && n.to_string() == part),
    }
}

fn digits(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 24
        && s.bytes().all(|b| b.is_ascii_digit())
        && s.bytes().any(|b| b != b'0')
}

fn identity(url: &str, base: &str) -> Option<String> {
    let u = feeds::check_web_link(url).ok()?;
    let b = feeds::check_web_link(base).ok()?;
    if u.origin() != b.origin() || u.fragment().is_some() || url.contains("/../") {
        return None;
    }
    let inventory = public_search::inventory();
    let driver = inventory.route(base).ok()?;
    let one = |k: &str| {
        let mut pairs = u.query_pairs();
        let (key, value) = pairs.next()?;
        (key == k && pairs.next().is_none()).then(|| value.into_owned())
    };
    match driver {
        "jobdesk.source.tencent-campus" if u.path() == "/post_detail.html" => {
            one("postid").filter(|s| digits(s.strip_prefix('-').unwrap_or(s)))
        }
        "jobdesk.source.tencent-social" if u.path() == "/jobdesc.html" => {
            one("postId").filter(|s| digits(s))
        }
        "jobdesk.source.beisen" => {
            let category = beisen_category(u.path().strip_prefix('/')?.strip_suffix("/detail")?)?;
            let scope = b.path().trim_matches('/');
            if !scope.is_empty() && category != beisen_category(scope.strip_suffix("/jobs")?)? {
                return None;
            }
            let value = one("jobAdId")?;
            let id = uuid::Uuid::parse_str(&value).ok()?;
            (!id.is_nil() && value == id.to_string()).then_some(value)
        }
        "jobdesk.source.feishu" if u.query().is_none() => {
            let mut parts = u.path_segments()?;
            let portal = parts.next()?;
            let scope = b.path().trim_matches('/');
            if (!scope.is_empty() && scope != portal)
                || portal.is_empty()
                || portal.len() > 64
                || !portal
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
                || parts.next()? != "position"
            {
                return None;
            }
            let id = parts.next()?;
            (digits(id) && parts.next()? == "detail" && parts.next().is_none()).then(|| id.into())
        }
        "jobdesk.source.structured" | "jobdesk.source.moka" => {
            if inventory.route(url).ok()? != driver || u.path() == "/" {
                return None;
            }
            if driver.ends_with(".moka")
                && !u.path_segments()?.take(2).eq(b.path_segments()?.take(2))
            {
                return None;
            }
            Some(String::new())
        }
        _ => None,
    }
}

pub(super) fn link_allowed(url: &str, base: &str) -> bool {
    identity(url, base).is_some()
}

fn date(s: &str) -> String {
    s.get(..10)
        .filter(|d| !d.starts_with("0001-") && !d.starts_with("0000-"))
        .and_then(|d| d.parse::<NaiveDate>().ok())
        .map(|d| d.to_string())
        .unwrap_or_default()
}

fn deadline(s: &str) -> String {
    if date(s).is_empty()
        || s.starts_with("9999-")
        || s.starts_with("0000-")
        || s.starts_with("1900-01-01")
        || s.starts_with("1970-01-01")
    {
        return String::new();
    }
    if s.len() == 10 {
        return format!("{s} 23:59:59");
    }
    if let Ok(t) = chrono::DateTime::parse_from_rfc3339(s) {
        return t
            .with_timezone(&chrono::Local)
            .format("%Y-%m-%d %H:%M:%S")
            .to_string();
    }
    NaiveDateTime::parse_from_str(&s.replace('T', " "), "%Y-%m-%d %H:%M:%S%.f")
        .map(|t| t.format("%Y-%m-%d %H:%M:%S").to_string())
        .unwrap_or_default()
}

pub(super) fn row(item: &Item, url: &str) -> Value {
    let mut raw = json!({"company":item.company,"title":item.title,"source":url,"city":item.city,
        "batch":item.batch,"pay":item.pay,"jd":item.jd,"notes":item.notes,"source_date":item.source_date});
    if !item.external_id.is_empty() {
        raw["external_id"] = json!(item.external_id);
    }
    if !item.deadline.is_empty() {
        raw["deadline"] = json!(item.deadline);
    }
    raw
}

pub(super) fn parse(input: &Value, name: &str, base: &str, term: &str) -> Res<Item> {
    let link = get(input, "source")?;
    let expected = identity(link, base).ok_or("详情链接不属于本次公开栏目")?;
    let external = input["external_id"].as_str().unwrap_or("");
    if external != expected {
        return Err("官网详情链接与职位编号不一致".into());
    }
    // Accept only the public contract. The worker cannot set a verification
    // level, source key, course of action, historical stamp or eligibility.
    let mut raw = input.clone();
    raw["source_date"] = json!(date(input["source_date"].as_str().unwrap_or("")));
    if let Some(s) = input["deadline"].as_str() {
        raw["deadline"] = json!(deadline(s));
    }
    catalog::sanitize(std::slice::from_mut(&mut raw))?;
    let mut item: Item = serde_json::from_value(raw).map_err(|_| "岗位字段无法读取")?;
    item.name = name.to_owned();
    item.base = base.to_owned();
    item.term = term.to_owned();
    item.observed = now();
    // Native Tencent reads the matched detail as part of the worker request.
    // Beisen and Feishu expose duties and requirements on the listing itself.
    let native = matches!(
        feeds::check_web_link(link)?.domain(),
        Some("join.qq.com" | "careers.tencent.com")
    );
    item.level = if native
        && item.notes.starts_with("腾讯官网职位 ID ")
        && !item.notes.contains("详情不完整")
        && item.jd.contains("岗位职责")
        && item.jd.contains("任职要求")
    {
        "detail"
    } else if item.jd.starts_with("官网仅列出职位") || item.jd.starts_with("官网未提供职责")
    {
        item.jd.clear();
        "lead"
    } else {
        "listing"
    }
    .into();
    if item.level == "detail"
        && item.company == "腾讯"
        && item.notes == format!("腾讯官网职位 ID {external}")
    {
        // The native adapter has already compared the listing and detail IDs.
        check_status(&mut item, external);
    }
    Ok(item)
}

// Trust a labelled, unambiguous statement on the job-specific detail only.
// A list status, a button, a date or an HTTP success never certifies an opening.
// Use complete fields, never keyword matches within an unrelated sentence.
fn check_status(full: &mut Item, id: &str) {
    let mut status = None;
    let mut code = None;
    let mut closing = None;
    for line in full.jd.lines().map(str::trim) {
        let Some((label, value)) = line.split_once(['：', ':']) else {
            continue;
        };
        let value = value.trim();
        match label.trim() {
            "职位编号" | "岗位编号" => {
                if code.replace(value).is_some() || value != id {
                    return;
                }
            }
            "职位状态" | "岗位状态" | "招聘状态" | "网申状态" => {
                let open = match value {
                    "开放申请" | "正在接受申请" | "接受申请" | "招聘中" | "正在招聘" => {
                        true
                    }
                    "已关闭"
                    | "已撤回"
                    | "已停止招聘"
                    | "已停止接收简历"
                    | "已下架"
                    | "招聘已结束" => false,
                    _ => return,
                };
                if status.replace((open, line)).is_some() {
                    return;
                }
            }
            "申请截止时间" | "报名截止时间" | "投递截止时间" | "网申截止时间" | "截止时间"
            | "截止日期" => {
                let parsed = deadline(value);
                if parsed.is_empty() || closing.replace(parsed).is_some() {
                    return;
                }
            }
            _ => {}
        }
    }
    let Some((open, quote)) = status else {
        return;
    };
    if code != Some(id) || has(&full.notes, &["待核", "冲突", "不完整"]) {
        return;
    }
    if open
        && has(
            &full.jd,
            &[
                "已关闭",
                "暂停招聘",
                "已撤回",
                "停止招聘",
                "暂不接受",
                "已下架",
                "停止接收",
                "已结束",
                "已截止",
            ],
        )
    {
        return;
    }
    if let Some(end) = closing {
        if !full.deadline.is_empty() && full.deadline != end {
            return;
        }
        full.deadline = end;
    }
    if open {
        let current = now();
        let Some(published) = full.source_date.parse::<NaiveDate>().ok() else {
            return;
        };
        let Some(until) = NaiveDateTime::parse_from_str(&full.deadline, "%Y-%m-%d %H:%M:%S").ok()
        else {
            return;
        };
        let today = chrono::Local::now().date_naive();
        if !(0..=90).contains(&(today - published).num_days())
            || full.deadline <= current
            || until.date() < published
            || full.deadline.starts_with("2099-12-31")
            || !has(&full.jd, &["岗位职责", "工作内容", "职位描述", "工作职责"])
            || !has(&full.jd, &["任职要求", "任职资格", "职位要求", "岗位要求"])
        {
            return;
        }
    }
    full.status_quote = quote.to_owned();
    full.level = if open {
        "official_open"
    } else {
        "official_closed"
    }
    .into();
}

pub(super) fn supplement(item: &mut Item, link: &str, rows: &[Value]) -> Res<()> {
    let mut matches = rows.iter().filter(|j| j["source"] == link);
    let raw = matches.next().ok_or("详情没有与原链接对应的岗位")?;
    let mut full = parse(raw, &item.name, &item.base, &item.term)?;
    if full.company == UNSTATED_COMPANY {
        return Err("详情未列明招聘主体，登记名称无法独立核实".into());
    }
    if matches.next().is_some()
        || full.title != item.title
        || full.company != item.company
        || full.external_id != item.external_id
        || full.jd.is_empty()
    {
        return Err("列表与详情岗位身份不一致，保留列表待核".into());
    }
    // Check before merging the listing so a status or date found only on the
    // list cannot be attributed to the independent detail. A shared board or
    // an unrecognised route cannot confer official status.
    full.level = "detail".into();
    let u = feeds::check_web_link(link)?;
    if rows.len() == 1
        && u.query().is_none()
        && public_search::inventory().route(link)? == "jobdesk.source.structured"
    {
        if let Some((parent, id)) = u.path().trim_end_matches('/').rsplit_once('/') {
            if matches!(
                parent.rsplit('/').next(),
                Some("jobs" | "job" | "position" | "positions" | "postings")
            ) && digits(id)
            {
                check_status(&mut full, id);
            }
        }
    }
    for (dest, origin) in [
        (&mut full.batch, &item.batch),
        (&mut full.city, &item.city),
        (&mut full.source_date, &item.source_date),
        (&mut full.deadline, &item.deadline),
        (&mut full.pay, &item.pay),
    ] {
        if dest.is_empty() {
            dest.clone_from(origin);
        } else if !origin.is_empty() && dest != origin {
            return Err("列表与详情字段冲突，保留列表待核".into());
        }
    }
    // Retain independent information from the listing as well. Do not silently
    // drop an experience, degree or other condition when the body differs.
    if !item.jd.is_empty() && !full.jd.contains(&item.jd) {
        full.jd = format!("公开列表\n{}\n原文详情\n{}", item.jd, full.jd);
    }
    catalog::sanitize(std::slice::from_mut(&mut row(&full, link)))?;
    *item = full;
    Ok(())
}
