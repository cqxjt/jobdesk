//! Read one public page. Only an explicit same-origin next link can advance
//! a search. Other recruitment links are suggestions for human review.
use super::{Output, Page};
use crate::{
    domain::{has, now, Job, Res},
    feeds,
};
use scraper::{ElementRef, Html, Selector};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use url::Url;

const LIMIT: usize = 500;
mod official;

fn selector(css: &str) -> Res<Selector> {
    Selector::parse(css).map_err(|_| "无法读取公开职位页结构".into())
}

pub(super) fn link_to(base: &Url, href: &str) -> Res<Url> {
    let raw = href.trim();
    let bad = "链接含凭据、登录或操作路径，已停止跟随";
    if raw.is_empty() || raw.contains(['\r', '\n', '\\']) {
        return Err(bad.into());
    }
    let url = base.join(raw).map_err(|_| "公开页面的链接无效")?;
    feeds::check_web_link(url.as_str())?;
    if url.fragment().is_some()
        || url.query_pairs().any(|(key, value)| {
            let k = key.to_ascii_lowercase();
            has(
                &k,
                &[
                    "token",
                    "secret",
                    "session",
                    "password",
                    "credential",
                    "cookie",
                    "signature",
                    "ticket",
                    "csrf",
                    "auth",
                    "jwt",
                    "api_key",
                    "apikey",
                    "redirect",
                    "callback",
                    "returnurl",
                    "accesskey",
                    "openid",
                    "email",
                    "phone",
                ],
            ) || matches!(
                k.as_str(),
                "key" | "code" | "state" | "sig" | "sid" | "resume"
            ) || (matches!(k.as_str(), "action" | "op" | "method")
                && !matches!(
                    value.to_ascii_lowercase().as_str(),
                    "list" | "view" | "detail" | "search" | "page"
                ))
        })
        || url.path_segments().into_iter().flatten().any(|s| {
            let encoded = format!("p={s}");
            let Some((_, decoded)) = url::form_urlencoded::parse(encoded.as_bytes()).next() else {
                return true;
            };
            decoded.contains(['/', '\\', '%', ';', '?', '#'])
                || matches!(
                    decoded
                        .to_ascii_lowercase()
                        .split(['.', '-', '_'])
                        .next()
                        .unwrap_or(""),
                    "login"
                        | "logout"
                        | "signin"
                        | "signout"
                        | "apply"
                        | "register"
                        | "auth"
                        | "submit"
                        | "subscribe"
                        | "delete"
                        | "verify"
                        | "captcha"
                        | "applynow"
                        | "applyjob"
                        | "jobapply"
                        | "signup"
                        | "oauth"
                        | "oauth2"
                        | "upload"
                        | "download"
                        | "resume"
                        | "chat"
                        | "contact"
                        | "message"
                        | "unsubscribe"
                        | "send"
                )
        })
    {
        return Err(bad.into());
    }
    Ok(url)
}

fn links(doc: &Html, base: &Url, out: &mut Output, rows: &[(Job, bool)]) -> Res<()> {
    let known = rows
        .iter()
        .map(|(j, _)| j.source.as_str())
        .collect::<HashSet<_>>();
    let mut seen = HashSet::new();
    for el in doc.select(&selector("a[href],link[rel][href]")?) {
        let raw = el.attr("href").unwrap_or_default();
        if official::hidden(el) || el.attr("download").is_some() || el.attr("onclick").is_some() {
            continue;
        }
        if el.attr("rel").is_some_and(|rel| {
            rel.split_ascii_whitespace()
                .any(|r| r.eq_ignore_ascii_case("next"))
        }) {
            let url = link_to(base, raw)?;
            if base.origin() != url.origin()
                || base == &url
                || (!out.next.is_empty() && out.next != url.as_str())
            {
                return Err("续页重复、跨域或不唯一，需核对实际分页".into());
            }
            out.next = url.into();
            continue;
        }
        if el.value().name() != "a"
            || out.discovered.len() >= 10
            || el
                .attr("rel")
                .is_some_and(|r| !r.is_empty() && r.contains("prev"))
        {
            continue;
        }
        let Ok(url) = link_to(base, raw) else {
            continue;
        };
        if url == *base
            || (url.query().is_none()
                && base.query().is_none()
                && url.as_str().trim_end_matches('/') == base.as_str().trim_end_matches('/'))
            || known.contains(url.as_str())
            || seen.contains(&url)
        {
            continue;
        }
        if let Some(label) = official::candidate(el, base, &url) {
            seen.insert(url.clone());
            out.discovered.push((label, url.into()));
        }
    }
    out.discovered.retain(|(_, url)| url != &out.next);
    Ok(())
}

