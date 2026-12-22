use crate::service::{handle, Host};
use serde_json::{json, Value};
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    time::{Duration, Instant},
};

fn setup() -> (tempfile::TempDir, Host, TcpListener) {
    let td = tempfile::tempdir().unwrap();
    let host = Host::open(td.path()).unwrap();
    let socket = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let base = format!("http://{}/v1", socket.local_addr().unwrap());
    handle(&host,json!({"op":"provider","key":"test-key","provider":{"kind":"compatible","model":"mock","base":base}})).unwrap();
    (td, host, socket)
}
fn incoming(socket: &TcpListener) -> TcpStream {
    socket.set_nonblocking(true).unwrap();
    let start = Instant::now();
    let mut sock = loop {
        if let Ok((s, _)) = socket.accept() {
            break s;
        }
        assert!(
            start.elapsed() < Duration::from_secs(4),
            "no model connection"
        );
        std::thread::sleep(Duration::from_millis(10));
    };
    sock.set_nonblocking(false).unwrap();
    sock.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    let mut buf = [0; 8192];
    let mut n = 0;
    while n < buf.len() {
        let r = sock.read(&mut buf[n..]).unwrap();
        assert!(r > 0);
        n += r;
        if buf[n - 1] == b'}' {
            break;
        }
    }
    sock
}
fn reply(sock: &mut TcpStream) {
    let body = r#"{"choices":[{"message":{"content":"模拟建议"}}]}"#;
    let _=write!(sock,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body);
}
fn start(host: &Host) -> Value {
    handle(host, json!({"op":"test_model"})).unwrap()["task"]["id"].clone()
}
fn wait(host: &Host, id: &Value) -> Value {
    let start = Instant::now();
    loop {
        let task = handle(host, json!({"op":"task_status","id":id})).unwrap();
        if task["state"] != "running" {
            return task;
        }
        assert!(start.elapsed() < Duration::from_secs(4));
        std::thread::sleep(Duration::from_millis(15));
    }
}
#[test]
fn saved_search_model_is_independent_and_bound_to_preview() {
    let (_td, host, socket) = setup();
    let before = host.snapshot().unwrap();
    let default_id = before["provider"]["id"].clone();
    assert_eq!(before["providers"].as_array().unwrap().len(), 2);
    assert_eq!(before["search_profile"], "codex");
    assert!(handle(
        &host,
        json!({"op":"model_preview","profile":default_id,"kind":"search","text":""})
    )
    .is_err());
    let url = format!("http://{}/v1", socket.local_addr().unwrap());
    let saved=handle(&host,json!({"op":"provider","key":"isolated-test","provider":{"id":"","kind":"compatible","name":"检索样例","base":url,"model":"fixture-web","web_search":true},"make_default":false})).unwrap();
    let choice = saved["id"].clone();
    assert!(choice.is_string());
    handle(&host, json!({"op":"search_provider","profile":choice})).unwrap();
    assert_eq!(host.snapshot().unwrap()["provider"]["id"], default_id);
    assert_eq!(host.snapshot().unwrap()["search_profile"], choice);
    assert!(!host
        .snapshot()
        .unwrap()
        .to_string()
        .contains("isolated-test"));
    let prep = |profile: &Value| {
        handle(
            &host,
            json!({"op":"model_preview","profile":profile,"kind":"search","text":""}),
        )
    };
    let preview = prep(&choice).unwrap();
    assert!(prep(&json!("missing")).is_err());
    let mut req = json!({"op":"ask","kind":"search","text":"","profile":choice,"consent":true,"sig":prep(&json!("codex")).unwrap()["signature"]});
    assert!(handle(&host, req.clone()).is_err());
    req["sig"] = preview["signature"].clone();
    let id = handle(&host, req).unwrap()["task"]["id"].clone();
    let mut live = incoming(&socket);
    let content = json!([{"company":"样例智能","title":"智能体运营","jd":"普通本科，专业不限","source":"https://example.org/jobs/test","approved":true,"confirmed":"fake"}]);
    let body = json!({"choices":[{"message":{"content":content.to_string()}}]}).to_string();
    write!(live,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body).unwrap();
    let end = wait(&host, &id);
    assert_eq!(end["state"], "done", "{end}");
    let after = host.snapshot().unwrap();
    assert_eq!(after["provider"]["id"], default_id);
    assert!(after["runs"][0]["text"]
        .as_str()
        .unwrap()
        .contains("检索样例"));
    let j = &after["jobs"][0];
    assert!(j["origin"].as_str().unwrap().contains("检索样例"));
    assert_eq!(j["source_ok"], false);
    assert_eq!(j["approved"], false);
    assert_eq!(j["confirmed"], "");
    assert_eq!(after["packets"], json!([]));
}
#[test]
fn paste_previews_validated_leads_and_binds_each_text() {
    let (_td, host, _socket) = setup();
    let mut item = json!({"company":"样例汽车","title":"交付顾问","jd":"接受应届毕业生","source":"https://example.org/jobs/abc"});
    let raw = json!([item]).to_string();
    let preview = handle(&host, json!({"op":"lead_preview","text":raw})).unwrap();
    assert_eq!(preview["rows"][0]["title"], "交付顾问");
    assert_eq!(host.snapshot().unwrap()["jobs"], json!([]));
    item["approved"] = json!(true);
    assert!(handle(
        &host,
        json!({"op":"lead_preview","text":json!([item]).to_string()})
    )
    .is_err());
    assert!(handle(
        &host,
        json!({"op":"lead_import","text":raw,"sig":"changed"})
    )
    .is_err());
    let req = json!({"op":"lead_import","text":raw,"sig":preview["sig"]});
    assert_eq!(handle(&host, req.clone()).unwrap()["run"]["new"], 1);
    assert_eq!(handle(&host, req).unwrap()["run"]["duplicate"], 1);
    assert_eq!(host.snapshot().unwrap()["packets"], json!([]));
}
#[test]
fn no_web_search_is_not_a_successful_empty_round() {
    let (_td, host, _socket) = setup();
    let problem = handle(&host, json!({"op":"lead_preview","text":"NO_WEB_SEARCH"})).unwrap_err();
    assert!(problem.contains("联网"));
    let p = crate::domain::Workspace::default().provider;
    assert!(crate::model::candidates("NO_WEB_SEARCH", &p)
        .unwrap_err()
        .contains("联网"));
    assert_eq!(host.snapshot().unwrap()["runs"], json!([]));
}
#[test]
fn silent_request_cancellable_during_local_run_late_reply_ignored_and_retry_works() {
    let (_td, host, socket) = setup();
    let before = Instant::now();
    let id = start(&host);
    assert!(id.is_string() && before.elapsed() < Duration::from_secs(1));
    let mut stalled = incoming(&socket);
    assert!(handle(&host, json!({"op":"test_model"})).is_err());
    assert!(handle(&host, json!({"op":"cancel_task","id":"stale"})).is_err());
    assert!(handle(&host, json!({"op":"run","online":false})).unwrap()["run"].is_object());
    assert_eq!(
        handle(&host, json!({"op":"cancel_task","id":id})).unwrap()["state"],
        "cancelled"
    );
    let next = start(&host);
    assert_ne!(next, id);
    reply(&mut stalled);
    let mut live = incoming(&socket);
    assert!(handle(&host, json!({"op":"cancel_task","id":id})).is_err());
    assert_eq!(host.snapshot().unwrap()["provider"]["last"], "");
    reply(&mut live);
    assert_eq!(wait(&host, &next)["state"], "done");
    assert_eq!(
        handle(&host, json!({"op":"cancel_task","id":next})).unwrap()["state"],
        "done"
    );
    let s = host.snapshot().unwrap();
    assert!(s["provider"]["status"].as_str().unwrap().contains("已收到"));
    assert_eq!(s["packets"], json!([]));
    assert_eq!(s["runs"].as_array().unwrap().len(), 1);
}
#[test]
fn online_run_without_sources_finishes_locally_exactly_once() {
    let (_td, host, _socket) = setup();
    let task = handle(&host, json!({"op":"run","online":true})).unwrap();
    let status = wait(&host, &task["task"]["id"]);
    assert_eq!(status["state"], "done");
    assert_eq!(status["result"]["run"]["new"], 0);
    assert_eq!(
        host.snapshot().unwrap()["runs"].as_array().unwrap().len(),
        1
    );
}

