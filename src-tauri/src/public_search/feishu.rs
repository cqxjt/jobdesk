//! Public Feishu Hire boards. Portal metadata and website-path approach
//! informed by https://github.com/simonlin1212/Hiring-Radar/blob/dae32964f9c3b7289a85eac8693225e5248e7c82/parsers/feishu.py
//! Only query an explicitly selected path or the one declared by its own
//! public homepage. No path enumeration, browser impersonation or login.
use super::{Page, Requester};
use crate::{domain::Res, feeds};
use scraper::{Html, Selector};
use serde_json::{json, Value};
use std::collections::HashSet;

const PAGE_SIZE: u64 = 10;

fn valid_path(path: &str) -> bool {
    (1..=64).contains(&path.len())
        && path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn portal(url: &str) -> Res<url::Url> {
    let u = feeds::check_web_link(url)?;
    let tenant = u
        .domain()
        .and_then(|host| host.strip_suffix(".jobs.feishu.cn"))
        .unwrap_or_default();
    let path = u.path().strip_prefix('/').unwrap_or_default();
    if tenant.is_empty()
        || tenant.len() > 63
        || tenant.starts_with('-')
        || tenant.ends_with('-')
        || !tenant
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        || u.query().is_some()
        || u.fragment().is_some()
        || (!path.is_empty() && !valid_path(path.strip_suffix('/').unwrap_or(path)))
    {
        return Err("请选择飞书招聘域名下的公开门户首页，不含筛选参数或详情路径".into());
    }
    Ok(u)
}

pub(super) fn supports(url: &str) -> bool {
    portal(url).is_ok()
}

fn portal_path(html: &str) -> Res<String> {
    let doc = Html::parse_document(html);
    let selector = Selector::parse("script#js-websiteInfo").map_err(|_| "无法读取飞书门户配置")?;
    let mut configs = doc.select(&selector);
    let missing = "未取得飞书公开门户配置，请使用官网上具体招聘栏目入口";
    let first = configs.next().ok_or(missing)?;
    if configs.next().is_some() {
        return Err("飞书公开门户声明了多个入口，请指定具体栏目".into());
    }
    let config: Value =
        serde_json::from_str(&first.text().collect::<String>()).map_err(|_| missing)?;
    config["website_info"]["path"]
        .as_str()
        .filter(|s| valid_path(s))
        .map(str::to_owned)
        .ok_or_else(|| missing.into())
}

pub(super) async fn fetch(
    client: &mut Requester<'_>,
    url: &str,
    page: u32,
    name: &str,
) -> Res<Page> {
    let offset = u64::from(page.checked_sub(1).ok_or("飞书招聘页码从 1 开始")?) * PAGE_SIZE;
    let u = portal(url)?;
    let path = match u.path().trim_matches('/') {
        "" => portal_path(&client.get_text(url).await?)?,
        entry => entry.to_owned(),
    };
    let origin = u.origin().ascii_serialization();
    let base = format!("{origin}/{path}/");
    // An empty query covers the selected board, regardless of prior interests.
    let query = json!({
        "offset": offset, "limit": PAGE_SIZE, "keyword": "",
        "portal_type": 6, "portal_entrance": 1,
        "job_category_id_list": [], "tag_id_list": [], "location_code_list": [],
        "subject_id_list": [], "recruitment_id_list": [], "job_function_id_list": [],
        "storefront_id_list": []
    });
    let body = client
        .post_json(&format!("{origin}/api/v1/search/job/posts"), &base, query)
        .await?;
    parse(&body, &base, offset, name)
}

fn parse(body: &Value, base: &str, offset: u64, name: &str) -> Res<Page> {
    if body["code"] != 0 {
        return Err("飞书公开清单受阻或响应异常，已停止此入口".into());
    }
    let data = &body["data"];
    let total = data["count"].as_u64().ok_or("飞书清单未返回岗位总数")?;
    let posts = data["job_post_list"]
        .as_array()
        .ok_or("飞书未返回公开岗位列表")?;
    if (offset != 0 && offset >= total)
        || posts.len() as u64 != total.saturating_sub(offset).min(PAGE_SIZE)
    {
        return Err("飞书公布总数与本页条数不符，请核查页码及清单变化".into());
    }
    let mut ids = HashSet::new();
    let mut jobs = Vec::with_capacity(posts.len());
    let mut missing = 0;
    for post in posts {
        let id = text(&post["id"]);
        if id.is_empty()
            || id.len() > 24
            || !id.bytes().all(|b| b.is_ascii_digit())
            || !ids.insert(id)
        {
            return Err("飞书本页职位编号缺失、异常或重复，未推进页码".into());
        }
        let (job, incomplete) = posting(post, base, name, id)?;
        jobs.push(job);
        missing += usize::from(incomplete);
    }
    let path = base
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or_default();
    Ok(Page {
        jobs,
        total,
        offset,
        scope: format!("飞书公开清单 · {path}"),
        missing,
    })
}

fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_default().trim()
}

