use crate::{domain::*, feeds::*, model::*, vault::*};
use serde_json::json;
#[test]
fn rpc_enforces_review_and_rejects_unknown_actions() {
    let td = tempfile::tempdir().unwrap();
    let host = crate::service::Host::open(td.path()).unwrap();
    let call = |v| crate::service::handle(&host, v);
    let j = job("AI 运营");
    call(json!({"op":"create","job":j})).unwrap();
    let data = call(json!({"op":"state"})).unwrap();
    let id = data["jobs"][0]["id"].as_str().unwrap();
    assert!(call(json!({"op":"mode","mode":"managed"})).is_err());
    assert!(call(json!({"op":"dispatch","id":id,"channel":"mail","sig":""})).is_err());
    assert!(call(json!({"op":"send","recipient":"untrusted@example.org"})).is_err());
    assert!(call(json!({"op":"state"})).unwrap()["packets"]
        .as_array()
        .unwrap()
        .is_empty());
}
#[test]
fn service_locks_and_restores_safely() {
    let td = tempfile::tempdir().unwrap();
    let host = crate::service::Host::open(td.path()).unwrap();
    let call = |v| crate::service::handle(&host, v);
    call(json!({"op":"pin","old":"","pin":"sample-pass123"})).unwrap();
    call(json!({"op":"lock"})).unwrap();
    assert_eq!(call(json!({"op":"state"})).unwrap()["locked"], true);
    assert!(call(json!({"op":"run","online":false})).is_err());
    assert!(call(json!({"op":"unlock","pin":"wrong"})).is_err());
    drop(host);
    let host = crate::service::Host::open(td.path()).unwrap();
    assert_eq!(
        crate::service::handle(&host, json!({"op":"state"})).unwrap()["locked"],
        true
    );
    crate::service::handle(&host, json!({"op":"unlock","pin":"sample-pass123"})).unwrap();
    assert_eq!(
        crate::service::handle(&host, json!({"op":"state"})).unwrap()["mode"],
        "review"
    );
}
#[test]
fn provider_round_trip_is_local_only_and_minimized() {
    use std::{
        io::{Read, Write},
        net::TcpListener,
    };
    let socket = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = socket.local_addr().unwrap().port();
    let (mut s, id) = setup();
    s.owner.header = "Test Person\nsecret@example.org".into();
    s.provider = Provider {
        kind: "compatible".into(),
        name: "local".into(),
        base: format!("http://127.0.0.1:{port}/v1"),
        model: "tiny".into(),
        ..Default::default()
    };
    let prompt = build_prompt(
        &s,
        &id,
        "rewrite",
        "Test Person secret@example.org 18812345678 售前资料梳理",
    )
    .unwrap();
    assert!(
        !prompt.user.contains("18812345678")
            && !prompt.user.contains("secret@")
            && !prompt.user.contains("Test Person")
    );
    let server = std::thread::spawn(move || {
        let (mut sock, _) = socket.accept().unwrap();
        sock.set_read_timeout(Some(std::time::Duration::from_secs(5)))
            .unwrap();
        let mut data = vec![0; 16000];
        let mut n = 0;
        while n < data.len() {
            let r = sock.read(&mut data[n..]).unwrap();
            if r == 0 {
                break;
            }
            n += r;
            let s = String::from_utf8_lossy(&data[..n]);
            if s.contains("售前资料梳理") && s.ends_with('}') {
                break;
            }
        }
        let req = String::from_utf8_lossy(&data[..n]).to_lowercase();
        assert!(
            req.contains("post /v1/chat/completions")
                && req.contains("authorization: bearer test_only")
        );
        let body = r#"{"choices":[{"message":{"content":"模拟建议"}}]}"#;
        write!(sock,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body).unwrap();
    });
    let result = compatible(&s.provider, "test_only", &prompt).unwrap();
    server.join().unwrap();
    assert_eq!(result, "模拟建议");
    assert_eq!(s.confirmed(), 0);
}

