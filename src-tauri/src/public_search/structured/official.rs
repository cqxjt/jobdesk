//! Static employer HTML. Link text is evidence of an entrance only.
//! A posting additionally needs an independent title and actual duties.
use super::{has, json, link_to, selector, ElementRef, Html, Res, Selector, Url, Value, LIMIT};

fn excluded(el: ElementRef<'_>) -> bool {
    matches!(
        el.value().name(),
        "script" | "style" | "template" | "noscript" | "form" | "button" | "svg"
    ) || el.attr("hidden").is_some()
        || el.attr("aria-hidden") == Some("true")
        || el.attr("style").is_some_and(|s| {
            let style = s.replace(' ', "").to_ascii_lowercase();
            style.contains("display:none") || style.contains("visibility:hidden")
        })
}

pub(super) fn hidden(el: ElementRef<'_>) -> bool {
    excluded(el) || el.ancestors().filter_map(ElementRef::wrap).any(excluded)
}

fn text(el: ElementRef<'_>, limit: usize) -> String {
    let mut value = String::new();
    for node in el.descendants() {
        if let Some(part) = node.value().as_text() {
            if node
                .ancestors()
                .filter_map(ElementRef::wrap)
                .take_while(|p| p.id() != el.id())
                .any(excluded)
            {
                continue;
            }
            for word in part.split_whitespace() {
                if !value.is_empty() {
                    value.push(' ');
                }
                value.push_str(word);
                if value.len() > limit * 4 {
                    return String::new();
                }
            }
        }
    }
    if value.chars().count() > limit {
        String::new()
    } else {
        value
    }
}

fn recruiting(s: &str) -> bool {
    has(
        s,
        &[
            "招聘",
            "职缺",
            "加入我们",
            "人才引进",
            "招贤",
            "校招",
            "社招",
            "实习机会",
            "实习生招募",
            "岗位列表",
            "在招职位",
            "职位列表",
            "人才招募",
            "人才需求",
            "career",
            "jobs",
            "recruit",
            "join us",
            "open positions",
            "campus",
            "vacancies",
            "job openings",
        ],
    )
}

fn job_path(s: &str) -> bool {
    has(
        s,
        &[
            "/position/",
            "/positions/",
            "/postings/",
            "/job/",
            "/jobdetail",
            "/job-detail",
            "/job_detail",
            "/position-detail",
            "/positiondetail",
            "/joblist",
            "/job-list",
            "/jobs.",
            "/vacancy/",
            "/zhaopin/",
            "/gangwei/",
        ],
    )
}

pub(super) fn candidate(el: ElementRef<'_>, base: &Url, url: &Url) -> Option<String> {
    let mut label = text(el, 80);
    if label.is_empty() {
        label = el
            .attr("aria-label")
            .or_else(|| el.attr("title"))
            .or_else(|| {
                el.descendants()
                    .filter_map(ElementRef::wrap)
                    .find_map(|img| img.attr("alt"))
            })?
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
    }
    let lower = label.to_lowercase();
    if label.is_empty()
        || label.chars().count() > 80
        || label.contains('@')
        || has(
            &lower,
            &[
                "投递",
                "申请",
                "登录",
                "注册",
                "联系hr",
                "在线咨询",
                "立即沟通",
                "下一页",
                "上一页",
                "apply",
                "sign in",
                "log in",
                "sign up",
                "subscribe",
            ],
        )
    {
        return None;
    }
    let path = url.path().to_ascii_lowercase();
    if [
        ".exe", ".msi", ".js", ".zip", ".rar", ".pdf", ".doc", ".docx", ".xls", ".xlsx", ".png",
        ".jpg", ".mp4",
    ]
    .iter()
    .any(|ext| path.ends_with(ext))
    {
        return None;
    }
    let host = url.domain().unwrap_or_default();
    let from_jobs = recruiting(&base.path().to_ascii_lowercase())
        || job_path(base.path())
        || base.domain().is_some_and(|d| {
            d.starts_with("jobs.") || d.starts_with("careers.") || d.ends_with(".mokahr.com")
        });
    let card_link = el
        .ancestors()
        .filter_map(ElementRef::wrap)
        .take(6)
        .any(|ancestor| {
            ancestor.attr("class").is_some_and(|classes| {
                classes.split_ascii_whitespace().any(|c| {
                    matches!(
                        c,
                        "job-card"
                            | "job-item"
                            | "position-card"
                            | "position-item"
                            | "job-title"
                            | "position-title"
                            | "job-list"
                            | "position-list"
                    )
                })
            }) || ancestor.attr("data-job-id").is_some()
                || ancestor.attr("data-position-id").is_some()
        });
    let details = card_link
        || has(
            &lower,
            &[
                "职位详情",
                "岗位详情",
                "查看职位",
                "查看岗位",
                "职位信息",
                "岗位信息",
                "查看职缺",
                "job details",
                "view job",
            ],
        )
        || url.query_pairs().any(|(k, v)| {
            !v.is_empty()
                && matches!(
                    k.to_ascii_lowercase().as_str(),
                    "jobid" | "job_id" | "positionid" | "postid" | "jobadid"
                )
        })
        || (from_jobs
            && (has(
                &path,
                &[
                    "/detail/",
                    "/detail.",
                    "/notice/",
                    "/notice.",
                    "/announcement/",
                ],
            ) || has(&lower, &["简章", "招聘公告", "岗位公告", "招考公告"])));
    let portal = host.ends_with(".mokahr.com")
        || host.ends_with(".zhiye.com")
        || host.ends_with(".jobs.feishu.cn")
        || (url.path() == "/" && recruiting(host));
    (recruiting(&lower)
        || recruiting(&path)
        || job_path(&path)
        || details
        || (portal && url.origin() != base.origin()))
    .then_some(label)
}

