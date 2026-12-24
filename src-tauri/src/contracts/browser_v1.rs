//! v1 is the original offline preview. v2 also binds a public page URL and
//! expires in the extension. The broker independently enforces a single use.

use crate::{domain::Res, feeds};
use regex::Regex;
use serde_json::Value;
use std::sync::LazyLock;

const FORMAT: &str = "浏览器只读消息字段或版本无效";
const LINK: &str = "岗位链接须为对应平台的公开 HTTPS 地址，不得携带凭据或私有参数";

// All fields in each envelope are required, including city and more.
fn envelope(message: &Value, version: u64, fields: &[&str]) -> Res<()> {
    const COMMON: &[&str] = &["v", "op", "requestId", "extensionId", "page"];
    let obj = message.as_object().ok_or(FORMAT)?;
    if obj.len() != COMMON.len() + fields.len() + (version == 2) as usize
        || !COMMON.iter().chain(fields).all(|k| obj.contains_key(*k))
        || message["v"].as_u64() != Some(version)
        || (version == 2 && !message["url"].is_string())
        || !matches!(message["page"].as_u64(), Some(1..=1000))
    {
        return Err(FORMAT.into());
    }
    Ok(())
}

fn text(value: &Value, min: usize, max: usize) -> Res<&str> {
    // Also reject recognizable credentials or serialized action fields embedded
    // in a text slot. Ordinary job prose is never interpreted as instructions.
    static PRIVATE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r#"(?ix)
        \bbearer\s+\S+ | \beyJ[\w-]+\.[\w-]+\.[\w-]+
        | (?:\b(?:set-cookie|cookie|authorization|password|passwd|(?:client[_-]?)?secret|api[_-]?key|
          (?:access|refresh|id)?[_-]?token|session(?:[_-]?id)?|securityid|account|
          resume(?:[_-]?id)?|apply|submit|send|action|op)\b|账号|密码|简历内容|投递指令)
          ["']?\s*[:=：]"#,
        )
        .unwrap()
    });
    let s = value.as_str().ok_or(FORMAT)?;
    if s.len() > max * 4
        || s.chars().count() > max
        || s.trim().chars().take(min).count() < min
        || s.chars()
            .any(|c| c.is_control() && !matches!(c, '\r' | '\n' | '\t'))
        || PRIVATE.is_match(s)
    {
        return Err("只读消息含有无效文本或非公开字段".into());
    }
    Ok(s)
}