fn date(value: &Value) -> String {
    let Some(ms) = value.as_i64().filter(|v| *v > 0) else {
        return String::new();
    };
    chrono::DateTime::from_timestamp_millis(ms)
        .zip(chrono::FixedOffset::east_opt(8 * 3600))
        .map(|(t, zone)| t.with_timezone(&zone).format("%Y-%m-%d").to_string())
        .unwrap_or_default()
}

// Numeric codes observed alongside the public card labels. New codes are
// deliberately left unclassified. Never treat an unknown as a hard gate.
fn criteria(info: &Value) -> Vec<String> {
    let mut terms = Vec::new();
    let degree = match info["required_degree"].as_u64() {
        Some(4) => "高中及以上",
        Some(5) => "大专及以上",
        Some(6) => "本科及以上",
        Some(7) => "硕士及以上",
        Some(8) => "博士及以上",
        Some(20) => "学历要求不限",
        _ => text(&info["education"]),
    };
    let years = match info["experience"].as_u64() {
        Some(1) => "工作年限不限",
        Some(2) => "应届毕业生",
        Some(3) => "1 年以下工作经验",
        Some(4) => "1-3 年工作经验",
        Some(5) => "3-5 年工作经验",
        Some(6) => "5-7 年工作经验",
        Some(7) => "7-10 年工作经验",
        Some(8) => "10 年以上工作经验",
        _ => text(&info["experience"]),
    };
    if !degree.is_empty() {
        terms.push(format!("官网学历要求：{degree}"));
    }
    if !years.is_empty() {
        terms.push(format!("官网工作年限：{years}"));
    }
    terms
}

