//! One JSON request and one reply per process. Each invocation owns one page.
use crate::domain::Res;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub(crate) const FLAG: &str = "--search-page-v1";
pub(crate) const VERSION: u8 = 1;
pub(crate) const REQUEST_LIMIT: u64 = 20_000;
pub(crate) const REPLY_LIMIT: u64 = 8 * 1024 * 1024;

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub(crate) struct Request {
    pub v: u8,
    pub name: String,
    pub url: String,
    pub page: u32,
    pub next: String,
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub(crate) struct Page {
    pub jobs: Vec<Value>,
    pub total: u64,
    pub offset: u64,
    pub scope: String,
    pub missing: usize,
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub(crate) struct Output {
    pub page: Page,
    pub authoritative: bool,
    pub next: String,
    pub discovered: Vec<(String, String)>,
}

#[derive(Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Reply {
    Data { v: u8, data: Output },
    Error { v: u8, error: String },
}

pub(crate) fn encode(result: Res<Output>) -> Res<Vec<u8>> {
    let reply = match result {
        Ok(data) => Reply::Data { v: VERSION, data },
        Err(error) => Reply::Error {
            v: VERSION,
            error: error.chars().take(180).collect(),
        },
    };
    serde_json::to_vec(&reply).map_err(|_| "采集回执无法序列化".into())
}

pub(crate) fn decode(buf: &[u8]) -> Res<Output> {
    match serde_json::from_slice::<Reply>(buf).map_err(|_| "采集器回执格式无效")? {
        Reply::Data { v: VERSION, data } => Ok(data),
        Reply::Error { v: VERSION, error } => Err(error.chars().take(180).collect()),
        _ => Err("采集协议版本不匹配".into()),
    }
}
