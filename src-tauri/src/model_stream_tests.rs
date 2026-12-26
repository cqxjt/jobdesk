use super::*;
use crate::task::Task;

#[test]
fn codex_child_omits_inherited_model_and_bridge_keys() {
    let mut cmd = Command::new("unused-fixture");
    for name in [
        "OPENAI_API_KEY",
        "DSH_API_KEY",
        "CODEX_API_KEY",
        "JOBDESK_WORKER_WORKSPACE",
    ] {
        cmd.env(name, "dummy");
    }
    isolate_codex(&mut cmd);
    assert!(!cmd
        .get_envs()
        .any(|(_, v)| v == Some(std::ffi::OsStr::new("dummy"))));
}

#[test]
fn provider_keys_never_become_profile_or_reply_content() {
    let marker = format!("sk-{}", "FictionalKey".repeat(3));
    for field in ["name", "model", "base"] {
        let mut p = Provider {
            kind: "compatible".into(),
            name: "Example".into(),
            model: "json".into(),
            base: "https://example.invalid/v1".into(),
            ..Default::default()
        };
        match field {
            "name" => p.name = marker.clone(),
            "model" => p.model = marker.clone(),
            _ => p.base.push_str(&format!("/{marker}")),
        }
        let error = validate(&p).unwrap_err();
        assert!(!error.contains(&marker));
    }
    assert_eq!(
        safe_reply("test response", "test-key").unwrap(),
        "test response"
    );
    assert!(safe_reply("reply: fictional-value", "fictional-value").is_err());
    assert!(safe_reply(&marker, "").is_err());
    assert_eq!(
        mask_credentials("jobdesk-testing-project"),
        "jobdesk-testing-project"
    );
    assert!(!mask_credentials("DSH_API_KEY=fictional-value").contains("fictional-value"));
}

// Run this test binary as a private stdio peer. Never pass test inputs to an
// installed Codex instance, and never allow provider paths in stored data.
fn fake_agent(mode: &str) {
    println!();
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        let req: Value = serde_json::from_str(&line).unwrap();
        let id = &req["id"];
        let result = match req["method"].as_str().unwrap() {
            "initialize" => json!({}),
            "initialized" => continue,
            "account/read" => json!({"account":{"type":"test"}}),
            "thread/start" => json!({"thread":{"id":"fake-thread"}}),
            "turn/start" => {
                assert_eq!(req["params"]["effort"], "low");
                if mode == "early" {
                    println!(
                        "{}",
                        json!({"method":"item/completed","params":{"item":{"type":"webSearch"}}})
                    );
                    println!(
                        "{}",
                        json!({"method":"item/completed","params":{"item":{"type":"agentMessage","text":"[]"}}})
                    );
                    println!(
                        "{}",
                        json!({"method":"turn/completed","params":{"turn":{"status":"completed"}}})
                    );
                }
                json!({"turn":{"id":"mock-turn"}})
            }
            _ => panic!("unexpected command"),
        };
        println!("{}", json!({"id":id,"result":result}));
        std::io::stdout().flush().unwrap();
    }
}
#[test]
fn codex_stdio_early_result_and_silent_agent() {
    if let Ok(mode) = std::env::var("JOBDESK_SYNTHETIC_PEER") {
        fake_agent(&mode);
        return;
    }
    let desk = Workspace::default();
    let prompt = build_prompt(&desk, "", "search", "").unwrap();
    assert!(!prompt.user.contains("最多 3 条") && prompt.user.contains("不用凑数"));
    for mode in ["early", "silent"] {
        let mut cmd = Command::new(std::env::current_exe().unwrap());
        cmd.env("JOBDESK_SYNTHETIC_PEER", mode)
            .creation_flags(HIDDEN)
            .args([
                "--exact",
                "model::stream_tests::codex_stdio_early_result_and_silent_agent",
                "--nocapture",
            ]);
        let task = Task::new("search");
        let end = Instant::now() + Duration::from_secs(4);
        let session = Session::connect(cmd, &task.signal, end).unwrap();
        let before = Instant::now();
        if mode == "early" {
            assert_eq!(submit_turn(session, &desk.provider, &prompt).unwrap(), "[]");
        } else {
            std::thread::scope(|scope| {
                scope.spawn(|| {
                    while Instant::now() < end && task.info()["stage"] != "等待模型回复" {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    let waiting = task.info()["stage"] == "等待模型回复";
                    task.cancel();
                    assert!(waiting);
                });
                let err = submit_turn(session, &desk.provider, &prompt).unwrap_err();
                assert!(err.contains("已停止"));
            });
            assert_eq!(task.info()["state"], "cancelled");
        }
        assert!(before.elapsed() < Duration::from_secs(2));
    }
}
