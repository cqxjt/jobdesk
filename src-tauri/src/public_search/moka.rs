//! A public Moka board is a page, not an enumerable API. No API discovery,
//! script execution, URL synthesis, login session or tenant traversal.
use super::{structured, Output};
use crate::{domain::Res, feeds};
use url::Url;

pub(super) fn supports(url: &Url) -> bool {
    if !url
        .domain()
        .is_some_and(|host| host.ends_with(".mokahr.com"))
        || structured::link_to(url, url.as_str()).is_err()
    {
        return false;
    }
    let Some(mut segments) = url.path_segments() else {
        return false;
    };
    let public = matches!(
        segments.next(),
        Some("campus-recruitment" | "experienced-recruitment" | "social-recruitment")
    );
    public
        && segments.next().is_some_and(|tenant| {
            !tenant.is_empty()
                && tenant.len() <= 96
                && tenant
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
        })
        && segments.all(|s| {
            !matches!(
                s.to_ascii_lowercase().as_str(),
                "api" | "admin" | "user" | "account" | "resume"
            )
        })
}

pub(super) fn parse(link: &str, name: &str, text: &str) -> Res<Output> {
    let base = feeds::check_web_link(link)?;
    if !supports(&base) {
        return Err("请核对 Moka 公开招聘栏目地址，动态路由需人工核查".into());
    }
    let mut page = structured::parse(link, name, text).map_err(|e| format!("Moka 公开页 · {e}"))?;
    // One Moka host can serve many employers. Even a same-origin rel=next
    // may change tenant. Only query pagination on the selected board is safe.
    if !page.next.is_empty() && feeds::check_web_link(&page.next)?.path() != base.path() {
        return Err("Moka 续页变更了招聘栏目，请人工核对".into());
    }
    page.page.scope = "Moka 公开招聘 · 当前页面".into();
    Ok(page)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::public_search::{automatic, inventory};
    const BASE: &str = "https://app.mokahr.com/campus-recruitment/example/123";
    #[test]
    fn only_explicit_public_boards_are_readable() {
        for url in [
            BASE,
            "https://app.mokahr.com/experienced-recruitment/example/456",
        ] {
            assert_eq!(inventory().route(url).unwrap(), "jobdesk.source.moka");
        }
        for url in [
            "https://app.mokahr.com/",
            "https://app.mokahr.com/api/jobs",
            "https://app.mokahr.com/campus-recruitment/a/123#/",
            "https://app.mokahr.com/campus-recruitment/a/123/apply",
            "https://app.mokahr.com/campus-recruitment/a/123?signature=x",
            "https://app.mokahr.com./campus-recruitment/a/123",
        ] {
            assert!(!automatic(url), "{url}");
        }
        assert_eq!(
            inventory()
                .route("https://mokahr.com.example.org/jobs")
                .unwrap(),
            "jobdesk.source.structured"
        );
    }

    #[test]
    fn static_jobs_are_observations_and_dynamic_shells_stop() {
        let html = r#"<script type="application/ld+json">{"@type":"JobPosting","title":"测试岗位","description":"负责维护客户资料"}</script>"#;
        let mut out = parse(BASE, "示例", html).unwrap();
        assert!(!inventory().validate_coverage(BASE, &out).unwrap());
        assert_eq!(out.page.jobs[0]["source"], BASE);
        out.authoritative = true;
        assert!(inventory().validate_coverage(BASE, &out).is_err());
        assert!(parse(
            BASE,
            "示例",
            "<div id='app'></div><script src='/app.js'></script>"
        )
        .unwrap_err()
        .contains("动态"));
        assert!(parse(BASE, "示例", "<p>请先登录</p>")
            .unwrap_err()
            .contains("受阻"));
        let next = format!("{html}<link rel='next' href='?page=2'>");
        assert_eq!(
            parse(BASE, "示例", &next).unwrap().next,
            format!("{BASE}?page=2")
        );
        let cross = format!("{html}<link rel='next' href='/campus-recruitment/other/23'>");
        assert!(parse(BASE, "示例", &cross).is_err());
    }
}