fn public_id(id: &str) -> bool {
    (1..=96).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

// The generic reader cannot impersonate a declared platform or return
// another tenant's links. Its job links use the exact authorized hostname.
const PLATFORMS: &[(&str, &str, &str)] = &[
    ("jobdesk.source.boss", "zhipin.com", "BOSS 直聘"),
    ("jobdesk.source.zhaopin", "zhaopin.com", "智联招聘"),
    ("jobdesk.source.51job", "51job.com", "前程无忧"),
    ("jobdesk.source.liepin", "liepin.com", "猎聘"),
    ("jobdesk.source.lagou", "lagou.com", "拉勾"),
    ("jobdesk.source.nowcoder", "nowcoder.com", "牛客"),
    ("jobdesk.source.shixiseng", "shixiseng.com", "实习僧"),
];

fn belongs(host: &str, root: &str) -> bool {
    host == root || host.strip_suffix(root).is_some_and(|s| s.ends_with('.'))
}

pub(crate) fn page_scope(request: &Value) -> Res<(String, String)> {
    let raw = text(&request["url"], 1, 2500)?;
    let url = feeds::check_web_link(raw).map_err(|_| LINK)?;
    let host = url.domain().ok_or(LINK)?;
    let platform = PLATFORMS
        .iter()
        .copied()
        .find(|(_, domain, _)| belongs(host, domain));
    let (id, root, name) = match platform {
        Some(info) => info,
        None => ("jobdesk.source.enterprise", host, host),
    };
    if request["extensionId"].as_str() != Some(id) || name.chars().count() > 96 {
        return Err("授权网址与浏览器来源不符".into());
    }
    source(raw, root, true, true)?;
    Ok((root.to_owned(), name.to_owned()))
}

fn source(raw: &str, root: &str, page: bool, scoped: bool) -> Res<()> {
    // check_web_link only parses locally. Compare the raw authority too: URL
    // normalization can silently discard empty userinfo or repair slashes.
    let url = feeds::check_web_link(raw).map_err(|_| LINK)?;
    let host = url.domain().ok_or(LINK)?;
    let rest = raw.strip_prefix("https://").ok_or(LINK)?;
    let authority = rest.split(['/', '?', '#']).next().ok_or(LINK)?;
    if !authority
        .strip_suffix(":443")
        .unwrap_or(authority)
        .eq_ignore_ascii_case(host)
        || !belongs(host, root)
        || (host != root && !PLATFORMS.iter().any(|(_, domain, _)| *domain == root))
        || host.split('.').any(|label| {
            label.is_empty()
                || label.len() > 63
                || label.starts_with('-')
                || label.ends_with('-')
                || !label
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'-')
        })
        || url.fragment().is_some()
        || raw.chars().any(char::is_whitespace)
    {
        return Err(LINK.into());
    }

    // Accept canonical public paths and only explicit job identifiers in the
    // query. Never strip unknown fields and then return the original unsafe URL.
    let path = rest[authority.len()..].split('?').next().ok_or(LINK)?;
    if !path
        .chars()
        .all(|c| c.is_alphanumeric() || "/-_.~".contains(c))
        || path.split('/').any(|p| matches!(p, "." | ".."))
        || path.split(['/', '.', '-', '_']).any(|p| {
            matches!(
                p.to_ascii_lowercase().as_str(),
                "token"
                    | "accesstoken"
                    | "refreshtoken"
                    | "idtoken"
                    | "session"
                    | "sessionid"
                    | "jsessionid"
                    | "securityid"
                    | "secret"
                    | "password"
                    | "auth"
                    | "authorization"
                    | "cookie"
                    | "login"
                    | "resume"
                    | "apply"
                    | "chat"
                    | "captcha"
                    | "verify"
                    | "passport"
                    | "signin"
                    | "account"
                    | "message"
                    | "submit"
            )
        })
        || url
            .query_pairs()
            .any(|(key, value)| match key.to_ascii_lowercase().as_str() {
                "id" | "jobid" | "job_id" | "jobnumber" | "jobno" | "positionid"
                | "position_id" => !public_id(&value),
                "postid" | "jobadid" | "positioncode" | "recruitid" | "jobcode" if scoped => {
                    !public_id(&value)
                }
                "query" | "keyword" | "keywords" | "kw" | "k" | "city" | "cityid" | "citycode"
                | "workcity" | "page" | "p" | "pageno" | "pagenum" | "pagesize"
                    if page =>
                {
                    value.chars().count() > 120
                        || !value
                            .chars()
                            .all(|c| c.is_alphanumeric() || " +#._-,".contains(c))
                }
                _ => true,
            })
    {
        return Err(LINK.into());
    }
    Ok(())
}

fn job(item: &Value, root: &str, scoped: bool) -> Res<()> {
    let fields = item.as_object().ok_or(FORMAT)?;
    if !["company", "title", "source", "jd"]
        .iter()
        .all(|k| fields.contains_key(*k))
    {
        return Err("岗位观察缺少必填字段".into());
    }
    for (key, value) in fields {
        let (min, max) = match key.as_str() {
            "company" => (1, 120),
            "title" => (1, 160),
            "source" => (1, 2500),
            "jd" => (4, 18000),
            "city" | "pay" | "batch" | "source_date" => (0, 350),
            "notes" => (0, 4000),
            "deadline" => (0, 19),
            "external_id" => (1, 96),
            _ => return Err("岗位观察包含未声明字段".into()),
        };
        let s = text(value, min, max)?;
        match key.as_str() {
            "source" => source(s, root, false, scoped)?,
            "external_id" if !public_id(s) => return Err("平台职位编号无效".into()),
            "deadline" if !s.is_empty() => {
                const FMT: &str = "%Y-%m-%d %H:%M:%S";
                let date =
                    chrono::NaiveDateTime::parse_from_str(s, FMT).map_err(|_| "截止日期无效")?;
                if date.format(FMT).to_string() != s {
                    return Err("截止日期格式无效".into());
                }
            }
            _ => {}
        }
    }
    Ok(())
}