fn field(el: ElementRef<'_>, sel: &Selector, limit: usize) -> String {
    el.select(sel)
        .filter(|e| !hidden(*e))
        .map(|e| text(e, limit))
        .find(|s| !s.is_empty())
        .unwrap_or_default()
}

fn strip_label<'a>(s: &'a str, labels: &[&str]) -> &'a str {
    let trimmed = s.trim();
    for label in labels {
        if let Some(value) = trimmed.strip_prefix(label) {
            return value.trim_start_matches([' ', '：', ':', '】']).trim();
        }
    }
    trimmed
}

const DUTIES: &[&str] = &[
    "岗位职责",
    "职位职责",
    "工作职责",
    "岗位描述",
    "职位描述",
    "工作内容",
    "岗位内容",
    "职责描述",
    "Job Description",
    "Responsibilities",
];
const REQUIREMENTS: &[&str] = &[
    "任职要求",
    "岗位要求",
    "职位要求",
    "任职资格",
    "任职条件",
    "资格要求",
    "应聘条件",
    "Requirements",
    "Qualifications",
];

fn labeled_body(raw: &str) -> (&str, &str) {
    let Some(start) = DUTIES.iter().filter_map(|s| raw.find(s)).min() else {
        return ("", "");
    };
    let body = &raw[start..];
    let end = [
        "立即申请",
        "立即投递",
        "投递简历",
        "申请职位",
        "相关职位",
        "推荐职位",
        "联系方式",
        "返回列表",
        "Apply now",
    ]
    .iter()
    .filter_map(|s| body.find(s))
    .min()
    .unwrap_or(body.len());
    let body = &body[..end];
    let split = REQUIREMENTS
        .iter()
        .filter_map(|s| body.find(s))
        .min()
        .unwrap_or(body.len());
    (
        strip_label(&body[..split], DUTIES),
        strip_label(&body[split..], REQUIREMENTS),
    )
}