#[test]
fn changed_role_rejects_background_suggestion() {
    let (_td, host, socket) = setup();
    handle(
        &host,
        json!({"op":"create","job":{"company":"测试企业","title":"运营","jd":"本科，专业不限"}}),
    )
    .unwrap();
    let mut job = host.snapshot().unwrap()["jobs"][0].clone();
    let id = job["id"].clone();
    let preview = handle(
        &host,
        json!({"op":"model_preview","id":id,"kind":"assess","text":"示例资料"}),
    )
    .unwrap();
    let mut req =
        json!({"op":"ask","id":id,"kind":"assess","sig":preview["signature"],"text":"示例资料"});
    assert!(handle(&host, req.clone()).is_err());
    req["consent"] = json!(true);
    let ticket = handle(&host, req).unwrap()["task"]["id"].clone();
    let mut sock = incoming(&socket);
    job["jd"] = json!("本科，要求三年经验");
    handle(&host, json!({"op":"edit","job":job})).unwrap();
    reply(&mut sock);
    let status = wait(&host, &ticket);
    assert_eq!(status["state"], "failed");
    assert!(status["message"].as_str().unwrap().contains("改变"));
    assert_eq!(host.snapshot().unwrap()["proposals"], json!([]));
}
#[test]
fn lock_stops_http_and_never_commits_after_unlock() {
    let (_td, host, socket) = setup();
    handle(&host, json!({"op":"pin","old":"","pin":"test-only123"})).unwrap();
    let id = start(&host);
    let mut stalled = incoming(&socket);
    handle(&host, json!({"op":"lock"})).unwrap();
    assert!(handle(&host, json!({"op":"task_status","id":id})).is_err());
    let mut byte = [0];
    let n = stalled.read(&mut byte);
    assert!(
        matches!(n, Ok(0)) || n.is_err_and(|e| e.kind() == std::io::ErrorKind::ConnectionReset)
    );
    handle(&host, json!({"op":"unlock","pin":"test-only123"})).unwrap();
    assert_eq!(host.snapshot().unwrap()["provider"]["last"], "");
}