pub(crate) fn validate(request: &Value, reply: &Value) -> Res<Value> {
    let version = request["v"].as_u64().ok_or(FORMAT)?;
    let (root, cap) = match version {
        1 => {
            envelope(request, version, &["query", "city", "limit"])?;
            match request["extensionId"].as_str() {
                Some("jobdesk.source.boss") => ("zhipin.com".to_owned(), 50),
                Some("jobdesk.source.zhaopin") => ("zhaopin.com".to_owned(), 50),
                _ => return Err("未声明的浏览器观察来源".into()),
            }
        }
        2 => {
            envelope(request, version, &["query", "city", "limit", "expiresAt"])?;
            if request["expiresAt"]
                .as_i64()
                .is_none_or(|t| t <= chrono::Utc::now().timestamp_millis())
                || request["url"] != reply["url"]
            {
                return Err("浏览器授权已过期或页面不匹配".into());
            }
            (page_scope(request)?.0, 100)
        }
        _ => return Err(FORMAT.into()),
    };
    let id = text(&request["requestId"], 1, 128)?;
    let limit = request["limit"].as_u64().ok_or(FORMAT)?;
    if request["op"] != "jobs.search.visible"
        || id.chars().any(char::is_whitespace)
        || !(1..=cap).contains(&limit)
    {
        return Err(FORMAT.into());
    }
    text(&request["query"], 1, 120)?;
    text(&request["city"], 0, 60)?;

    if reply["requestId"].as_str() != Some(id)
        || reply["extensionId"] != request["extensionId"]
        || reply["page"].as_u64() != request["page"].as_u64()
    {
        return Err("回执与只读请求的编号、平台或页码不符".into());
    }
    match reply["op"].as_str() {
        Some("jobs.observed") => {
            envelope(reply, version, &["authoritative", "items", "more"])?;
            let items = reply["items"].as_array().ok_or(FORMAT)?;
            if reply["authoritative"].as_bool() != Some(false)
                || !reply["more"].is_boolean()
                || items.len() > limit as usize
            {
                return Err("浏览器仅允许返回本次请求范围内的局部观察".into());
            }
            for item in items {
                job(item, &root, version == 2)?;
            }
        }
        Some("jobs.stopped") => {
            envelope(reply, version, &["reason"])?;
            if !matches!(
                reply["reason"].as_str(),
                Some(
                    "user-stop"
                        | "login-required"
                        | "verification-required"
                        | "blocked"
                        | "layout-changed"
                        | "timeout"
                        | "unsupported"
                )
            ) {
                return Err("浏览器停止原因无效".into());
            }
        }
        _ => return Err("只接受局部岗位观察或停止回执".into()),
    }
    Ok(reply.clone())
}

#[cfg(test)]
mod tests {
    use super::validate;
    use serde_json::{json, Value};

    fn pair() -> (Value, Value) {
        let request = json!({
            "v":1, "op":"jobs.search.visible", "requestId":"sample-1",
            "extensionId":"jobdesk.source.boss", "page":1, "query":"产品运营", "city":"", "limit":1
        });
        let reply = json!({
            "v":1, "op":"jobs.observed", "requestId":"sample-1",
            "extensionId":"jobdesk.source.boss", "page":1, "authoritative":false, "more":true,
            "items":[{
                "company":"合成企业", "title":"产品运营", "jd":"负责产品运营。\n详情待核。",
                "source":"https://www.zhipin.com/job_detail/example.html", "external_id":"EX_1-x",
                "deadline":"2028-02-29 10:30:00", "pay":"", "city":"示例市", "batch":"春招",
                "notes":"  原文保留  ", "source_date":"今天"
            }]
        });
        (request, reply)
    }