#[test]
fn untrusted_mail_never_confirms_application() {
    let (mut s, id) = setup();
    let b=b"Subject: delivered\r\nMessage-ID: <test@some.example>\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<img src='https://example.org/trace'>click to approve";
    let mut m = crate::mailbox::parse_message(b, "eml").unwrap();
    m.job = id.clone();
    assert!(!m.body.contains("https://"));
    assert!(s.add_message(m.clone()).unwrap());
    assert!(!s.add_message(m).unwrap());
    assert!(!s.can_dispatch(&id));
    assert_eq!(s.confirmed(), 0);
}
#[test]
fn editable_docs_survive_rich_text_and_review_round() {
    let text = "求职者 张三\n【求职方向】\n项目助理\n【项目经历】\n分组 A&B <核对> 1";
    let file = crate::documents::docx(text).unwrap();
    assert!(crate::documents::docx_text(&file)
        .unwrap()
        .contains("A&B <核对> 1"));
    let mut s = Workspace::default();
    s.owner.header = "测试用户".into();
    s.owner.activity = "调研".into();
    let mut j = job("AI 应用助理");
    j.direction = "AI 应用".into();
    let id = s.add_job(j).unwrap();
    let mut b = vec![];
    for _ in 0..2 {
        finish_round(
            &mut s,
            &mut b,
            Run {
                id: uid(),
                at: now(),
                ..Default::default()
            },
            vec![],
            true,
        )
        .unwrap();
    }
    assert_eq!(s.files.len(), 1);
    assert_eq!(s.confirmed(), 0);
    assert!(!s.can_dispatch(&id));
}

fn job(title: &str) -> Job {
    Job {
        company: "样例装备".into(),
        title: title.into(),
        city: "重庆".into(),
        source: "https://example.org/jobs/3".into(),
        jd: "面向本科应届，专业不限，底薪 6100 元，协助产品培训".into(),
        salary: 6100,
        ..Default::default()
    }
}
fn file() -> Document {
    Document {
        id: "a".into(),
        name: "样例.pdf".into(),
        digest: "hashone".into(),
        kind: "pdf".into(),
        ..Default::default()
    }
}
fn setup() -> (Workspace, String) {
    let mut s = Workspace::default();
    let id = s.add_job(job("客户培训助理")).unwrap();
    s.files.push(file());
    let j = s.job_mut(&id).unwrap();
    j.doc = "a".into();
    j.source_ok = true;
    j.qualification_ok = true;
    j.notes = "经本人核实".into();
    (s, id)
}

