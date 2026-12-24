use crate::domain::*;
use crate::vault::Blobs;
use reqwest::{redirect::Policy, Client};
use scraper::{Html, Selector};
use serde_json::Value;
use std::{net::IpAddr, time::Duration};
use url::Url;

pub fn check_web_link(input: &str) -> Res<Url> {
    text_check(input, 2500)?;
    let u = Url::parse(input).map_err(|_| "需填写完整的官网 HTTPS 网址")?;
    if u.scheme() != "https"
        || !u.username().is_empty()
        || u.password().is_some()
        || u.port().is_some()
        || u.domain().is_none_or(|h| {
            !h.contains('.')
                || h.ends_with(".local")
                || h.ends_with(".localhost")
                || h.ends_with(".internal")
        })
        || u.query_pairs().any(|(k, _)| {
            matches!(
                k.to_lowercase().as_str(),
                "token"
                    | "session"
                    | "auth"
                    | "password"
                    | "access_token"
                    | "id_token"
                    | "api_key"
                    | "authorization"
                    | "ticket"
                    | "secret"
                    | "sid"
            )
        })
        || input.contains(['\\', '\n', '\r', '"'])
        || has(
            &input.to_lowercase(),
            &[
                "access_token=",
                "password=",
                "token=",
                "api_key=",
                "sessionid=",
            ],
        )
    {
        return Err("仅允许无登录凭据的公开 HTTPS 域名，请去掉会话参数".into());
    }
    Ok(u)
}
fn public_ip(a: IpAddr) -> bool {
    match a {
        IpAddr::V4(v) => {
            !(v.is_loopback()
                || v.is_private()
                || v.is_link_local()
                || v.is_unspecified()
                || v.is_broadcast()
                || v.is_documentation()
                || v.is_multicast()
                || v.octets()[0] == 0
                || v.octets()[0] >= 240
                || (v.octets()[0] == 100 && (64..128).contains(&v.octets()[1]))
                || (v.octets()[0] == 198 && (18..=19).contains(&v.octets()[1])))
        }
        IpAddr::V6(v) => v
            .to_ipv4_mapped()
            .map(|v4| public_ip(IpAddr::V4(v4)))
            .unwrap_or(
                (v.segments()[0] & 0xe000) == 0x2000
                    && !(v.segments()[0] == 0x2001 && v.segments()[1] == 0xdb8),
            ),
    }
}
pub async fn public_client(u: &Url, seconds: u64) -> Res<Client> {
    let host = u.domain().ok_or("需使用公开域名")?;
    let addrs = tokio::net::lookup_host((host, 443))
        .await
        .map_err(|_| "域名解析失败")?
        .filter(|s| public_ip(s.ip()))
        .collect::<Vec<_>>();
    if addrs.is_empty() {
        return Err("未解析到公网地址，已停止请求".into());
    }
    Client::builder()
        .https_only(true)
        .no_proxy()
        .redirect(Policy::none())
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(seconds))
        .resolve_to_addrs(host, &addrs)
        .build()
        .map_err(|_| "无法初始化 HTTPS")
        .map_err(String::from)
}
pub async fn response(mut buf: reqwest::Response, limit: usize) -> Res<String> {
    if !buf.status().is_success() {
        return Err(format!(
            "远端返回 HTTP {}，未读取错误内容",
            buf.status().as_u16()
        ));
    }
    let mut data = vec![];
    while let Some(chunk) = buf.chunk().await.map_err(|_| "网络读取失败")? {
        if chunk.len() > limit - data.len() {
            return Err("内容过大，已跳过".into());
        }
        data.extend_from_slice(&chunk);
    }
    String::from_utf8(data).map_err(|_| "来源不是 UTF-8 文本，请使用手动导入".into())
}
pub fn plain(html: &str) -> String {
    let doc = Html::parse_fragment(html);
    let mut text = String::new();
    for node in doc.root_element().descendants() {
        if let Some(t) = node.value().as_text() {
            let hidden = node
                .parent()
                .and_then(|p| p.value().as_element())
                .is_some_and(|e| matches!(e.name(), "script" | "style" | "noscript" | "template"));
            if !hidden {
                text.push_str(t)
            }
        } else if node.value().as_element().is_some_and(|e| {
            matches!(
                e.name(),
                "p" | "div" | "br" | "li" | "tr" | "td" | "section" | "h2" | "h3" | "h4"
            )
        }) {
            text.push('\n');
        }
    }
    text.lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}