    #[test]
    fn scoped_v2_enforces_page_origin_version_and_expiry() {
        let (mut req, mut reply) = pair();
        req["v"] = json!(2);
        req["expiresAt"] = json!(chrono::Utc::now().timestamp_millis() + 120000);
        reply["v"] = json!(2);
        for &(platform, domain, _) in super::PLATFORMS {
            req["extensionId"] = json!(platform);
            req["url"] = json!(format!("https://www.{domain}/jobs?page=1"));
            reply["extensionId"] = req["extensionId"].clone();
            reply["url"] = req["url"].clone();
            reply["items"][0]["source"] = json!(format!("https://jobs.{domain}/job/12"));
            assert!(validate(&req, &reply).is_ok(), "{domain}");
            reply["items"][0]["source"] = json!("https://other.example.org/job/12");
            assert!(validate(&req, &reply).is_err());
        }
        req["extensionId"] = json!("jobdesk.source.enterprise");
        reply["extensionId"] = req["extensionId"].clone();
        assert!(validate(&req, &reply).is_err());
        req["url"] = json!("https://jobs.example.org/list");
        reply["url"] = req["url"].clone();
        reply["items"][0]["source"] = json!("https://jobs.example.org/job?positionId=42");
        assert!(validate(&req, &reply).is_ok());
        for link in [
            "https://other.jobs.example.org/job/12",
            "https://jobs.example.org/job?securityId=secret",
            "https://jobs.example.org/apply/12",
            "https://jobs.example.org/job?query=other",
        ] {
            let mut changed = reply.clone();
            changed["items"][0]["source"] = json!(link);
            assert!(validate(&req, &changed).is_err(), "{link}");
        }
        for (key, value) in [
            ("url", json!("https://jobs.example.org/list?page=2")),
            ("v", json!(1)),
            ("authoritative", json!(true)),
            ("name", json!("伪造来源")),
        ] {
            let mut changed = reply.clone();
            changed[key] = value;
            assert!(validate(&req, &changed).is_err(), "{key}");
        }
        req["expiresAt"] = json!(1);
        assert!(validate(&req, &reply).is_err());
    }

    #[test]
    fn partial_replies_preserve_fields_and_honor_the_requested_limit() {
        let (mut request, mut reply) = pair();
        assert_eq!(validate(&request, &reply).unwrap(), reply);
        request["extensionId"] = json!("jobdesk.source.zhaopin");
        reply["extensionId"] = request["extensionId"].clone();
        assert!(validate(&request, &reply).is_err());
        reply["items"][0]["source"] = json!("https://jobs.zhaopin.com/job?id=EX_1");
        assert_eq!(validate(&request, &reply).unwrap(), reply);
        request["requestId"] = json!("r".repeat(128));
        reply["requestId"] = request["requestId"].clone();
        request["page"] = json!(1000);
        reply["page"] = json!(1000);
        request["query"] = json!("测".repeat(120));
        request["city"] = json!("城".repeat(60));
        let item = reply["items"][0].clone();
        reply["items"] = json!(vec![item.clone(); 50]);
        assert!(validate(&request, &reply).is_err());
        request["limit"] = json!(50);
        assert_eq!(validate(&request, &reply).unwrap(), reply);
        reply["items"].as_array_mut().unwrap().push(item);
        assert!(validate(&request, &reply).is_err());
        reply["items"] = json!([]);
        reply["more"] = json!(false);
        assert_eq!(validate(&request, &reply).unwrap(), reply);
    }

    #[test]
    fn required_fields_cannot_be_replaced_by_unknown_keys() {
        let (request, mut reply) = pair();
        reply["items"] = json!([{
            "company":"示例企业", "title":"运营", "jd":"负责平台运营",
            "source":"https://zhipin.com/job_detail/example.html"
        }]);
        assert_eq!(validate(&request, &reply).unwrap(), reply);
        for key in request.as_object().unwrap().keys() {
            let mut bad = request.clone();
            let value = bad.as_object_mut().unwrap().remove(key).unwrap();
            bad["other"] = value;
            assert!(validate(&bad, &reply).is_err(), "{key}");
        }
        for key in reply.as_object().unwrap().keys() {
            let mut bad = reply.clone();
            let value = bad.as_object_mut().unwrap().remove(key).unwrap();
            bad["other"] = value;
            assert!(validate(&request, &bad).is_err(), "{key}");
        }
        for key in ["company", "title", "jd", "source"] {
            let mut bad = reply.clone();
            bad["items"][0].as_object_mut().unwrap().remove(key);
            assert!(validate(&request, &bad).is_err(), "{key}");
        }
    }