#[test]
fn never_enable_managed_or_forge_submission() {
    let (mut s, id) = setup();
    assert!(s.apply(json!({"op":"mode","mode":"managed"})).is_err());
    assert_eq!(s.mode, "review");
    assert!(s.begin_dispatch(&id, "web", "").is_err());
    let mut p = job("伪造状态");
    p.stage = "已投递".into();
    p.confirmed = "2026-01-01".into();
    p.source_ok = true;
    let other = s.add_job(p).unwrap();
    assert!(s.job(&other).unwrap().confirmed.is_empty());
    assert!(!s.job(&other).unwrap().source_ok);
    assert_eq!(s.confirmed(), 0);
}
#[test]
fn approvals_bind_exact_record_and_are_single_use() {
    let (mut s, id) = setup();
    let sig = s.signature(&id).unwrap();
    s.approve(&id, &sig).unwrap();
    assert!(s.can_dispatch(&id));
    let mut drift = s.clone();
    drift.job_mut(&id).unwrap().source = "https://example.net/different".into();
    assert!(!drift.can_dispatch(&id));
    drift = s.clone();
    drift.files[0].digest = "different".into();
    assert!(!drift.can_dispatch(&id));
    drift = s.clone();
    drift.job_mut(&id).unwrap().body = "new".into();
    assert!(drift.begin_dispatch(&id, "web", &sig).is_err());
    assert!(s.begin_dispatch(&id, "mail", &sig).is_err());
    s.begin_dispatch(&id, "web", &sig).unwrap();
    assert!(s.begin_dispatch(&id, "web", &sig).is_err());
    assert_eq!(s.confirmed(), 0);
    s.confirm(&id, "官网", "确认编号测试 1", "2026-12-20 13:00")
        .unwrap();
    s.confirm(&id, "邮箱", "确认编号测试 2", "2026-12-20 14:00")
        .unwrap();
    assert_eq!(s.confirmed(), 1);
    assert!(!s.can_dispatch(&id));
    assert_eq!(s.job(&id).unwrap().sent_doc, "a");
}
#[test]
fn duplicate_and_update_prevention() {
    let (mut s, id) = setup();
    assert!(s.add_job(job("客户培训助理 ")).is_err());
    let sig = s.signature(&id).unwrap();
    s.approve(&id, &sig).unwrap();
    assert!(s.apply(json!({"op":"bind","id":id,"doc":"never"})).is_err());
    let mut j = s.job(&id).unwrap().clone();
    j.title = "新的岗位".into();
    s.update_job(j).unwrap();
    assert!(!s.can_dispatch(&id));
    assert!(s.approve(&id, &sig).is_err());
}
#[test]
fn filters_distinguish_hard_rules_and_preferences() {
    let rules = Rules::default();
    for text in [
        "限计算机类专业",
        "必须掌握一门编程语言",
        "本科及以上，要求计算机或软件工程专业",
        "至少两年工作经验",
        "要求英语口语流利",
        "仅限2027届毕业生",
        "硕士及以上学历",
        "熟练使用JavaScript",
        "博士研究生及以上",
        "要求 985 或 211 院校",
    ] {
        assert_eq!(
            screen("海外项目助理", text, &rules).level,
            "exclude",
            "{text}"
        );
    }
    for text in [
        "专业不限，计算机相关专业优先",
        "接受2026、2027届",
        "不要求编程经验",
        "不限专业，非编程岗",
        "三年工作经验优先",
        "本科及以上，英语四级",
    ] {
        assert_ne!(
            screen("汽车产品运营", text, &rules).level,
            "exclude",
            "{text}"
        );
    }
    assert_eq!(
        screen("某某人寿保险股份有限公司 产品咨询", "不限", &rules).level,
        "exclude"
    );
}
#[test]
fn storage_survives_and_authenticates() {
    let dir = tempfile::tempdir().unwrap();
    let marker = "简历文件绝密标记AA0jdx";
    let path = dir.path();
    let mut v = Vault::open(path).unwrap();
    v.change(|s, _| {
        s.rules.note = marker.into();
        Ok(())
    })
    .unwrap();
    let b = v
        .add_file(
            "private.pdf",
            format!("%PDF-1.7\n{marker}").as_bytes(),
            "归档",
        )
        .unwrap();
    drop(v);
    for ent in std::fs::read_dir(path).unwrap() {
        let p = ent.unwrap().path();
        if p.is_file() {
            let bytes = std::fs::read(p).unwrap();
            assert!(!String::from_utf8_lossy(&bytes).contains(marker));
        }
    }
    let v = Vault::open(path).unwrap();
    assert_eq!(v.state.rules.note, marker);
    assert!(String::from_utf8(v.bytes(&b).unwrap())
        .unwrap()
        .contains(marker));
    let mut pack = v.backup("test-passphrase-for-vault").unwrap();
    assert!(decode_backup(&pack, "incorrect-passphrase").is_err());
    let (s, docs) = decode_backup(&pack, "test-passphrase-for-vault").unwrap();
    assert_eq!(s.rules.note, marker);
    assert_eq!(docs.len(), 1);
    *pack.last_mut().unwrap() ^= 1;
    assert!(decode_backup(&pack, "test-passphrase-for-vault").is_err());
}
#[test]
fn network_inputs_are_limited() {
    for x in [
        "file:///etc/hosts",
        "http://notlocal.example/v1",
        "https://user:key@example.org/v1",
        "https://example.org/v1?key=secret",
        "http://192.168.1.2:11434/v1",
    ] {
        assert!(model_url(x).is_err(), "{x}");
    }
    for x in [
        "https://example.org/v1",
        "http://127.0.0.1:11434/v1",
        "http://localhost:8888/v1",
    ] {
        assert!(model_url(x).is_ok(), "{x}");
    }
    assert!(check_web_link("file:///a.txt").is_err());
    assert!(check_web_link("https://localhost/a").is_err());
    assert!(check_web_link("https://example.org/a").is_ok());
    assert!(check_web_link("https://127.0.0.1/a").is_err());
}
#[test]
fn only_allow_local_official_feed_formats() {
    let text = r#"<script type="application/ld+json">{"@type":"JobPosting","title":"培训助理","description":"<p>专业不限</p>","hiringOrganization":{"name":"样例汽车"}}</script>"#;
    let list = extract_jobs("https://example.org/detail", "测试", text).unwrap();
    assert_eq!(list[0].title, "培训助理");
    assert_eq!(list[0].company, "样例汽车");
    assert!(list[0].jd.contains("专业不限"));
}
#[test]
fn managed_rehearsal_is_configurable_but_never_authorizes() {
    let (mut s, id) = setup();
    let r = json!({"op":"managed_preview","settings":{"companies":s.jobs[0].company.clone(),"limit":2,"days":3,"minimum":5000}});
    assert!(s.apply(r).is_ok());
    assert!(s
        .apply(json!({"op":"managed_preview","settings":{"limit":9999}}))
        .is_err());
    assert_eq!(s.mode, "review");
    assert!(!s.can_dispatch(&id));
    assert!(s.packets.is_empty());
}
#[test]
fn constraints_respect_preference_and_waivers() {
    let r = Rules {
        major: "环境工程".into(),
        ..Default::default()
    };
    for t in [
        "需熟练编写程序",
        "英语听说读写流利",
        "必须本科第一批院校毕业",
        "限信息技术类专业",
        "本科，要求具备一年及以上工作经验",
        "要求精通Golang",
        "限2027届本科",
    ] {
        assert!(!screen("应用运营", t, &r).hard.is_empty(), "{t}");
    }
    for t in [
        "不限专业，接受无经验，计算机背景优先",
        "有一年经验优先，优秀应届生可放宽",
        "工作经验1至3年，优秀应届生亦可",
        "本科，要求2026届，不要求编程",
        "明确不需要写代码",
        "四级以上，六级优先",
        "优先考虑重点大学本科",
    ] {
        assert!(screen("AI 运营", t, &r).hard.is_empty(), "{t}");
    }
}
#[test]
fn inaccurate_marking_and_duplicate_effects_are_prevented() {
    let (mut s, id) = setup();
    let mut j = s.job(&id).unwrap().clone();
    j.batch = "其他场次".into();
    assert!(s.add_job(j).is_err());
    s.confirm(&id, "网申", "示例真实回执", "2024-01-01 10:01")
        .unwrap();
    s.apply(
        json!({"op":"stage","id":id,"stage":"面试中","note":"下一轮通知","due":"2030-01-01T12:00"}),
    )
    .unwrap();
    s.apply(json!({"op":"stage","id":id,"stage":"流程结束","note":"流程终止","due":""}))
        .unwrap();
    assert!(!s.messages.iter().any(|m| !m.done && !m.due.is_empty()));
}
#[test]
fn graduation_ranges_and_simulation_boundaries() {
    let r = Rules::default();
    for text in [
        "面向 2025 至 2027 届本科",
        "只招2024—2026届",
        "面向 2025年到2027届毕业生",
        "接受2025、2026届毕业生",
    ] {
        assert!(screen("国际技术员", text, &r).hard.is_empty(), "{text}");
    }
    assert!(!screen("产品", "仅限2027–2028届", &r).hard.is_empty());
    let (mut s, id) = setup();
    s.mailbox = "sender@qq.com".into();
    s.managed.companies = s.job(&id).unwrap().company.clone();
    assert_eq!(s.simulate(true)[0].route, "转为人工");
    let j = s.job_mut(&id).unwrap();
    j.filed_at = now();
    j.channel = "mail".into();
    j.recipient = "hr@example.org".into();
    j.subject = "应聘".into();
    j.body = "简历请查收".into();
    assert_eq!(s.simulate(false)[0].route, "转为人工");
    assert_eq!(s.simulate(true)[0].route, "模拟通过");
    assert!(!s.can_dispatch(&id));
    s.job_mut(&id).unwrap().salary = 0;
    assert_eq!(s.simulate(true)[0].route, "转为人工");
}
#[test]
fn local_public_leads_are_deduped_and_cannot_send() {
    let dir = tempfile::tempdir().unwrap();
    let h = crate::service::Host::open(dir.path()).unwrap();
    let f = dir.path().join("leads");
    std::fs::create_dir_all(&f).unwrap();
    let (job, mut bad) = (
        json!({"company":"示例工具","title":"AI 运营","source":"https://example.org/jobs/3","city":"上海","jd":"本科应届，专业不限，AI 工具落地"}),
        json!({"company":"错误公司","title":"岗位","jd":"介绍","source":"https://example.org/item","approval":"allow","recipient":"test@example.org"}),
    );
    let lead = serde_json::to_vec(&vec![job.clone(), job]).unwrap();
    std::fs::write(f.join("first.json"), &lead).unwrap();
    std::fs::write(f.join("duplicate.json"), &lead).unwrap();
    std::fs::write(f.join("bad.json"), json!([bad]).to_string()).unwrap();
    let run = crate::service::handle(&h, json!({"op":"run","online":false})).unwrap();
    assert_eq!(run["run"]["new"], 1);
    assert_eq!(run["run"]["duplicate"], 1);
    assert_eq!(run["run"]["errors"].as_array().unwrap().len(), 1);
    assert_eq!(h.snapshot().unwrap()["jobs"][0]["approved"], false);
    assert_eq!(h.snapshot().unwrap()["jobs"][0]["source_ok"], false);
    assert!(h.snapshot().unwrap()["packets"]
        .as_array()
        .unwrap()
        .is_empty());
    bad["source"] = json!("file:///C:/example");
    std::fs::write(f.join("bad.json"), json!([bad]).to_string()).unwrap();
    let run = crate::service::handle(&h, json!({"op":"run","online":false})).unwrap();
    assert_eq!(run["run"]["read"], 0);
    assert_eq!(run["run"]["new"], 0);
}
#[test]
fn accepting_a_suggestion_is_atomic() {
    let dir = tempfile::tempdir().unwrap();
    let (s, id) = setup();
    let mut db = Vault::open(dir.path()).unwrap();
    let mut j = s.job(&id).unwrap().clone();
    j.doc.clear();
    let id = db.change(|s, _| s.add_job(j)).unwrap();
    db.change(|s, _| {
        s.proposals.push(CandidateDraft {
            job: id.clone(),
            id: "abc".into(),
            comment: "rewrite".into(),
            proposed: "测试建议稿内容".into(),
            ..Default::default()
        });
        Ok(())
    })
    .unwrap();
    drop(db);
    let h = crate::service::Host::open(dir.path()).unwrap();
    let mut req = json!({"op":"save_draft","id":id,"version":1,"text":"示例项目材料审核，新版本保存且不会直接对外发送。","proposal":"nonexistent"});
    assert!(crate::service::handle(&h, req.clone()).is_err());
    req["proposal"] = json!("abc");
    crate::service::handle(&h, req).unwrap();
    let s = h.snapshot().unwrap();
    assert_eq!(s["proposals"][0]["resolved"], true);
    assert_eq!(s["files"].as_array().unwrap().len(), 1);
}
#[test]
fn signed_recipient_and_attachment_match_final_envelope() {
    let (mut s, id) = setup();
    s.mailbox = "demo@qq.com".into();
    let bytes = b"%PDF-1.4\nexample-file".to_vec();
    s.files[0].digest = hash(&bytes);
    let j = s.job_mut(&id).unwrap();
    j.channel = "mail".into();
    j.recipient = "first@example.org".into();
    j.body = "A reviewed message".into();
    j.subject = "Test application".into();
    let sig = s.signature(&id).unwrap();
    s.approve(&id, &sig).unwrap();
    let mut other = s.clone();
    other.jobs[0].recipient = "second@example.org".into();
    assert!(!other.can_dispatch(&id));
    let packet = s.begin_dispatch(&id, "mail", &sig).unwrap();
    assert!(crate::mailbox::compose(&s.mailbox, &packet, &s.files[0], vec![1, 2]).is_err());
    let msg = crate::mailbox::compose(&s.mailbox, &packet, &s.files[0], bytes).unwrap();
    assert_eq!(msg.envelope().to().len(), 1);
    assert_eq!(msg.envelope().to()[0].to_string(), "first@example.org");
    let raw = String::from_utf8(msg.formatted()).unwrap();
    assert_eq!(raw.matches("Content-Disposition: attachment").count(), 1);
    assert!(raw.contains("Test application"));
}
#[test]
fn prompt_scrubs_contact_tokens_across_public_fields() {
    let (mut s, id) = setup();
    s.owner.header = "Demo Person\n555".into();
    let j = s.job_mut(&id).unwrap();
    j.city = "City, sample@example.org".into();
    j.company = "Demo Person 工作室".into();
    j.pay = "138 0000 1111".into();
    j.jd = "AI 应用，详见 https://example.org/private 。".into();
    let p = build_prompt(&s, &id, "assess", "Demo Person, sample@example.org").unwrap();
    assert!(
        !p.user.contains("Demo Person")
            && !p.user.contains("sample@example")
            && !p.user.contains("138 0000")
            && !p.user.contains("/private")
    );
}
#[test]
fn role_requirements_drive_local_project_order() {
    let mut j = job("AI 应用顾问");
    j.direction = "AI 应用".into();
    let o = Owner {
        header: "个人".into(),
        projects: "图纸设计    整理设备清单\n用户反馈    复盘需求和测试流程".into(),
        ..Default::default()
    };
    j.jd = "核对设备清单，检查图纸设计和工艺参数，建立流程清单".into();
    let t = crate::documents::draft_text(&o, &j);
    assert!(t.find("图纸设计") < t.find("用户反馈"));
    j.jd = "面向用户反馈，开展需求梳理，持续跟踪业务流程。".into();
    let t = crate::documents::draft_text(&o, &j);
    assert!(t.find("图纸设计") > t.find("用户反馈"));
}
#[test]
fn repeat_submission_blocks_even_if_reformatted() {
    let (mut s, id) = setup();
    let mut original = s.job(&id).unwrap().clone();
    original.batch = "2027 校招".into();
    s.update_job(original.clone()).unwrap();
    s.confirm(&id, "官网", "编号已收到", "2025-01-01 09:15")
        .unwrap();
    original.title = "客户培训助理（上海）".into();
    original.batch = "第二批".into();
    assert!(s.add_job(original).is_err());
}
#[test]
fn disabled_overseas_and_active_deadlines() {
    let r = Rules {
        overseas: false,
        ..Rules::default()
    };
    let mut j = job("项目助理");
    j.jd = "本科，需长期驻外".into();
    j.refresh(&r);
    assert_eq!(j.check.level, "exclude");
    j.jd = "本科，无需长期驻外".into();
    j.refresh(&r);
    assert_ne!(j.check.level, "exclude");
    let mut s = Workspace::default();
    j.deadline = "2020-12-01 03:00".into();
    j.direction = "海外".into();
    s.owner.header = "某虚构姓名及材料个人资料".into();
    s.add_job(j).unwrap();
    let round = finish_round(&mut s, &mut vec![], Run::default(), vec![], true).unwrap();
    assert_eq!(round.drafts, 0);
}
#[test]
fn portable_backup_reopens_with_attachments_without_authorizations() {
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    let mut source = Vault::open(a.path()).unwrap();
    let (id,doc)=source.change(|s,files|{
        let id=s.add_job(job("产品应用助理"))?;
        let material=crate::documents::save_draft(s,files,&id,"虚构姓名\n【项目】\n这是一个仅用于备份与恢复验证的虚构项目。","测试")?;
        s.apply(json!({"op":"check","id":id,"source_ok":true,"qualification_ok":true}))?;
        s.apply(json!({"op":"feed","feed":{"name":"样例","url":"https://example.org/jobs","active":true}}))?;
        s.mailbox="test@qq.com".into();
        s.provider=Provider{kind:"compatible".into(),base:"https://example.org/v1".into(),model:"fixture".into(),..Default::default()};
        files.push(("secret:provider".into(),b"sample-never-export".to_vec()));
        let sig=s.signature(&id)?;
        s.approve(&id,&sig)?;
        Ok((id,material))
    }).unwrap();
    assert!(source.state.can_dispatch(&id));
    let image = source.backup("sample-original-secret").unwrap();
    let (data, blobs) = decode_backup(&image, "sample-original-secret").unwrap();
    assert!(data.mailbox.is_empty() && data.provider.base.is_empty());
    let mut dest = Vault::open(b.path()).unwrap();
    dest.change(|_, files| {
        files.push(("secret:mail".into(), b"old-credential".to_vec()));
        Ok(())
    })
    .unwrap();
    dest.restore(data, blobs).unwrap();
    drop(dest);
    let reopened = Vault::open(b.path()).unwrap();
    assert_eq!(reopened.state.mode, "review");
    assert!(!reopened.state.can_dispatch(&id));
    assert_eq!(reopened.verify_files().unwrap(), 1);
    assert!(crate::documents::docx_text(&reopened.bytes(&doc).unwrap())
        .unwrap()
        .contains("虚构项目"));
    assert_eq!(reopened.bytes(&doc).unwrap(), source.bytes(&doc).unwrap());
    assert!(
        reopened.secret("mail").unwrap().is_empty()
            && reopened.secret("provider").unwrap().is_empty()
    );
    assert_eq!(reopened.state.provider.kind, "codex");
    assert!(!reopened.state.feeds[0].active);
}
#[test]
fn batch_authorization_rolls_back_if_one_packet_changed() {
    let t = tempfile::tempdir().unwrap();
    let mut store = Vault::open(t.path()).unwrap();
    let mut items = vec![];
    for (n, role) in ["项目培训", "项目跟进"].iter().enumerate() {
        let entry = store
            .change(|s, b| {
                let mut j = job(role);
                j.source = format!("https://example.org/jobs/{}", n + 1);
                let id = s.add_job(j)?;
                crate::documents::save_draft(
                    s,
                    b,
                    &id,
                    &format!("{role}的示例材料  用于审批撤销测试   模拟数据"),
                    "测试",
                )?;
                s.apply(json!({"op":"check","id":id,"source_ok":true,"qualification_ok":true}))?;
                Ok((id.clone(), s.signature(&id)?))
            })
            .unwrap();
        items.push(entry);
    }
    let mut drift = store.state.job(&items[1].0).unwrap().clone();
    drift.city = "另一地点".into();
    store.change(|s, _| s.update_job(drift)).unwrap();
    drop(store);
    let host = crate::service::Host::open(t.path()).unwrap();
    assert!(crate::service::handle(&host, json!({"op":"approve_many","items":items})).is_err());
    assert!(host.snapshot().unwrap()["jobs"]
        .as_array()
        .unwrap()
        .iter()
        .all(|j| j["approved"] == false));
}
#[test]
fn search_center_is_separate_from_workspace_and_requires_preview() {
    let td = tempfile::tempdir().unwrap();
    let h = crate::service::Host::open(td.path()).unwrap();
    let before = h.snapshot().unwrap();
    let send = |v| crate::service::handle(&h, v);
    let data = send(serde_json::json!({"op":"search_status"})).unwrap();
    let id = &data["sources"][0]["id"];
    assert_eq!(data["armed"], false);
    assert_eq!(data["running"], false);
    assert!(id.is_string());
    assert!(send(serde_json::json!({"op":"search_start","mode":"full","ids":[id]})).is_err());
    assert!(
        send(serde_json::json!({"op":"search_config","ids":[id],"hours":6,"enabled":true}))
            .is_err()
    );
    assert!(send(serde_json::json!({"op":"search_add","items":[{"url":"http://localhost/jobs","name":"测试"}]})).is_err());
    send(serde_json::json!({"op":"search_add","items":[{"url":"https://example.org/jobs","name":"测试","tags":"跨行业","category":"其他"}]})).unwrap();
    let after = h.snapshot().unwrap();
    assert_eq!(before["revision"], after["revision"]);
    assert_eq!(before["jobs"], after["jobs"]);
    assert_eq!(before["files"], after["files"]);
    assert_eq!(before["scheduling"], after["scheduling"]);
}