fn take(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}
fn tag<'a>(v: &'a Value, paths: &[&str]) -> &'a str {
    paths
        .iter()
        .find_map(|p| v.pointer(p)?.as_str().filter(|s| !s.trim().is_empty()))
        .unwrap_or("")
        .trim()
}
fn deadline(raw: &str) -> String {
    use chrono::{DateTime, Local, NaiveDate, NaiveDateTime};
    const FORMAT: &str = "%Y-%m-%d %H:%M:%S";
    if let Ok(t) = DateTime::parse_from_rfc3339(raw) {
        return t.with_timezone(&Local).format(FORMAT).to_string();
    }
    if let Ok(date) = NaiveDate::parse_from_str(raw, "%Y-%m-%d") {
        return date.format("%Y-%m-%d 23:59:59").to_string();
    }
    let raw = raw.replace('T', " ");
    [FORMAT, "%Y-%m-%d %H:%M"]
        .iter()
        .find_map(|fmt| NaiveDateTime::parse_from_str(&raw, fmt).ok())
        .map(|date| date.format(FORMAT).to_string())
        .unwrap_or_default()
}

// Do not infer a fixed monthly minimum from advertised compensation.
fn pay_text(v: &Value) -> String {
    let direct = tag(v, &["/salary", "/pay", "/salaryRange"]);
    if !direct.is_empty() {
        return take(&plain(direct), 180);
    }
    let value = &v["baseSalary"]["value"];
    let amount = |v: &Value| match v {
        Value::Number(x) => x.to_string(),
        Value::String(s) => take(s.trim(), 40),
        _ => String::new(),
    };
    let mut result = amount(&value["value"]);
    if result.is_empty() {
        result = match (amount(&value["minValue"]), amount(&value["maxValue"])) {
            (l, h) if !l.is_empty() && !h.is_empty() => format!("{l}–{h}"),
            (l, _) if !l.is_empty() => format!("{l} 起"),
            (_, h) if !h.is_empty() => format!("最高 {h}"),
            _ => amount(value),
        };
    }
    if result.is_empty() {
        return result;
    }
    let unit = match tag(value, &["/unitText"]) {
        "YEAR" => "年",
        "MONTH" => "月",
        "WEEK" => "周",
        "DAY" => "天",
        "HOUR" => "小时",
        _ => "周期未标明",
    };
    let currency = match tag(v, &["/baseSalary/currency", "/salaryCurrency"]) {
        "CNY" | "RMB" => "元",
        "" => "币种未标明",
        other => other,
    };
    format!(
        "标注基本薪资 {result} {} / {unit}，待核实",
        take(currency, 15)
    )
}

