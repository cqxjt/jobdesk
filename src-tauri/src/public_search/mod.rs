//! Source adapter host. This entry point needs no application, database, provider or user state.
use crate::{
    contracts::source_v1::{self, Output, Page, Request},
    core::extension_host,
    domain::Res,
    feeds,
    task::Signal,
};
use serde_json::Value;
use std::{
    io::{Read, Write},
    sync::atomic::AtomicBool,
    time::Duration,
};
use url::Url;
mod beisen;
mod feishu;
mod moka;
mod registry;
mod structured;
mod tencent;

pub const WORKER_FLAG: &str = source_v1::FLAG;
pub(crate) use registry::inventory;

fn enabled(url: &str) -> Res<&'static crate::core::extensions::Manifest> {
    registry::resolve(&feeds::check_web_link(url)?)?.permit()
}

pub(crate) fn adapter(url: &str) -> &'static str {
    enabled(url).map(|m| m.name.as_str()).unwrap_or("人工核查")
}

pub(crate) fn automatic(url: &str) -> bool {
    enabled(url).is_ok()
}

pub(crate) fn read_page(req: &Request, stop: &AtomicBool) -> Res<Output> {
    let base = feeds::check_web_link(&req.url)?;
    let manifest = registry::resolve(&base)?.permit_request(&base, &req.next)?;
    extension_host::read_page(manifest, req, stop)
}

fn same_site(base: &Url, link: &str) -> Res<Url> {
    let url = feeds::check_web_link(link)?;
    if base.origin() != url.origin() {
        return Err("不跟随跨域页面，请单独核对入口".into());
    }
    Ok(url)
}
struct Requester<'a> {
    client: reqwest::Client,
    base: Url,
    signal: &'a Signal,
    sent: bool,
}
impl Requester<'_> {
    async fn send(&mut self, url: &str, referer: &str, body: Option<Value>) -> Res<String> {
        let u = same_site(&self.base, url)?;
        let mut req = if let Some(body) = body {
            let mut r = self.client.post(u.clone()).json(&body);
            if u.domain().is_some_and(|h| h.ends_with(".jobs.feishu.cn"))
                && u.path() == "/api/v1/search/job/posts"
            {
                let site = same_site(&self.base, referer)?;
                r = r
                    .header("website-path", site.path().trim_matches('/'))
                    .header("Portal-Channel", "office")
                    .header("Portal-Platform", "pc")
                    .header("Origin", u.origin().ascii_serialization());
            }
            r
        } else {
            self.client.get(u)
        };
        if !referer.is_empty() {
            req = req.header("Referer", same_site(&self.base, referer)?.as_str());
        }
        if self.sent {
            tokio::time::sleep(Duration::from_millis(580)).await;
        }
        self.sent = true;
        self.signal.step("正在核验公开招聘页")?;
        let r = req
            .header(
                "User-Agent",
                concat!(
                    "Jobdesk/",
                    env!("CARGO_PKG_VERSION"),
                    " (personal public job reader)"
                ),
            )
            .header("Accept", "application/json,text/html")
            .send()
            .await
            .map_err(|e| {
                if e.is_timeout() {
                    "官网连接超时"
                } else {
                    "无法连接公开招聘页，请核对网络与网址"
                }
            })?;
        if r.status().is_redirection() {
            return Err("入口发生跳转，请核对实际公开地址".into());
        }
        feeds::response(r, 5 * 1024 * 1024).await
    }
    async fn get_text(&mut self, url: &str) -> Res<String> {
        self.send(url, "", None).await
    }
    async fn get_json(&mut self, url: &str, referer: &str) -> Res<Value> {
        Self::parse(self.send(url, referer, None).await?)
    }
    async fn post_json(&mut self, url: &str, referer: &str, body: Value) -> Res<Value> {
        Self::parse(self.send(url, referer, Some(body)).await?)
    }
    fn parse(raw: String) -> Res<Value> {
        serde_json::from_str(&raw)
            .map_err(|_| "官网未返回公开职位数据，请检查登录限制或页面变化".into())
    }
}
fn fetch(req: Request) -> Res<Output> {
    if req.v != source_v1::VERSION
        || req.page == 0
        || req.name.trim().is_empty()
        || req.name.chars().count() > 96
    {
        return Err("公开采集请求字段不正确".into());
    }
    let base = feeds::check_web_link(&req.url)?;
    let extension = registry::resolve(&base)?;
    // Resolve and check again inside the worker, before DNS or network access.
    extension.permit_request(&base, &req.next)?;
    let signal = Signal::new("search");
    signal.network(async {
        let mut client = Requester {
            client: feeds::public_client(&base, 14).await?,
            base,
            signal: &signal,
            sent: false,
        };
        extension.collect(&mut client, &req).await
    })
}

/// Local daily search. Accept only public occupation terms. Never transmit the workspace profile.
pub fn focus(url: &str, name: &str, term: &str) -> Res<Value> {
    if !matches!(
        term,
        "" | "产品"
            | "运营"
            | "产品运营"
            | "用户运营"
            | "内容运营"
            | "电商"
            | "互联网"
            | "用户增长"
            | "产品经理"
            | "平台运营"
            | "AI产品"
            | "项目管理"
            | "销售"
            | "海外"
            | "商务"
            | "管培"
            | "交付"
            | "AI"
            | "客户成功"
            | "市场"
            | "技术支持"
            | "渠道"
            | "用户"
    ) {
        return Err("关键词未加入公开岗位词表".into());
    }
    let base = feeds::check_web_link(url)?;
    registry::resolve(&base)?.permit_request(&base, "")?;
    let board = beisen::supports(url);
    if !board && !matches!(url, "https://join.qq.com/" | "https://careers.tencent.com/") {
        return Err("不支持的定向搜索入口".into());
    }
    let signal = Signal::new("search");
    signal.network(async {
        let mut client = Requester {
            client: feeds::public_client(&base, 14).await?,
            base,
            signal: &signal,
            sent: false,
        };
        let page = if board {
            beisen::by_keyword(&mut client, url, 1, name, term).await?
        } else {
            tencent::by_keyword(&mut client, url, 1, term).await?
        };
        Ok(serde_json::json!({"v":1,"data":{"page":page,"authoritative":false}}))
    })
}

pub fn stdio() {
    let answer = (|| -> Res<Output> {
        let mut bytes = Vec::new();
        std::io::stdin()
            .lock()
            .take(source_v1::REQUEST_LIMIT + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| "无法读取采集请求")?;
        if bytes.len() as u64 > source_v1::REQUEST_LIMIT {
            return Err("采集请求过大".into());
        }
        let req = serde_json::from_slice(&bytes).map_err(|_| "无效的采集请求")?;
        fetch(req)
    })();
    if let Ok(mut reply) = source_v1::encode(answer) {
        reply.push(b'\n');
        let _ = std::io::stdout().lock().write_all(&reply);
    }
}