fn gated(doc: &Html) -> Res<bool> {
    if doc
        .select(&selector(
            "input[type=password],iframe[src*=captcha],.g-recaptcha",
        )?)
        .next()
        .is_some()
    {
        return Ok(true);
    }
    for el in doc.select(&selector("title,h1,h2,form,main,p")?).take(150) {
        let text = el.text().collect::<String>().to_lowercase();
        if has(
            &text,
            &[
                "请登录",
                "请先登录",
                "请重新登录",
                "人机验证",
                "访问受限",
                "安全验证",
                "验证码验证",
                "登录后查看",
                "access denied",
                "captcha",
                "verify you are human",
                "please sign in",
                "sign in to continue",
            ],
        ) || matches!(text.trim(), "登录" | "登录页面" | "login" | "sign in")
        {
            return Ok(true);
        }
    }
    Ok(false)
}

fn property(el: ElementRef<'_>) -> String {
    el.attr("content")
        .or_else(|| el.attr("datetime"))
        .map(str::to_owned)
        .unwrap_or_else(|| el.inner_html())
}

fn microdata(doc: &Html) -> Res<Vec<Value>> {
    let mut rows = Vec::new();
    let props = selector("[itemprop]")?;
    let company_name = selector("[itemprop~=name]")?;
    let locality = selector("[itemprop~=addressLocality]")?;
    for card in doc
        .select(&selector("[itemscope][itemtype]")?)
        .filter(|el| {
            el.attr("itemtype")
                .unwrap_or_default()
                .split_ascii_whitespace()
                .any(|t| {
                    matches!(
                        t.trim_end_matches('/'),
                        "https://schema.org/JobPosting" | "http://schema.org/JobPosting"
                    )
                })
        })
        .take(LIMIT + 1)
    {
        let mut row = json!({"@type":"JobPosting"});
        let mut requirements = Vec::new();
        for field in card.select(&props).take(250) {
            // The nested organization's URL is not the posting's detail URL.
            if field
                .ancestors()
                .take_while(|parent| parent.id() != card.id())
                .filter_map(ElementRef::wrap)
                .any(|el| el.attr("itemscope").is_some())
            {
                continue;
            }
            let prop = field.attr("itemprop").unwrap_or_default();
            let nested =
                |sel: &Selector| feeds::plain(&property(field.select(sel).next().unwrap_or(field)));
            for key in prop.split_ascii_whitespace() {
                match key {
                    "title" | "datePosted" | "validThrough" | "salaryCurrency" => {
                        row[key] = json!(feeds::plain(&property(field)))
                    }
                    "url" => {
                        row[key] = json!(field
                            .attr("href")
                            .map(str::to_owned)
                            .unwrap_or_else(|| property(field)))
                    }
                    "description" => row[key] = json!(property(field)),
                    "hiringOrganization" => row["company"] = json!(nested(&company_name)),
                    "addressLocality" | "jobLocation" => row["city"] = json!(nested(&locality)),
                    "qualifications"
                    | "skills"
                    | "experienceRequirements"
                    | "educationRequirements"
                    | "requirements" => requirements.push(property(field)),
                    "baseSalary" => row["salary"] = json!(feeds::plain(&property(field))),
                    _ => {}
                }
            }
        }
        if !requirements.is_empty() {
            row["requirements"] = json!(requirements);
        }
        if row["url"].is_null() {
            if let Some(id) = card.attr("itemid") {
                row["url"] = json!(id);
            }
        }
        rows.push(row);
    }
    Ok(rows)
}

fn field<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or_default().trim()
}