pub(super) fn postings(doc: &Html, base: &Url) -> Res<Vec<Value>> {
    let cards = selector(".job-card,.job-item,.job-detail,.position-card,.position-item,.position-detail,.job-list > li,.position-list > li,[data-job-id],[data-position-id],article")?;
    let mut items = doc
        .select(&cards)
        .filter(|e| !hidden(*e))
        .filter(|e| e.select(&cards).next().is_none())
        .take(LIMIT + 1)
        .collect::<Vec<_>>();
    if items.len() > LIMIT {
        return Err("单页岗位卡片过多，请选择更具体的栏目".into());
    }
    if items.is_empty() {
        let body = selector("body")?;
        if let Some(main) = doc
            .select(&selector("main")?)
            .next()
            .or_else(|| doc.select(&body).next())
        {
            if !hidden(main) {
                items.push(main)
            }
        }
    }
    let title = selector(".job-title,.position-title,.job-name,.position-name,[data-field=title]")?;
    let heading = selector("h1,h2,h3,h4")?;
    let desc = selector(".job-description,.job-desc,.position-description,.position-desc,.job-duty,.job-duties,.job-responsibilities,.responsibilities,[data-field=description]")?;
    let req = selector(".job-requirements,.job-requirement,.position-requirements,.requirements,.qualifications,[data-field=requirements]")?;
    let city = selector(".job-city,.job-location,.position-location,.location,[data-field=city]")?;
    let pay = selector(".job-salary,.salary,.job-pay,[data-field=salary]")?;
    let company = selector(".company-name,.job-company,[data-field=company]")?;
    let links = selector("a[href]")?;
    let multiple = items.len() > 1;
    let mut result = Vec::new();
    for item in items {
        if item.select(&title).filter(|e| !hidden(*e)).take(2).count() > 1 {
            // Never combine the title from one posting with another's duties.
            continue;
        }
        let mut name = field(item, &title, 125);
        if name.is_empty() {
            name = field(item, &heading, 125)
        }
        if name.is_empty() && !matches!(item.value().name(), "body" | "main") {
            name = field(item, &links, 125)
        }
        let name = strip_label(&name, &["岗位名称", "职位名称", "招聘岗位", "招聘职位"]);
        if name.chars().count() < 2
            || name.contains('@')
            || has(
                name,
                &[
                    "招聘公告",
                    "招生简章",
                    "招聘简章",
                    "招聘启事",
                    "招考公告",
                    "招聘通知",
                    "招聘计划",
                    "职位列表",
                    "加入我们",
                    "查看详情",
                    "岗位职责",
                    "职位描述",
                    "立即申请",
                    "立即投递",
                ],
            )
            || matches!(
                name,
                "校园招聘"
                    | "社会招聘"
                    | "职位详情"
                    | "岗位详情"
                    | "招聘"
                    | "企业简介"
                    | "人才招聘"
            )
        {
            continue;
        }
        let description = field(item, &desc, 12000);
        let requirements = field(item, &req, 4200);
        let raw = text(item, 18000);
        let (body, qualification) = labeled_body(&raw);
        let jd = if description.is_empty() {
            body
        } else {
            strip_label(&description, DUTIES)
        };
        let conditions = if requirements.is_empty() {
            qualification
        } else {
            strip_label(&requirements, REQUIREMENTS)
        };
        if jd.chars().count() < 4
            || jd.chars().count() > 13000
            || has(jd, &["请登录", "立即申请", "点击查看详情", "加载中"])
        {
            continue;
        }
        let href = item
            .select(&links)
            .filter(|e| !hidden(*e) && e.attr("download").is_none() && e.attr("onclick").is_none())
            .find(|e| {
                let label = text(*e, 125);
                label == name
                    || has(
                        &label,
                        &["职位详情", "岗位详情", "查看详情", "查看职位", "查看岗位"],
                    )
            })
            .and_then(|e| e.attr("href"));
        let url = match href {
            Some(href) => match link_to(base, href) {
                Ok(link) if link.origin() == base.origin() => link,
                _ => continue,
            },
            None if !multiple => base.clone(),
            None => continue,
        };
        if multiple && url == *base {
            continue;
        }
        let city = field(item, &city, 70);
        let pay = field(item, &pay, 180);
        result.push(json!({
            "@type":"JobPosting","title":name, "url":url.as_str(),
            "company":field(item,&company,96), "description":jd,"requirements":conditions,
            "city":strip_label(&city,&["工作地点","工作城市","工作地区"]),
            "salary":strip_label(&pay,&["薪资范围","薪资待遇","薪资","月薪"])
        }));
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::super::parse;
    use crate::public_search::inventory;

    const BASE: &str = "https://example.org/careers/";
    #[test]
    fn links_are_review_candidates_not_jobs_or_pagination() {
        let doc = r#"
            <a href="/campus" aria-label="校园招聘"></a>
            <a href="../news/16">研发中心公开招聘公告</a>
            <a href="/position/17">交付工程师</a>
            <a href="https://other.example.org/abc">岗位详情</a>
            <a href="https://app.mokahr.com/campus-recruitment/demo/23">查看全部机会</a>
            <a href="/position/17">重复职位</a>
            <a href="https://jobs.51job.com/job/8">查看职位</a>
            <a href="/news/terms">公司新闻</a>
        "#;
        let out = parse(BASE, "样例", doc).unwrap();
        assert!(!out.authoritative && out.next.is_empty() && out.page.jobs.is_empty());
        assert_eq!(out.discovered.len(), 6);
        assert_eq!(out.discovered[0].0, "校园招聘");
        assert_eq!(out.discovered[1].1, "https://example.org/news/16");
        assert_eq!(out.discovered[2].0, "交付工程师");
        assert_eq!(out.discovered[3].1, "https://other.example.org/abc");
        assert_eq!(
            inventory().route(&out.discovered[4].1).unwrap(),
            "jobdesk.source.moka"
        );
        assert!(inventory().route(&out.discovered[5].1).is_err());
        assert!(!inventory().validate_coverage(BASE, &out).unwrap());
    }

    #[test]
    fn static_card_requires_public_detail_and_body_and_preserves_explicit_fields() {
        let doc = r#"
            <article class="job-card"><h2><a href="/jobs/1">交付顾问</a></h2>
            <span class="job-location">工作地点：苏州</span><span class="salary">薪资：8千至1万元</span>
            <div class="job-description">负责公开项目交付<script>unsafe()</script><span hidden>隐藏信息</span></div>
            <p class="requirements">任职要求：有宣讲经验</p><button>立即投递</button></article>
            <article><h2><a href="/jobs/2">销售助理</a></h2></article>
            <article class="job-card"><h2><a href="https://other.example.org/open/3">运营</a></h2><p>岗位职责：负责宣讲活动</p></article>
        "#;
        let out = parse(BASE, "示例企业", doc).unwrap();
        assert_eq!(out.page.total, 1);
        assert_eq!(out.page.missing, 0);
        assert!(!out.authoritative);
        let row = &out.page.jobs[0];
        assert_eq!(row["title"], "交付顾问");
        assert_eq!(row["company"], "示例企业");
        assert_eq!(row["source"], "https://example.org/jobs/1");
        assert_eq!(row["city"], "苏州");
        assert_eq!(row["pay"], "8千至1万元");
        assert_eq!(row["jd"], "负责公开项目交付\n有宣讲经验");
        assert_eq!(out.discovered.len(), 2);
        assert_eq!(out.discovered[0].0, "销售助理");
        assert_eq!(out.discovered[1].0, "运营");
    }

    #[test]
    fn standalone_detail_needs_duties_and_cannot_infer_company_wide_coverage() {
        let doc = "<main><h1>产品运营</h1><h2>岗位职责</h2><p>组织渠道活动</p><a href='/apply'>立即申请</a></main>";
        let mut out = parse(BASE, "样例", doc).unwrap();
        assert_eq!(out.page.jobs[0]["source"], BASE);
        assert_eq!(out.page.jobs[0]["jd"], "组织渠道活动");
        assert_eq!(out.page.missing, 1);
        assert!(!inventory().validate_coverage(BASE, &out).unwrap());
        out.authoritative = true;
        assert!(inventory().validate_coverage(BASE, &out).is_err());
        for raw in [
            "<h1>企业招聘公告</h1><p>岗位职责：详见附件说明</p>",
            "<h1>产品运营</h1><p>薪资面议</p>",
            "<h1>产品运营</h1><script>岗位职责：组织渠道活动</script>",
            "<div id='app'></div><script src='bundle.js'></script>",
        ] {
            assert!(parse(BASE, "样例", raw).is_err(), "{raw}");
        }
    }

    #[test]
    fn hidden_action_and_signed_links_are_not_candidates_or_continuations() {
        let doc = r#"
            <a href="/careers">重复招聘入口</a>
            <a href="/careers/open">公开招聘</a>
            <a href="/job/%61pply">职位详情</a>
            <a href="/job/subscribe">职位详情</a>
            <a href="/job/1?action=apply">岗位详情</a>
            <a href="/job/2?signature=xyz">岗位详情</a>
            <a href="/job/3" hidden>职位详情</a>
            <a href="/job/4" download>招聘公告</a>
            <form><a href="/job/5">职位详情</a></form>
            <a href="javascript:open()">招聘</a>
            <a href="/job/6" onclick="submit()">职位详情</a>
        "#;
        let mut out = parse(BASE, "样例", doc).unwrap();
        assert_eq!(out.discovered.len(), 1);
        for next in [
            "https://example.org/submit",
            "https://example.org/jobs?access_token=value",
            "https://other.example.org/jobs",
        ] {
            out.next = next.into();
            assert!(inventory().validate_coverage(BASE, &out).is_err());
        }
    }
}
