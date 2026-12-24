//! The only binding between a manifest and executable Rust code. The browser
//! and upstream projects cannot supply an executable, predicate or argv.
use super::{beisen, feishu, moka, structured, tencent, Output, Request, Requester};
use crate::{
    core::extensions::{Manifest, Mode},
    domain::Res,
};
use serde_json::{json, Value};
use std::sync::LazyLock;
use url::Url;

#[derive(Clone, Copy)]
enum Driver {
    Tencent,
    Feishu,
    Beisen,
    Moka,
    Structured,
    None,
}

pub(super) struct Extension {
    id: &'static str,
    metadata: Res<Manifest>,
    matches: fn(&Url) -> bool,
    driver: Driver,
}

macro_rules! source {
    ($slug:literal, $mode:ident, $driver:ident, $matches:expr) => {{
        const ID: &str = concat!("jobdesk.source.", $slug);
        const RAW: &str = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../extensions/sources/",
            $slug,
            "/manifest.json"
        ));
        Extension {
            id: ID,
            metadata: Manifest::parse(RAW, ID, Mode::$mode),
            matches: $matches,
            driver: Driver::$driver,
        }
    }};
}

fn site(u: &Url, root: &str) -> bool {
    u.domain().is_some_and(|host| {
        let host = host.trim_end_matches('.');
        host == root || host.strip_suffix(root).is_some_and(|s| s.ends_with('.'))
    })
}

// A protected domain always wins over the structural fallback. An invalid
// manifest disables its own route, without trying a less specific driver.
static SOURCES: LazyLock<Vec<Extension>> = LazyLock::new(|| {
    vec![
        source!("boss", Manual, None, |u| site(u, "zhipin.com")),
        source!("zhaopin", Manual, None, |u| site(u, "zhaopin.com")),
        source!("tencent-campus", Builtin, Tencent, |u| site(
            u,
            "join.qq.com"
        )),
        source!("tencent-social", Builtin, Tencent, |u| site(
            u,
            "careers.tencent.com"
        )),
        source!("feishu", Builtin, Feishu, |u| site(u, "jobs.feishu.cn")),
        source!("beisen", Builtin, Beisen, |u| site(u, "zhiye.com")),
        source!("moka", Builtin, Moka, |u| site(u, "mokahr.com")),
        source!("hiring-radar", Reserved, None, |_| false),
        source!("job-hunter", Reserved, None, |_| false),
        source!("career-agent", Reserved, None, |_| false),
        source!("structured", Builtin, Structured, |_| true),
    ]
});

pub(super) fn resolve(url: &Url) -> Res<&'static Extension> {
    // Platforms without a compiled manifest are also manual-only. Never
    // delegate them to a generic scraper, even on subdomains or deep links.
    if [
        "bosszhipin.com",
        "zhaopin.cn",
        "51job.com",
        "51job.com.cn",
        "51job.cn",
        "liepin.com",
        "liepin.cn",
        "lagou.com",
        "lagou.cn",
        "nowcoder.com",
        "nowcoder.net",
        "shixiseng.com",
        "shixiseng.cn",
    ]
    .iter()
    .any(|domain| site(url, domain))
    {
        return Err("该招聘平台仅支持人工核查，未执行采集".into());
    }
    let ext = SOURCES
        .iter()
        .find(|x| (x.matches)(url))
        .ok_or("没有适用的采集扩展")?;
    // Reserve the domain before validating its entry path. An extra query,
    // non-portal path or trailing DNS dot must never select Structured.
    let supported = match ext.driver {
        Driver::Tencent => matches!(
            url.as_str(),
            "https://join.qq.com/" | "https://careers.tencent.com/"
        ),
        Driver::Feishu => feishu::supports(url.as_str()),
        Driver::Beisen => beisen::supports(url.as_str()),
        Driver::Moka => moka::supports(url),
        Driver::Structured => structured::link_to(url, url.as_str()).is_ok(),
        _ => true,
    };
    if !supported {
        return Err("请使用该采集扩展支持的公开招聘入口".into());
    }
    Ok(ext)
}

pub(crate) struct Inventory;

pub(crate) fn inventory() -> Inventory {
    Inventory
}