// Preserve metadata used for reporting while delegating extraction of the
// actual posting (including dates and salary) to the desk's feed reader.
fn collect(
    v: &Value,
    implicit: bool,
    depth: usize,
    base: &Url,
    name: &str,
    rows: &mut Vec<(Job, bool)>,
) -> Res<()> {
    if depth > 7 {
        return Ok(());
    }
    if let Some(list) = v.as_array() {
        for item in list {
            collect(item, implicit, depth + 1, base, name, rows)?;
        }
        return Ok(());
    }
    if !v.is_object() {
        return Ok(());
    }
    let posted = v["@type"] == "JobPosting"
        || v["@type"]
            .as_array()
            .is_some_and(|a| a.iter().any(|t| t == "JobPosting"));
    let job_fields = [
        "jobTitle",
        "jd",
        "jobDescription",
        "company",
        "hiringOrganization",
        "qualifications",
        "jobLocation",
        "requirements",
        "jobRequirements",
        "jobPosting",
    ]
    .iter()
    .any(|k| v.get(*k).is_some());
    if posted
        || (implicit || job_fields)
            && v.get("@type").is_none()
            && ["title", "jobTitle", "name", "text"]
                .iter()
                .any(|k| !field(v, k).is_empty())
    {
        let encoded = serde_json::to_string(v).map_err(|_| "无法读取职位数据")?;
        if let Ok(jobs) = feeds::extract_jobs(base.as_str(), name, &encoded) {
            let explicit = [
                "requirements",
                "qualifications",
                "skills",
                "jobRequirements",
                "educationRequirements",
                "experienceRequirements",
            ]
            .iter()
            .any(|k| match &v[*k] {
                Value::String(s) => !s.trim().is_empty(),
                Value::Object(o) => !o.is_empty(),
                Value::Array(a) => !a.is_empty(),
                _ => false,
            });
            for mut j in jobs {
                if rows.len() >= LIMIT {
                    return Err("单页岗位过多，请选择更具体的公开栏目".into());
                }
                let requirements = explicit
                    || has(
                        &j.jd.to_lowercase(),
                        &[
                            "要求",
                            "任职条件",
                            "应聘条件",
                            "具备",
                            "资格",
                            "requirement",
                            "qualification",
                            "must have",
                            "what you bring",
                        ],
                    );
                j.batch = field(v, "batch").to_owned();
                rows.push((j, requirements));
            }
            return Ok(());
        }
    }
    for k in [
        "@graph",
        "mainEntity",
        "itemListElement",
        "item",
        "postings",
        "jobs",
        "results",
        "data",
        "items",
        "list",
    ] {
        if let Some(child) = v.get(k) {
            collect(
                child,
                implicit || matches!(k, "postings" | "jobs"),
                depth + 1,
                base,
                name,
                rows,
            )?;
        }
    }
    Ok(())
}