fn posting(post: &Value, base: &str, name: &str, id: &str) -> Res<(Value, bool)> {
    let title = text(&post["title"]);
    if title.is_empty() {
        return Err("飞书职位标题缺失，未推进页码".into());
    }
    let info = &post["job_post_info"];
    let mut jd = criteria(info);
    let mut notes = vec![format!("飞书公开职位 {id}")];
    let mut missing = false;
    for (label, key) in [("岗位职责", "description"), ("任职要求", "requirement")] {
        let raw = [text(&post[key]), text(&info[key])]
            .into_iter()
            .find(|s| !s.is_empty())
            .unwrap_or_default();
        let value = if raw.contains("</") || raw.contains("<br") {
            feeds::plain(raw)
        } else {
            raw.to_owned()
        };
        if value.is_empty() {
            notes.push(format!("{label}未提供，待核"));
            missing = true;
        } else {
            jd.push(format!("{label}\n{value}"));
        }
    }
    if jd.is_empty() {
        jd.push("官网未提供职责及任职要求，需核对详情".into());
    }
    let mut cities = Vec::new();
    for entry in post["city_list"].as_array().into_iter().flatten() {
        let city = text(&entry["name"]);
        if !city.is_empty() && !cities.contains(&city) {
            cities.push(city);
        }
    }
    if cities.is_empty() {
        cities.push(text(&post["city_info"]["name"]));
    }
    for field in [
        &post["code"],
        &post["recruit_type"]["name"],
        &post["job_function"]["name"],
    ] {
        let label = text(field);
        if !label.is_empty() {
            notes.push(label.to_owned());
        }
    }
    let subject = &post["job_subject"]["name"];
    let batch = [
        text(&subject["zh_cn"]),
        text(&subject["i18n"]),
        text(subject),
        text(&post["recruit_type"]["parent"]["name"]),
    ]
    .into_iter()
    .find(|s| !s.is_empty())
    .unwrap_or_default();
    let pay = match (
        info["min_salary"].as_u64(),
        info["max_salary"].as_u64(),
        text(&info["currency"]),
    ) {
        (Some(min), Some(max), unit) if min > 0 && max >= min && !unit.is_empty() => {
            format!("官网范围 {min}–{max} {unit}，周期与构成待核")
        }
        _ => String::new(),
    };
    Ok((
        json!({
            "title": title, "company": name, "external_id":id, "source": format!("{base}position/{id}/detail"),
            "city": cities.join("、"), "batch": batch, "source_date": date(&post["publish_time"]),
            "jd": jd.join("\n"), "notes": notes.join(" · "), "pay":pay
        }),
        missing,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: &str = "https://example.jobs.feishu.cn/campus/";
    fn entry(id: &str) -> Value {
        json!({"id":id, "title":"用户体验", "description":"组织调研\n交付报告", "requirement":"项目经验可替代实习\n计算机优先",
            "publish_time":1704038400000_i64, "job_subject":{"name":{"zh_cn":"校招秋季批次"}},
            "city_list":[{"name":"杭州"},{"name":"苏州"},{"name":"杭州"}],
            "job_post_info":{"required_degree":6,"experience":2,"min_salary":5000,"max_salary":7000,"currency":"CNY"}})
    }

    fn sample(total: u64, rows: Vec<Value>) -> Value {
        json!({"code":0,"data":{"count":total,"job_post_list":rows}})
    }

    #[test]
    fn accepts_only_tenant_roots_and_portals() {
        for u in [
            BASE,
            "https://one.jobs.feishu.cn",
            "https://two.jobs.feishu.cn/870797",
            "https://first-team.jobs.feishu.cn/annual_jobs/",
        ] {
            assert!(supports(u), "{u}");
        }
        for u in [
            "https://jobs.feishu.cn",
            "https://a.jobs.feishu.cn.invalid/",
            "https://x.jobs.feishu.cn/../app?a=1",
            "https://abc.jobs.feishu.cn/position/1/detail",
            "https://a.jobs.feishu.cn/x%2fy",
            "https://example.test@a.jobs.feishu.cn/campus",
            "https://a.b.jobs.feishu.cn/",
            "https://a.jobs.feishu.cn//campus",
            "http://a.jobs.feishu.cn/campus",
        ] {
            assert!(!supports(u), "{u}");
        }
    }

    #[test]
    fn derives_one_path_only_from_public_portal_metadata() {
        let home = |p: &str| {
            format!(
                "<script type='application/json' id='js-websiteInfo'>{}</script>",
                json!({"website_info":{"path":p}})
            )
        };
        assert_eq!(portal_path(&home("index")).unwrap(), "index");
        for bad in [
            "",
            "../index",
            "//example.org",
            "x?auth=1",
            "a/position/1",
            "x\r\nInjected",
        ] {
            assert!(portal_path(&home(bad)).is_err());
        }
        assert!(portal_path("<html>请登录</html>").is_err());
        assert!(portal_path(&(home("campus") + &home("index"))).is_err());
    }

    #[test]
    fn preserves_full_role_conditions_and_stable_detail_links() {
        let p = parse(
            &sample(11, vec![entry("7611111111111111111")]),
            BASE,
            10,
            "示例企业",
        )
        .unwrap();
        assert_eq!((p.offset, p.total, p.missing, p.jobs.len()), (10, 11, 0, 1));
        let job = &p.jobs[0];
        assert_eq!(
            job["source"],
            format!("{BASE}position/7611111111111111111/detail")
        );
        assert_eq!(job["city"], "杭州、苏州");
        assert_eq!(job["source_date"], "2024-01-01");
        assert_eq!(job["batch"], "校招秋季批次");
        let jd = job["jd"].as_str().unwrap();
        for part in [
            "本科及以上",
            "应届毕业生",
            "组织调研\n交付报告",
            "项目经验可替代实习\n计算机优先",
        ] {
            assert!(jd.contains(part), "{part}");
        }
        assert!(job["pay"].as_str().unwrap().contains("周期"));
    }

    #[test]
    fn comparisons_do_not_trigger_html_normalization() {
        let mut row = entry("9");
        let terms = "响应 <5ms  且  吞吐 >15Mbps\n可另行协商";
        row["requirement"] = json!(terms);
        let p = parse(&sample(1, vec![row]), BASE, 0, "示例企业").unwrap();
        assert!(p.jobs[0]["jd"].as_str().unwrap().contains(terms));
    }

    #[test]
    fn incomplete_posting_is_visible_and_marked() {
        let mut row = entry("3");
        row["requirement"] = Value::Null;
        let p = parse(&sample(1, vec![row]), BASE, 0, "示例企业").unwrap();
        assert_eq!(p.missing, 1);
        assert!(p.jobs[0]["notes"].as_str().unwrap().contains("待核"));
        assert!(p.jobs[0]["jd"].as_str().unwrap().contains("交付报告"));
    }

    #[test]
    fn rejects_ambiguous_empty_repeated_and_malformed_pages() {
        assert!(parse(&sample(0, vec![]), BASE, 0, "测试")
            .unwrap()
            .jobs
            .is_empty());
        for response in [
            json!({"code":401,"data":{"count":0,"job_post_list":[]}}),
            json!({"code":0,"data":{"count":0}}),
            sample(1, vec![]),
            sample(2, vec![entry("2"), entry("2")]),
            sample(1, vec![entry("../apply")]),
            sample(20, vec![entry("1")]),
        ] {
            assert!(parse(&response, BASE, 0, "测试").is_err());
        }
        assert!(parse(&sample(10, vec![]), BASE, 10, "测试").is_err());
    }
}