impl Inventory {
    // Only the host's compiled route can grant listing coverage. The worker
    // must confirm that route's exact protocol, never upgrade or downgrade it.
    pub(crate) fn validate_coverage(&self, url: &str, out: &Output) -> Res<bool> {
        let base = crate::feeds::check_web_link(url)?;
        let ext = resolve(&base)?;
        ext.permit()?;
        let listing = match ext.driver {
            Driver::Tencent | Driver::Feishu | Driver::Beisen => true,
            Driver::Structured | Driver::Moka => false,
            Driver::None => return Err("该扩展未提供自动采集".into()),
        };
        if out.authoritative != listing
            || (listing && (!out.next.is_empty() || !out.discovered.is_empty()))
            || (!listing && (out.page.offset != 0 || out.page.total != out.page.jobs.len() as u64))
        {
            return Err("采集回执的覆盖范围与入口驱动不符，未更新岗位或下架状态".into());
        }
        if !listing {
            ext.permit_request(&base, &out.next)?;
            if out.discovered.len() > 10
                || out
                    .discovered
                    .iter()
                    .any(|(_, href)| structured::link_to(&base, href).is_err())
            {
                return Err("候选入口数量或地址异常，未采用本页".into());
            }
        }
        Ok(listing)
    }

    pub(crate) fn route(&self, url: &str) -> Res<&'static str> {
        let ext = resolve(&crate::feeds::check_web_link(url)?)?;
        ext.permit()?;
        Ok(ext.id)
    }

    pub(crate) fn builtin(&self, id: &str) -> Res<()> {
        SOURCES
            .iter()
            .find(|ext| ext.id == id)
            .ok_or("未登记的采集扩展")?
            .permit()?;
        Ok(())
    }

    pub(crate) fn entries(&self) -> Vec<Value> {
        SOURCES
            .iter()
            .map(|ext| match &ext.metadata {
                Ok(meta) => json!(meta),
                Err(message) => json!({
                    "id":ext.id, "name":ext.id, "mode":"disabled", "summary":message
                }),
            })
            .collect()
    }
}

impl Extension {
    pub(super) fn permit_request(&self, base: &Url, next: &str) -> Res<&Manifest> {
        let meta = self.permit()?;
        if !next.is_empty() {
            let link = super::same_site(base, next)?;
            structured::link_to(base, next)?;
            match self.driver {
                Driver::Structured => (),
                Driver::Moka if link.path() == base.path() && moka::supports(&link) => (),
                _ => return Err("该入口不支持此续页地址，请核对招聘栏目".into()),
            }
        }
        Ok(meta)
    }

    pub(super) fn permit(&self) -> Res<&Manifest> {
        let meta = self.metadata.as_ref().map_err(Clone::clone)?;
        if meta.mode != Mode::Builtin || matches!(self.driver, Driver::None) {
            return Err("该平台需人工核查，未执行采集".into());
        }
        Ok(meta)
    }

    pub(super) async fn collect(&self, client: &mut Requester<'_>, req: &Request) -> Res<Output> {
        self.permit()?;
        let (url, page, name) = (req.url.as_str(), req.page, req.name.as_str());
        let page = match self.driver {
            Driver::Tencent => tencent::fetch(client, url, page).await?,
            Driver::Feishu => feishu::fetch(client, url, page, name).await?,
            Driver::Beisen => beisen::fetch(client, url, page, name).await?,
            Driver::Structured | Driver::Moka => {
                let link = if req.next.is_empty() {
                    url
                } else {
                    req.next.as_str()
                };
                let text = client.get_text(link).await?;
                return if matches!(self.driver, Driver::Moka) {
                    moka::parse(link, name, &text)
                } else {
                    structured::parse(link, name, &text)
                };
            }
            Driver::None => return Err("该扩展未提供自动采集".into()),
        };
        Ok(Output {
            page,
            authoritative: true,
            next: String::new(),
            discovered: vec![],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::public_search::{adapter, automatic};
    #[test]
    fn manual_platforms_cannot_fall_back_to_any_collector() {
        for domain in [
            "zhipin.com",
            "zhaopin.com",
            "51job.com",
            "51job.com.cn",
            "liepin.com",
            "lagou.com",
            "nowcoder.com",
            "shixiseng.com",
        ] {
            for url in [
                format!("https://{domain}/"),
                format!("https://jobs.{domain}./jobs/123"),
            ] {
                assert!(!automatic(&url), "{url}");
                assert!(inventory().route(&url).is_err());
                assert_eq!(adapter(&url), "人工核查");
            }
            assert!(automatic(&format!("https://{domain}.example.org/jobs")));
        }
        assert_eq!(
            inventory()
                .route("https://fixture.jobs.feishu.cn/campus/")
                .unwrap(),
            "jobdesk.source.feishu"
        );
        assert_eq!(
            inventory().route("https://fixture.zhiye.com/").unwrap(),
            "jobdesk.source.beisen"
        );
        assert_eq!(
            inventory().route("https://join.qq.com/").unwrap(),
            "jobdesk.source.tencent-campus"
        );
        assert_eq!(
            inventory().route("https://careers.tencent.com/").unwrap(),
            "jobdesk.source.tencent-social"
        );
    }
}