pub(super) fn parse(link: &str, name: &str, text: &str) -> Res<Output> {
    let base = feeds::check_web_link(link)?;
    let mut out = Output {
        page: Page {
            jobs: vec![],
            total: 0,
            offset: 0,
            scope: "公开结构化职位 · 当前页面".into(),
            missing: 0,
        },
        authoritative: false,
        next: String::new(),
        discovered: vec![],
    };
    let mut rows = Vec::new();
    if let Ok(data) = serde_json::from_str::<Value>(text) {
        for key in ["status", "code"] {
            let code = &data[key];
            if let Some(status @ 400..=599) = code.as_u64().or_else(|| code.as_str()?.parse().ok())
            {
                return Err(format!("公开职位接口返回错误 {status}，未采用本页"));
            }
        }
        if data["success"] == false {
            return Err("公开职位接口未成功返回，未采用本页".into());
        }
        collect(&data, data.is_array(), 0, &base, name, &mut rows)?;
    } else {
        let doc = Html::parse_document(text);
        if gated(&doc)? {
            return Err("公开职位页受阻，需要登录或验证，已暂停此入口".into());
        }
        for el in doc
            .select(&selector("script[type='application/ld+json']")?)
            .take(150)
        {
            if let Ok(v) = serde_json::from_str::<Value>(&el.text().collect::<String>()) {
                collect(&v, false, 0, &base, name, &mut rows)?;
            }
        }
        for v in microdata(&doc)? {
            collect(&v, false, 0, &base, name, &mut rows)?;
        }
        if rows.is_empty() {
            for v in official::postings(&doc, &base)? {
                collect(&v, false, 0, &base, name, &mut rows)?;
            }
            if !rows.is_empty() {
                out.page.scope = "官网公开职位正文 · 当前页面".into();
            }
        }
        links(&doc, &base, &mut out, &rows)?;
    }
    let mut seen = HashMap::new();
    let today = now();
    for (j, has_requirements) in rows {
        let mut notes = Vec::new();
        if !j.deadline.is_empty() && j.deadline < today {
            notes.push("原文截止时间已过期");
        }
        if !has_requirements {
            notes.push("未单列任职要求，待核原文");
        }
        let mut row = json!({"company":j.company,"title":j.title,"jd":j.jd,"source":j.source,"city":j.city,
          "pay":j.pay,"batch":j.batch,"source_date":j.source_date,"notes":notes.join(" · ")});
        if !j.deadline.is_empty() {
            row["deadline"] = json!(j.deadline);
        }
        if let Some(&prev) = seen.get(&j.source) {
            if out.page.jobs[prev] != row {
                return Err("同页多条岗位共用链接且内容不同，需核对独立职位链接".into());
            }
            continue;
        }
        seen.insert(j.source, out.page.jobs.len());
        out.page.missing += usize::from(!has_requirements);
        out.page.jobs.push(row);
    }
    out.discovered.retain(|(_, url)| !seen.contains_key(url));
    if out.page.jobs.is_empty() && out.discovered.is_empty() {
        return Err(
            "当前页面未提供可核实的岗位正文或招聘入口。暂不支持动态加载，请人工核查".into(),
        );
    }
    out.page.total = out.page.jobs.len() as u64;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: &str = "https://work.example.org/jobs?p=1";
    fn load(raw: &str) -> Res<Output> {
        parse(BASE, "示例公司", raw)
    }
    const JOB: &str = r#"{"@type":"JobPosting","title":"业务分析","url":"/positions/1","description":"负责项目协调和交付","qualifications":"英语四级","validThrough":"2001-04-06","datePosted":"2001-03-04"}"#;

    #[test]
    fn json_and_json_ld_preserve_expired_dates_and_qualifications() {
        for raw in [
            format!(r#"{{"jobs":[{JOB}]}}"#),
            format!(r#"<script type="application/ld+json">{{"@graph":[{JOB}]}}</script>"#),
        ] {
            let out = load(&raw).unwrap();
            assert!(!out.authoritative);
            assert_eq!(out.page.total, 1);
            assert_eq!(out.page.missing, 0);
            let row = &out.page.jobs[0];
            assert_eq!(row["deadline"], "2001-04-06 23:59:59");
            assert_eq!(row["source_date"], "2001-03-04");
            assert!(row["notes"].as_str().unwrap().contains("已过期"));
            assert!(row["jd"].as_str().unwrap().contains("英语四级"));
        }
    }

    #[test]
    fn nested_microdata_and_only_explicit_same_site_pagination() {
        let page = r#"<link rel="next" href="?p=2">
            <section itemscope itemtype="https://schema.org/JobPosting">
             <meta itemprop="title" content="校招销售顾问">
             <div itemprop="hiringOrganization" itemscope><strong itemprop="name">示例企业</strong></div>
             <div itemprop="jobLocation" itemscope><span itemprop="addressLocality">苏州</span></div>
             <a itemprop="url" href="/postings/42">职位详情</a>
             <p itemprop="description">为客户讲解产品<script>alert(1)</script>。</p>
             <p itemprop="qualifications">可以用项目经历替代实习</p>
             <time itemprop="datePosted" datetime="2026-01-02">昨日</time>
            </section>
            <a rel="NEXT alternate" href="?p=2">下一页</a>"#;
        let out = load(page).unwrap();
        assert_eq!(out.next, "https://work.example.org/jobs?p=2");
        assert_eq!(out.page.jobs.len(), 1);
        assert_eq!(out.page.missing, 0);
        let row = &out.page.jobs[0];
        assert_eq!(row["company"], "示例企业");
        assert_eq!(row["source"], "https://work.example.org/postings/42");
        assert_eq!(row["source_date"], "2026-01-02");
        assert_eq!(row["city"], "苏州");
        let jd = row["jd"].as_str().unwrap();
        assert!(jd.contains("讲解产品") && jd.contains("替代实习") && !jd.contains("alert"));
        assert!(out.discovered.is_empty());
    }

    #[test]
    fn nested_context_keeps_the_posting_title_and_employer_separate() {
        let raw = r#"<div itemtype="http://schema.org/JobPosting" itemscope>
          <a itemprop="url title" href="/jobs/11">项目交付</a>
          <div itemprop="hiringOrganization" itemscope>
            <meta itemprop="name" content="示例科技">
            <a itemprop="url" href="/about">企业介绍</a>
          </div>
          <div itemprop="description">跟进客户并输出交付报告</div>
          <div itemprop="jobLocation" itemscope><meta itemprop="addressLocality" content="重庆"></div>
        </div>"#;
        let out = load(raw).unwrap();
        let job = &out.page.jobs[0];
        assert_eq!(job["source"], "https://work.example.org/jobs/11");
        assert_eq!(job["company"], "示例科技");
        assert_eq!(job["title"], "项目交付");
        assert_eq!(job["city"], "重庆");
    }

    #[test]
    fn jobs_domain_does_not_turn_unrelated_links_into_new_portals() {
        let out = parse("https://jobs.example.org/","示例企业",
            r#"<a href="/about">关于我们</a><a href="/terms">隐私条款</a><a href="/campus">校园招聘</a>"#).unwrap();
        assert_eq!(out.discovered.len(), 1);
        assert_eq!(out.discovered[0].0, "校园招聘");
    }

    #[test]
    fn nested_json_list_keeps_job_fields_but_errors_stop() {
        let raw = r#"{"data":{"results":[{"title":"项目顾问","jobDescription":"协调项目各方","company":"示例集团","url":"/jobs/7","batch":"2026 校招"}]}}"#;
        assert_eq!(load(raw).unwrap().page.jobs[0]["batch"], "2026 校招");
        assert!(load(&format!(r#"{{"code":403,"jobs":[{JOB}]}}"#)).is_err());
    }

    #[test]
    fn unsafe_or_conflicting_next_is_never_followed() {
        for href in [
            BASE,
            "?p=1#fragment",
            "//other.example.org/jobs",
            "?token=x",
            "?sessionId=secret",
            "?code=x",
            "/login",
            "javascript:void(0)",
            "https://u:p@work.example.org/p2",
        ] {
            let html = format!(
                r#"<script type="application/ld+json">{JOB}</script><a rel="next" href="{href}">下一页</a>"#
            );
            assert!(load(&html).is_err(), "{href}");
        }
        let html = format!(
            r#"<script type="application/ld+json">{JOB}</script><a rel="next" href="?p=2"></a><link rel="next" href="?p=3">"#
        );
        assert!(load(&html).is_err());
        let html = format!(
            r#"<script type="application/ld+json">{JOB}</script><a href="?p=2">下一页</a>"#
        );
        assert!(load(&html).unwrap().next.is_empty());
    }

    #[test]
    fn discovers_bounded_public_candidates_without_following_them() {
        let html = r#"<a href="/campus">校园招聘</a><a href="/campus">校园招聘</a>
         <a href="https://jobs.example.net/">加入我们</a><a href="mailto:test@example.org">社招</a>
         <a href="/apply">申请岗位</a><a href="/login">招聘登录</a><a href="/careers?token=x">招聘</a>
         <a href="/contact">联系我们</a>"#;
        let out = load(html).unwrap();
        assert!(!out.authoritative && out.page.jobs.is_empty() && out.next.is_empty());
        assert_eq!(out.discovered.len(), 2);
        assert_eq!(out.discovered[0].1, "https://work.example.org/campus");
        assert_eq!(out.discovered[1].1, "https://jobs.example.net/");
        let many = (0..20)
            .map(|n| format!(r#"<a href="/campus/{n}">校招</a>"#))
            .collect::<String>();
        assert_eq!(load(&many).unwrap().discovered.len(), 10);
    }

    #[test]
    fn login_challenge_empty_or_error_never_become_completed_zero() {
        for html in [
            "",
            "[]",
            r#"{"jobs":[]}"#,
            "<p>用户中心</p>",
            "<title>请登录</title><a href='/career'>招聘</a>",
            "<form><input type='password'></form><a href='/careers'>加入我们</a>",
            "<p>请完成人机验证</p><a href='/campus'>校园招聘</a>",
            r#"{"title":"错误页面","description":"请重新登录"}"#,
            r#"{"title":"关于我们","description":"我们是一家企业"}"#,
        ] {
            assert!(load(html).is_err(), "{html}");
        }
    }

    #[test]
    fn identical_postings_collapse_ambiguous_postings_stop_and_missing_is_visible() {
        let out = load(&format!("[{JOB},{JOB}]")).unwrap();
        assert_eq!(out.page.jobs.len(), 1);
        let row =
            r#"{"title":"甲","company":"乙","description":"负责公开市场调研","url":"/jobs/1"}"#;
        let out = load(row).unwrap();
        assert_eq!(out.page.missing, 1);
        assert!(out.page.jobs[0]["notes"].as_str().unwrap().contains("待核"));
        assert!(load(&format!("[{row},{}]", row.replace("甲", "乙"))).is_err());
    }
}