    #[test]
    fn stopped_is_a_distinct_closed_reply_bound_to_the_request() {
        let (request, _) = pair();
        let mut reply = json!({
            "v":1, "requestId":"sample-1", "extensionId":"jobdesk.source.boss",
            "page":1, "op":"jobs.stopped", "reason":"unknown"
        });
        assert!(validate(&request, &reply).is_err());
        for reason in [
            "user-stop",
            "login-required",
            "verification-required",
            "blocked",
            "layout-changed",
            "timeout",
            "unsupported",
        ] {
            reply["reason"] = json!(reason);
            assert_eq!(validate(&request, &reply).unwrap(), reply);
        }
        reply["requestId"] = json!("other");
        assert!(validate(&request, &reply).is_err());
        reply["requestId"] = request["requestId"].clone();
        reply["items"] = json!([]);
        assert!(validate(&request, &reply).is_err());
    }

    #[test]
    fn rejects_invalid_bounds_types_identity_and_hidden_actions() {
        let (request, reply) = pair();
        for (key, value) in [
            ("v", json!(2)),
            ("op", json!("jobs.apply")),
            ("requestId", json!(" ")),
            ("requestId", json!("a".repeat(129))),
            ("page", json!(0)),
            ("page", json!(1001)),
            ("page", json!(1.5)),
            ("limit", json!(0)),
            ("limit", json!(51)),
            ("query", json!("")),
            ("query", json!("Bearer sample")),
            ("query", json!("测".repeat(121))),
            ("city", json!("城".repeat(61))),
            ("city", Value::Null),
            ("extensionId", json!("jobdesk.source.structured")),
        ] {
            let (mut bad, mut echoed) = (request.clone(), reply.clone());
            bad[key] = value.clone();
            if matches!(key, "v" | "page" | "extensionId" | "requestId") {
                echoed[key] = value;
            }
            assert!(validate(&bad, &echoed).is_err(), "{key}");
        }
        for (key, value) in [
            ("v", json!("1")),
            ("page", json!(2)),
            ("requestId", json!("other")),
            ("extensionId", json!("jobdesk.source.zhaopin")),
            ("op", json!("jobs.apply")),
            ("more", json!(1)),
            ("authoritative", json!(true)),
            ("authoritative", json!("false")),
            ("items", Value::Null),
            ("reason", json!("blocked")),
        ] {
            let mut bad = reply.clone();
            bad[key] = value;
            assert!(validate(&request, &bad).is_err(), "{key}");
        }
        for key in [
            "cookie", "password", "account", "headers", "resume", "apply", "send", "action",
        ] {
            let mut bad = request.clone();
            bad[key] = json!("x");
            assert!(validate(&bad, &reply).is_err());
            let mut bad = reply.clone();
            bad[key] = json!("x");
            assert!(validate(&request, &bad).is_err());
            let mut bad = reply.clone();
            bad["items"][0][key] = json!("x");
            assert!(validate(&request, &bad).is_err());
        }
    }

    #[test]
    fn rejects_invalid_jobs_and_nonpublic_links() {
        let (request, reply) = pair();
        for (key, value) in [
            ("jd", json!("短")),
            ("jd", json!("长".repeat(18001))),
            ("company", json!(" ")),
            ("title", json!("岗".repeat(161))),
            ("notes", json!("Cookie: sample")),
            ("notes", json!(r#"{"resume":"sample"}"#)),
            ("external_id", json!("../x")),
            ("city", Value::Null),
            ("deadline", json!("2027-02-29 00:00:00")),
        ] {
            let mut bad = reply.clone();
            bad["items"][0][key] = value;
            assert!(validate(&request, &bad).is_err(), "{key}");
        }
        for link in [
            "http://www.zhipin.com/job",
            "https://jobs.zhaopin.com/job",
            "https://fakezhipin.com/job",
            "https://zhipin.com.invalid/job",
            "https://x:pw@www.zhipin.com/job",
            "https://@zhipin.com/job",
            "https://zhipin.com:8443/job",
            "https://zhipin.com/job#",
            "https://zhipin.com/job?securityId=sample",
            "https://zhipin.com/job?%74oken=sample",
            "https://zhipin.com/job?id=1%26session%3Dsample",
            "https://zhipin.com/job?cookie=sample",
            "https://zhipin.com/session/sample",
            "https://zhipin.com/refresh_token/sample",
            "https://zhipin.com/apply.html",
            "https://zhipin.com/job?redirect=https://invalid.test/",
        ] {
            let mut bad = reply.clone();
            bad["items"][0]["source"] = json!(link);
            assert!(validate(&request, &bad).is_err(), "{link}");
        }
    }
}
