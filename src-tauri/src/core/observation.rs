//! Offline preview only. This broker has no browser, navigation, storage,
//! model or delivery capability. It never treats a partial page as a listing.
use crate::{
    contracts::browser_v1,
    domain::{uid, Res},
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    io::{Read, Write},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

const LIMIT: usize = 4 * 1024 * 1024;
const TTL: Duration = Duration::from_secs(120);
const INVALID: &str = "只读回执无效或超出授权范围";
const STALE: &str = "授权已失效，请重新选择平台与查询范围";

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Scope {
    extension_id: String,
    query: String,
    city: String,
    page: u32,
    limit: u8,
    // Absent only for the legacy offline preview protocol.
    url: Option<String>,
}

#[derive(Default)]
pub(crate) struct Session {
    request: Option<Ticket>,
    revoked: Arc<AtomicBool>,
}
impl Drop for Session {
    fn drop(&mut self) {
        self.revoked.store(true, Ordering::Release);
    }
}
pub(crate) struct Ticket {
    request: Value,
    at: Instant,
    revoked: Arc<AtomicBool>,
}

impl Session {
    pub(crate) fn begin(&mut self, input: &Value) -> Res<Value> {
        if input["consent"] != true {
            return Err("请先确认本次只读预览范围".into());
        }
        let scope: Scope = serde_json::from_value(input["scope"].clone()).map_err(|_| INVALID)?;
        let mut request = json!({"v":1,"requestId":uid(),"op":"jobs.search.visible","extensionId":scope.extension_id,
            "query":scope.query,"city":scope.city,"page":scope.page,"limit":scope.limit});
        let mut stopped = json!({"v":1,"requestId":request["requestId"],"extensionId":scope.extension_id,
            "page":scope.page,"op":"jobs.stopped","reason":"user-stop"});
        if let Some(url) = scope.url {
            request["v"] = json!(2);
            request["url"] = json!(url);
            request["expiresAt"] =
                json!(chrono::Utc::now().timestamp_millis() + TTL.as_millis() as i64);
            stopped["v"] = json!(2);
            stopped["url"] = request["url"].clone();
        } else if input["scope"].get("url").is_some() {
            return Err(INVALID.into());
        }
        // Exercise the same strict scope validation as an actual reply.
        browser_v1::validate(&request, &stopped)?;
        *self = Self::default();
        self.request = Some(Ticket {
            request: request.clone(),
            at: Instant::now(),
            revoked: self.revoked.clone(),
        });
        Ok(request)
    }
    pub(crate) fn consume(&mut self) -> Res<Ticket> {
        self.request.take().ok_or_else(|| STALE.into())
    }
}
impl Ticket {
    pub(crate) fn check(&self) -> Res<()> {
        if self.revoked.load(Ordering::Acquire) || self.at.elapsed() > TTL {
            return Err(STALE.into());
        }
        Ok(())
    }
    pub(crate) fn preview(&self, reply: &Value) -> Res<Value> {
        self.check()?;
        let frame = serde_json::to_vec(&(&self.request, reply)).map_err(|_| INVALID)?;
        if frame.len() > LIMIT {
            return Err(INVALID.into());
        }
        #[cfg(test)]
        let checked = inspect(&frame)?;
        #[cfg(not(test))]
        let checked: Value = super::process::Worker::Browser.run(
            || self.check(),
            |mut input, output| {
                input.write_all(&frame).map_err(|_| INVALID)?;
                drop(input);
                serde_json::from_slice(&read_frame(output)?).map_err(|_| INVALID.to_string())
            },
        )?;
        self.check()?;
        if checked != *reply {
            return Err(INVALID.into());
        }
        let mut result = json!({"preview":checked,"imported":0,"authoritative":false});
        if self.request["v"] == 2 {
            result["url"] = self.request["url"].clone();
            result["name"] = json!(browser_v1::page_scope(&self.request)?.1);
        }
        Ok(result)
    }
}
fn inspect(bytes: &[u8]) -> Res<Value> {
    let (request, reply): (Value, Value) = serde_json::from_slice(bytes).map_err(|_| INVALID)?;
    browser_v1::validate(&request, &reply)
}
fn read_frame(reader: impl Read) -> Res<Vec<u8>> {
    let mut bytes = Vec::new();
    reader
        .take(LIMIT as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| INVALID)?;
    if bytes.len() > LIMIT {
        return Err(INVALID.into());
    }
    Ok(bytes)
}
pub(crate) fn stdio() -> Res<()> {
    let bytes = read_frame(std::io::stdin().lock())?;
    let reply = inspect(&bytes)?;
    let mut out = std::io::stdout().lock();
    serde_json::to_writer(&mut out, &reply).map_err(|_| INVALID)?;
    out.flush().map_err(|_| INVALID.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn request() -> Value {
        json!({"consent":true,"scope":{"extensionId":"jobdesk.source.boss",
          "query":"产品运营","city":"重庆","page":1,"limit":6}})
    }
    #[test]
    fn scoped_preview_returns_only_host_derived_identity_and_exact_rows() {
        let mut session = Session::default();
        let mut input = request();
        input["scope"]["url"] =
            json!("https://www.zhipin.com/web/geek/job?query=%E4%BA%A7%E5%93%81&page=1");
        input["scope"]["limit"] = json!(100);
        let issued = session.begin(&input).unwrap();
        assert_eq!(issued["v"], 2);
        assert!(issued["expiresAt"].as_i64().unwrap() > chrono::Utc::now().timestamp_millis());
        let row = json!({"company":"样例公司","title":"客户服务","jd":"客户服务与培训",
            "city":"重庆","source":"https://www.zhipin.com/job_detail/1.html"});
        let reply = json!({"v":2,"op":"jobs.observed","requestId":issued["requestId"],
            "extensionId":issued["extensionId"],"page":1,"url":issued["url"],
            "authoritative":false,"items":[row],"more":false});
        let preview = session.consume().unwrap().preview(&reply).unwrap();
        assert_eq!(preview["preview"], reply);
        assert_eq!(preview["name"], "BOSS 直聘");
        assert_eq!(preview["url"], issued["url"]);
        assert_eq!(preview["imported"], 0);
        assert_eq!(preview["authoritative"], false);
        assert!(session.consume().is_err());
        session.begin(&input).unwrap();
        assert!(session.consume().unwrap().preview(&reply).is_err());
        assert!(session.consume().is_err());
        input["scope"]["limit"] = json!(101);
        assert!(session.begin(&input).is_err());
        input["scope"]["limit"] = json!(1);
        input["scope"]["url"] = Value::Null;
        assert!(session.begin(&input).is_err());
    }
    #[test]
    fn scope_is_single_use_expires_and_cannot_survive_lock() {
        let mut session = Session::default();
        let mut no = request();
        no["consent"] = json!(false);
        assert!(session.begin(&no).is_err());
        let got = session.begin(&request()).unwrap();
        let stop = json!({"v":1,"op":"jobs.stopped","requestId":got["requestId"],"page":1,
            "extensionId":got["extensionId"],"reason":"login-required"});
        let ticket = session.consume().unwrap();
        let offline = ticket.preview(&stop).unwrap();
        assert_eq!(offline["imported"], 0);
        assert!(offline.get("url").is_none());
        assert!(session.consume().is_err());
        session.begin(&request()).unwrap();
        assert!(ticket.check().is_err());
        let mut expired = session.consume().unwrap();
        expired.at -= Duration::from_secs(125);
        assert!(expired.check().is_err());
        session.begin(&request()).unwrap();
        let last = session.consume().unwrap();
        drop(session);
        assert!(last.check().is_err());
    }
}