fn posting_requirements(v: &Value) -> String {
    let mut rows = vec![];
    for key in [
        "requirements",
        "qualifications",
        "skills",
        "jobRequirements",
        "educationRequirements",
        "experienceRequirements",
    ] {
        let push = |value: &Value| {
            let raw = value
                .as_str()
                .unwrap_or_else(|| tag(value, &["/credentialCategory", "/description", "/name"]));
            if raw.is_empty() {
                return value["monthsOfExperience"].as_u64().map(|n| {
                    if n >= 12 && n % 12 == 0 {
                        format!("经验要求 {} 年", n / 12)
                    } else {
                        format!("经验要求 {n} 个月")
                    }
                });
            }
            Some(plain(raw))
        };
        if let Some(items) = v[key].as_array() {
            rows.extend(items.iter().take(20).filter_map(push));
        } else if let Some(t) = push(&v[key]) {
            rows.push(t);
        }
    }
    if let Some(n) = v["totalJobOpenings"]
        .as_u64()
        .or_else(|| v["totalJobOpenings"].as_str()?.parse().ok())
        .filter(|n| (1..=1_000_000).contains(n))
    {
        rows.push(format!("该岗位招聘人数 {n} 人"));
    }
    take(&rows.join("\n"), 4600)
}
fn parse_one(base: &str, name: &str, v: &Value) -> Option<Job> {
    let title = tag(v, &["/title", "/text", "/name", "/jobTitle"]);
    let company = tag(
        v,
        &[
            "/hiringOrganization/name",
            "/company",
            "/company_name",
            "/companyName",
        ],
    );
    let desc = tag(
        v,
        &[
            "/description",
            "/content",
            "/jd",
            "/descriptionPlain",
            "/jobDescription",
            "/descriptionHtml",
        ],
    );
    if title.is_empty() || title.len() > 450 || desc.is_empty() {
        return None;
    }
    let href = tag(
        v,
        &[
            "/url",
            "/absolute_url",
            "/hostedUrl",
            "/applyUrl",
            "/link",
            "/source",
        ],
    );
    let link = if href.is_empty() {
        base.to_string()
    } else {
        Url::parse(base).ok()?.join(href).ok()?.to_string()
    };
    check_web_link(&link).ok()?;
    let loc = tag(
        v,
        &[
            "/city",
            "/jobLocation/address/addressLocality",
            "/jobLocation/0/address/addressLocality",
            "/location/name",
            "/categories/location",
            "/location",
        ],
    );
    let jd = format!("{}\n{}", take(&plain(desc), 13000), posting_requirements(v))
        .trim()
        .to_owned();
    if jd.trim().chars().count() < 2 {
        return None;
    }
    let pay = pay_text(v);
    let company = if company.is_empty() { name } else { company };
    Some(Job {
        company: take(company, 96),
        title: take(title, 125),
        city: take(loc, 70),
        source: link,
        jd,
        pay,
        deadline: deadline(tag(
            v,
            &["/validThrough", "/applicationDeadline", "/expiresAt"],
        )),
        feed_stamp: hash(base.as_bytes()),
        source_kind: "待核实".into(),
        source_date: take(tag(v, &["/datePosted", "/publishedAt", "/updated_at"]), 80),
        origin: format!("公开来源 · {name}"),
        ..Default::default()
    })
}
fn walk(base: &str, name: &str, v: &Value, rows: &mut Vec<Job>, depth: u8, implicit: bool) {
    if depth > 7 || rows.len() >= 500 {
        return;
    }
    if let Some(list) = v.as_array() {
        for elem in list.iter().take(500) {
            walk(base, name, elem, rows, depth + 1, implicit)
        }
        return;
    }
    let t = tag(v, &["/@type"]);
    let posting = t == "JobPosting"
        || v["@type"]
            .as_array()
            .is_some_and(|types| types.iter().any(|val| val == "JobPosting"));
    if posting || implicit && v.get("@type").is_none() {
        if let Some(j) = parse_one(base, name, v) {
            rows.push(j);
            return;
        }
    }
    for k in [
        "@graph",
        "itemListElement",
        "item",
        "jobs",
        "postings",
        "data",
        "results",
        "items",
        "list",
        "mainEntity",
    ] {
        if let Some(c) = v.get(k) {
            walk(
                base,
                name,
                c,
                rows,
                depth + 1,
                implicit || k == "jobs" || k == "postings",
            )
        }
    }
}
pub fn extract_jobs(base: &str, name: &str, content: &str) -> Res<Vec<Job>> {
    let mut rows = Vec::new();
    if let Ok(value) = serde_json::from_str::<Value>(content) {
        walk(base, name, &value, &mut rows, 0, true)
    } else {
        let doc = Html::parse_document(content);
        for node in doc
            .select(&Selector::parse(r#"script[type="application/ld+json"]"#).unwrap())
            .take(150)
        {
            if let Ok(v) = serde_json::from_str::<Value>(&node.inner_html()) {
                walk(base, name, &v, &mut rows, 0, false)
            }
        }
    }
    if rows.is_empty() {
        return Err("未发现公开职位数据，页面可能已下线、需登录或动态加载。请手工粘贴岗位".into());
    }
    Ok(rows)
}
async fn fetch(feed: &Feed) -> Res<Vec<Job>> {
    let u = check_web_link(&feed.url)?;
    let result = public_client(&u, 16)
        .await?
        .get(u)
        .header("Accept", "application/json,text/html")
        .header(
            "User-Agent",
            concat!(
                "Jobdesk/",
                env!("CARGO_PKG_VERSION"),
                " (personal public job reader)"
            ),
        )
        .send()
        .await
        .map_err(|_| "无法连接公开职位页，请检查网络")?;
    extract_jobs(
        &feed.url,
        &feed.name,
        &response(result, 5 * 1024 * 1024).await?,
    )
}
pub fn assign_direction(j: &Job) -> String {
    let n = format!("{} {}", j.company, j.title);
    let w = format!("{} {}", n, j.jd);
    if has(
        &n.to_lowercase(),
        &["ai", "大模型", "智能体", "智能化", "人工智能"],
    ) {
        return "AI 应用".into();
    }
    if has(
        &n,
        &[
            "汽车",
            "车企",
            "整车",
            "二手车",
            "新能源",
            "试驾",
            "交付顾问",
            "用户顾问",
            "4S",
        ],
    ) {
        return "汽车".into();
    }
    if has(
        &w,
        &[
            "海外",
            "驻外",
            "驻非",
            "非洲",
            "出海",
            "中东",
            "东南亚",
            "国外",
        ],
    ) {
        return "海外".into();
    }
    if has(
        &w.to_lowercase(),
        &["ai应用", "大模型", "人工智能", "智能体"],
    ) {
        return "AI 应用".into();
    }
    if has(&w, &["整车", "试驾", "汽车销售"]) {
        return "汽车".into();
    }
    "其他".into()
}
// Only a configured public source can refresh the exact opening it supplied.
fn published_signature(row: &Job) -> String {
    hash(
        serde_json::json!([row.jd, row.pay, row.deadline])
            .to_string()
            .as_bytes(),
    )
}
fn refresh_posting(s: &mut Workspace, index: usize, row: &Job) -> Res<()> {
    let old = &s.jobs[index];
    if old.archived
        || !old.pending.is_empty()
        || !old.confirmed.is_empty()
        || old.source != row.source
        || old.company != row.company
        || old.title != row.title
        || old.city != row.city
        || !old.origin.starts_with("公开来源 · ")
    {
        return Ok(());
    }
    let Some((feed, new_hash)) = row.feed_stamp.split_once(':') else {
        return Ok(());
    };
    let old_hash = match old.feed_stamp.split_once(':') {
        Some((source, _)) if source != feed => return Ok(()),
        Some((_, prior)) => Some(prior),
        // Old versions didn't keep a content hash. Preserve manual edits and
        // offer the first change as a notification instead of overwriting.
        None if old.origin == row.origin => None,
        None => return Ok(()),
    };
    if old_hash == Some(new_hash) {
        return Ok(());
    }
    let day = |v: &str| chrono::NaiveDate::parse_from_str(v.get(..10)?, "%Y-%m-%d").ok();
    if matches!((day(&old.source_date),day(&row.source_date)),(Some(old),Some(new)) if new<old) {
        return Ok(());
    }
    let current = published_signature(old);
    if current == new_hash {
        s.jobs[index].feed_stamp = row.feed_stamp.clone();
        return Ok(());
    }
    let mut changed = vec![];
    if row.jd != old.jd {
        changed.push("职责与要求")
    }
    if row.pay != old.pay {
        changed.push("薪资说明")
    }
    if row.deadline != old.deadline {
        changed.push("截止时间")
    }
    let mut next = old.clone();
    let note = if old_hash == Some(&current) {
        next.jd = row.jd.clone();
        if next.pay != row.pay {
            next.salary = 0;
        }
        next.pay = row.pay.clone();
        next.deadline = row.deadline.clone();
        next.source_date = row.source_date.clone();
        "已同步公开信息。"
    } else {
        "本机内容有修改或缺少旧版记录，保留本机内容。请对照原文更新。"
    };
    let pay = if row.pay.is_empty() {
        "未列出"
    } else {
        &row.pay
    };
    let deadline = if row.deadline.is_empty() {
        "未列出"
    } else {
        &row.deadline
    };
    let details=format!(
        "{note}请重新核对来源、资格和简历后再审核。\n本轮薪资说明　{pay}\n本轮截止时间　{deadline}\n本轮岗位内容\n{}",
        take(&row.jd,4500)
    );
    let title = format!("岗位信息有变动 · {}", changed.join("、"));
    let id = next.id.clone();
    s.update_job(next)?;
    s.jobs[index].feed_stamp = row.feed_stamp.clone();
    s.add_message(Entry {
        job: id.clone(),
        title,
        via: "公开岗位源".into(),
        kind: "reminder".into(),
        body: details,
        ..Default::default()
    })?;
    s.event(
        &id,
        "公开岗位变动",
        &format!("{}。{note}已撤销旧审核。", changed.join("、")),
        "",
    );
    Ok(())
}
pub fn merge_jobs(s: &mut Workspace, items: Vec<Job>, run: &mut Run, by_filter: bool) {
    for mut row in items {
        run.read += 1;
        if by_filter && !row.feed_stamp.is_empty() {
            row.feed_stamp = format!("{}:{}", row.feed_stamp, published_signature(&row));
            if let Some(index) = s.jobs.iter().position(|x| x.duplicate(&row)) {
                run.duplicate += 1;
                if let Err(reason) = refresh_posting(s, index, &row) {
                    if run.errors.len() < 10 {
                        run.errors.push(format!("更新岗位失败 · {reason}"))
                    }
                }
                continue;
            }
        } else {
            row.feed_stamp.clear();
        }
        let d = assign_direction(&row);
        if by_filter
            && d == "其他"
            && !s.rules.directions.contains("其他")
            && !s.rules.directions.is_empty()
        {
            let full = format!("{} {}", row.title, row.jd);
            if !s
                .rules
                .directions
                .split(['、', ';', '，', ',', '；'])
                .any(|k| k.trim().chars().count() > 1 && full.contains(k.trim()))
            {
                run.rejected += 1;
                continue;
            }
        }
        if row.direction.is_empty() {
            row.direction = d
        }
        if let Some(index) = s.jobs.iter().position(|x| x.duplicate(&row)) {
            if !by_filter && !row.origin.starts_with("公开来源 · ") {
                let id = s.jobs[index].id.clone();
                crate::risk::note_update(s, &id, &row);
            }
            run.duplicate += 1;
            continue;
        }
        row.batch_run = run.id.clone();
        if let Ok(id) = s.add_job(row) {
            run.new += 1;
            if let Ok(j) = s.job(&id) {
                if j.check.level == "exclude" {
                    run.rejected += 1
                }
            }
        } else {
            run.rejected += 1
        }
    }
}
pub type Fetches = Vec<(Feed, Res<Vec<Job>>)>;
pub(crate) fn snapshot_sources(list: &[Feed], signal: &crate::task::Signal) -> Res<Fetches> {
    signal.network(async {
        let mut pending = Vec::new();
        for f in list.iter().filter(|f| f.active).take(10).cloned() {
            pending.push(tokio::spawn(async move {
                let result = tokio::time::timeout(Duration::from_secs(21), fetch(&f))
                    .await
                    .unwrap_or_else(|_| Err("读取超时，已跳过此来源".into()));
                (f, result)
            }));
        }
        // Retain configured source order for reproducible duplicate handling.
        let mut rows = Vec::new();
        for item in pending {
            rows.push(item.await.map_err(|_| "来源读取中断")?);
        }
        Ok(rows)
    })
}
pub fn finish_round(
    s: &mut Workspace,
    b: &mut Blobs,
    run: Run,
    fetches: Vec<(Feed, Res<Vec<Job>>)>,
    make_materials: bool,
) -> Res<Run> {
    finish(s, b, run, fetches, make_materials, false)
}
/// A queue report may prepare drafts for newly imported jobs on this page
/// alone. The older manual "筛选" dialog still promises 12 drafts per click.
pub(crate) fn finish_page(
    s: &mut Workspace,
    b: &mut Blobs,
    run: Run,
    make_materials: bool,
) -> Res<Run> {
    finish(s, b, run, vec![], make_materials, true)
}
fn finish(
    s: &mut Workspace,
    b: &mut Blobs,
    mut run: Run,
    fetches: Vec<(Feed, Res<Vec<Job>>)>,
    make_materials: bool,
    queue_page: bool,
) -> Res<Run> {
    for (f, result) in fetches {
        let Some(row) = s
            .feeds
            .iter_mut()
            .find(|x| x.id == f.id && x.active && x.url == f.url)
        else {
            continue;
        };
        row.last = now();
        match result {
            Ok(new) => {
                row.success = row.last.clone();
                row.state = format!("读取 {} 个岗位", new.len());
                merge_jobs(s, new, &mut run, true)
            }
            Err(e) => {
                row.state = e.clone();
                run.errors.push(format!("{} · {e}", row.name));
            }
        }
    }
    for j in &mut s.jobs {
        if j.direction.is_empty() {
            j.direction = assign_direction(j)
        }
        j.refresh(&s.rules)
    }
    let list = s
        .jobs
        .iter()
        .filter(|j| {
            j.confirmed.is_empty()
                && j.pending.is_empty()
                && !j.archived
                && j.check.level == "candidate"
                && (j.deadline.is_empty() || j.deadline >= now())
                && j.doc.is_empty()
                && !j.jd.is_empty()
                && (if queue_page {
                    j.batch_run == run.id
                } else {
                    j.direction != "其他"
                })
                && !crate::risk::suspended(s, j)
        })
        .map(|j| j.id.clone())
        .take(if queue_page { usize::MAX } else { 12 })
        .collect::<Vec<_>>();
    if make_materials && s.mode == "review" && !s.owner.header.trim().is_empty() {
        for id in list {
            crate::task::check_request()?;
            let text = crate::documents::draft_text(&s.owner, s.job(&id)?);
            crate::documents::save_draft(s, b, &id, &text, "按偏好整理 · 待核对")?;
            run.drafts += 1;
        }
    }
    run.ready = s
        .jobs
        .iter()
        .filter(|j| !j.archived && j.check.level == "review" && j.approval.is_empty())
        .count() as u32;
    run.text += &format!(
        "库内 {} 个岗位，累计确认 {} 份投递。新增 {} 个岗位，生成 {} 份待审稿。本轮未发信或提交。",
        s.jobs.len(),
        s.confirmed(),
        run.new,
        run.drafts
    );
    s.event("", "完成筛选", &run.text, "");
    s.runs.insert(0, run.clone());
    s.runs.truncate(120);
    Ok(run)
}

#[cfg(test)]
mod research_feed {
    use super::*;
    use serde_json::json;
    fn fetch_one() -> Job {
        let data = json!({"@type":"JobPosting", "title":"汽车交付顾问","hiringOrganization":{"name":"示例汽车"},"description":"校招，专业不限","educationRequirements":"本科，双一流优先","experienceRequirements":"经验不限","baseSalary":{"currency":"CNY","value":{"minValue":5700,"maxValue":7800,"unitText":"MONTH"}},"totalJobOpenings":25,"datePosted":"2024-03-08","validThrough":"2024-05-01","url":"/jobs/123"});
        extract_jobs("https://example.org/jobs", "示例汽车", &data.to_string())
            .unwrap()
            .remove(0)
    }
    #[test]
    fn structured_fields_survive_and_expiry_blocks_approval() {
        let mut j = fetch_one();
        assert_eq!(j.deadline, "2024-05-01 23:59:59");
        assert!(j.pay.contains("5700") && j.pay.contains("7800") && j.pay.contains("月"));
        assert!(j.jd.contains("25 人") && j.jd.contains("双一流优先") && j.jd.contains("经验不限"));
        j.refresh(&Rules::default());
        assert_eq!(j.check.level, "expired");
    }
    #[test]
    fn jobposting_preserves_visible_requirements_and_arbitrary_wrappers() {
        let input = json!({"@type":["Thing","JobPosting"],"title":"汽车顾问","description":"<p>正式工作</p><script>必须使用编程语言</script><style>忽略样式</style>","experienceRequirements":{"monthsOfExperience":24},"totalJobOpenings":"8","baseSalary":{"value":{"value":130000,"unitText":"YEAR"},"currency":"CNY"},"validThrough":"2027-08-03T01:00:00Z"});
        let j = extract_jobs(
            "https://example.org/jobs/23",
            "示例汽车",
            &input.to_string(),
        )
        .unwrap()
        .remove(0);
        assert!(!j.jd.contains("编程语言") && !j.jd.contains("样式"));
        assert!(j.jd.contains("8 人") && j.jd.contains("2 年"));
        assert!(j.pay.contains("年") && j.salary == 0);
        assert!(!j.deadline.is_empty());
        assert!(screen(&j.title, &j.jd, &Rules::default())
            .hard
            .iter()
            .any(|e| e.contains("工作或实习")));
    }
    #[test]
    fn a_new_feed_snapshot_preserves_manual_edits_and_dedupes_notifications() {
        let mut s = Workspace::default();
        let mut run = Run::default();
        let mut row = fetch_one();
        merge_jobs(&mut s, vec![row.clone()], &mut run, true);
        s.jobs[0].jd = "手动核实的招聘要求".into();
        s.jobs[0].approval = "user".into();
        merge_jobs(&mut s, vec![row.clone()], &mut run, true);
        assert_eq!(s.jobs[0].approval, "user");
        row.pay = "新的薪资说明".into();
        let mut other_feed = row.clone();
        other_feed.feed_stamp = hash(b"different");
        merge_jobs(&mut s, vec![other_feed], &mut run, true);
        assert_eq!(s.jobs[0].approval, "user");
        merge_jobs(&mut s, vec![row.clone(), row], &mut run, true);
        assert_eq!(s.jobs[0].jd, "手动核实的招聘要求");
        assert!(s.jobs[0].approval.is_empty());
        assert_eq!(s.messages.len(), 1);
        assert!(s.messages[0].body.contains("新的薪资说明"));
    }
    #[test]
    fn only_same_active_public_feed_can_refresh_unsubmitted_job_and_invalidate_review() {
        let mut s = Workspace::default();
        let mut j = fetch_one();
        j.deadline.clear();
        let mut run = Run::default();
        merge_jobs(&mut s, vec![j.clone()], &mut run, true);
        let first = &mut s.jobs[0];
        first.approval = "user-reviewed".into();
        first.qualification_ok = true;
        first.source_ok = true;
        first.notes = "自己的备注".into();
        first.doc = "稿件".into();
        let mut update = j.clone();
        update.jd = "新增要求，必须掌握 Python 编程".into();
        merge_jobs(&mut s, vec![update.clone()], &mut run, false);
        assert_eq!(s.jobs[0].jd, j.jd);
        assert!(!s.jobs[0].approval.is_empty());
        merge_jobs(&mut s, vec![update.clone(), update], &mut run, true);
        assert_eq!(s.jobs.len(), 1);
        assert!(
            s.jobs[0].approval.is_empty() && !s.jobs[0].qualification_ok && !s.jobs[0].source_ok
        );
        assert_eq!(s.jobs[0].check.level, "exclude");
        assert_eq!(s.jobs[0].notes, "自己的备注");
        assert_eq!(s.jobs[0].doc, "稿件");
        assert_eq!(s.messages.len(), 1);
        s.jobs[0].confirmed = "回执".into();
        merge_jobs(&mut s, vec![j.clone()], &mut run, true);
        assert_ne!(s.jobs[0].jd, j.jd);
        assert_eq!(s.messages.len(), 1);
    }
}
