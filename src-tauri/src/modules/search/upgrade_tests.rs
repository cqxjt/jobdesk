//! End-to-end checks use ephemeral encrypted stores and local observations only.
use super::*;
use crate::service::handle;

fn notice() -> Value {
    let url = "https://example.org/jobs/2026";
    json!({
        "op":"search_capture", "kind":"notice", "name":"虚构研究社", "url":url,
        "items":[{"company":"虚构研究社","title":"产品运营","city":"示例市","source":url,
            "jd":"工作职责：负责用户反馈分析和产品迭代。任职要求：本科及以上，专业不限，经验不限，必须熟练使用 Python 编程。"}]
    })
}

fn assert_public_list(value: &Value) {
    match value {
        Value::Object(map) => {
            for (key, child) in map {
                assert!(!matches!(key.as_str(), "_proof" | "notice" | "edited_jd"));
                assert_public_list(child);
            }
        }
        Value::Array(items) => items.iter().for_each(assert_public_list),
        _ => {}
    }
}

const LISTING_JD: &str = "工作性质：全职\n学历：本科及以上\n工作经验：不限\n岗位职责：1.负责用户反馈。\n2.跟进产品迭代。\n任职要求：本科及以上，专业不限，经验不限。";

#[test]
fn direct_listing_preserves_multiline_requirements_without_an_announcement() -> Res<()> {
    let dir = tempfile::tempdir().unwrap();
    let host = Host::open(dir.path())?;
    handle(&host, json!({"op":"search_status"}))?;
    let mut source =
        Source::make(&json!({"name":"隔离科技","url":"https://fixture.zhiye.com/campus/jobs"}))?;
    source.reset();
    let out = Output {
        authoritative: true,
        page: crate::contracts::source_v1::Page {
            offset: 0,
            total: 1,
            missing: 0,
            scope: "校招".into(),
            jobs: vec![
                json!({"company":"隔离科技","title":"产品运营","batch":"校招","city":"示例市",
                "source":"https://fixture.zhiye.com/campus/detail?jobAdId=10001",
                "external_id":"10001","jd":LISTING_JD}),
            ],
        },
        next: String::new(),
        discovered: vec![],
    };
    let rules = host.access()?.vault.state.rules.clone();
    host.access()?
        .vault
        .records(|tx| commit_with_rules(tx, source, out, false, 1, &rules))?;
    let page = handle(&host, json!({"op":"search_results"}))?;
    assert_eq!(page["total"], 1);
    let row = &page["items"][0];
    assert_eq!(row["jd"], LISTING_JD);
    assert_eq!(row["quality"]["fields"]["duties"], "extracted");
    assert_eq!(row["quality"]["fields"]["requirements"], "extracted");
    assert_ne!(row["quality"]["state"], "recommended");
    assert!(host.access()?.vault.state.jobs.is_empty());
    Ok(())
}

#[test]
fn notice_preview_locates_both_duties_after_metadata_and_numbered_lines() -> Res<()> {
    let dir = tempfile::tempdir().unwrap();
    let host = Host::open(dir.path())?;
    let req = notice();
    let report = handle(
        &host,
        json!({"op":"search_notice_evidence","company":req["name"],"url":req["url"],
        "text":format!("岗位名称：产品运营\n{LISTING_JD}")}),
    )?;
    assert_eq!(report["rows"].as_array().unwrap().len(), 1);
    let row = &report["rows"][0];
    assert_eq!(row["fields"]["duties"], "extracted", "{}", row["reasons"]);
    assert_eq!(row["fields"]["requirements"], "extracted");
    assert!(row["evidence"].to_string().contains("负责用户反馈"));
    assert!(row["evidence"].to_string().contains("跟进产品迭代"));
    assert_eq!(handle(&host, json!({"op":"search_status"}))?["total"], 0);
    Ok(())
}

#[test]
fn active_rules_follow_the_same_observation_without_rewriting_it() -> Res<()> {
    let dir = tempfile::tempdir().unwrap();
    let host = Host::open(dir.path())?;
    assert_eq!(handle(&host, notice())?["added"], 1);
    let list = |filter| handle(&host, json!({"op":"search_results","filter":filter}));
    let before = list("hard")?;
    let first = &before["items"][0];
    assert_eq!(before["total"], 1);
    assert_eq!(first["quality"]["state"], "ineligible");
    assert_eq!(first["quality"]["verifiedAt"], "");
    assert!(first["quality"]["evidence"].as_array().unwrap().iter().any(
        |e| e["status"] == "hard" && e["quote"].as_str().is_some_and(|q| q.contains("Python"))
    ));
    host.edit(|s, _| s.apply(json!({"op":"rules","rules":{"no_code":false}})))?;
    assert_eq!(list("hard")?["total"], 0);
    let after = list("")?;
    let second = &after["items"][0];
    assert_ne!(
        first["quality"]["profileVersion"],
        second["quality"]["profileVersion"]
    );
    assert_eq!(first["version"], second["version"]);
    assert_eq!(first["id"], second["id"]);
    assert_ne!(second["quality"]["state"], "recommended");
    assert!(host.access()?.vault.state.jobs.is_empty());
    Ok(())
}

#[test]
fn shared_rules_block_a_closed_major_list_even_with_a_high_score() -> Res<()> {
    let mut s = Workspace::default();
    s.rules.major = "环境工程".into();
    let jd = "工作职责：跟进用户反馈，负责产品迭代。任职要求：仅招金融学、经济学、统计学专业，本科及以上，经验不限。";
    let id = s.add_job(Job {
        company: "虚构研究社".into(),
        title: "产品运营".into(),
        jd: jd.into(),
        source: "https://example.org/jobs/1".into(),
        ..Default::default()
    })?;
    assert_eq!(screen("产品运营", jd, &s.rules).level, "exclude");
    assert_eq!(s.job(&id)?.check.level, "exclude");
    let learned = crate::learning::overview(&s);
    assert_eq!(learned["rows"][&id]["quality"]["state"], "ineligible");
    assert_eq!(learned["rows"][&id]["bucket"], "excluded");
    assert!(!learned["mix"].as_array().unwrap().contains(&json!(id)));
    Ok(())
}

#[test]
fn unnumbered_duty_and_stale_preview_keep_same_job_programming_gate() -> Res<()> {
    // Same input for both previews, with and without numbering on line two.
    let truncated = "工作性质：全职\n学历：本科\n工作经验：不限\n岗位职责：1、负责产品迭代。";
    let restriction = "本科及以上，专业不限，必须熟练使用 Python 编程。";
    for (continuation, requirements) in [
        ("2、跟踪用户反馈。", restriction),
        ("跟踪用户反馈。", restriction),
        (
            "跟踪用户反馈。",
            "1、本科及以上，专业不限。\n2、必须熟练使用 Python 编程；技能：熟练使用办公软件。",
        ),
    ] {
        for stale in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let host = Host::open(dir.path())?;
            let mut req = notice();
            let text = format!(
                "岗位名称：产品运营\n{truncated}\n{continuation}\n任职要求：{requirements}"
            );
            let report = handle(
                &host,
                json!({"op":"search_notice_evidence","url":req["url"],
                "company":req["name"],"text":text}),
            )?;
            assert_eq!(report["rows"].as_array().unwrap().len(), 1);
            let preview = get(&report["rows"][0], "jd")?;
            assert!(preview.contains("Python") && preview.contains("跟踪用户反馈"));
            req["confirmed"] = json!(true);
            req["notice"] = json!({"text":text});
            req["items"][0]["batch"] = json!("校园招聘");
            let draft = if stale { truncated } else { preview };
            req["items"][0]["jd"] = json!(draft);
            let mut forged = req.clone();
            forged["items"][0]["edited_jd"] = json!("伪造其他编辑稿");
            assert!(handle(&host, forged).is_err());
            assert_eq!(handle(&host, json!({"op":"search_status"}))?["total"], 0);
            assert_eq!(handle(&host, req)?["added"], 1);
            drop(host);
            let host = Host::open(dir.path())?;
            let page = handle(&host, json!({"op":"search_results","filter":"hard"}))?;
            assert_eq!(page["total"], 1, "{continuation} stale={stale}");
            assert_public_list(&page);
            let item = &page["items"][0];
            let id = get(item, "id")?;
            let history = handle(&host, json!({"op":"search_history","id":id}))?;
            let stored = &history["sources"][0]["notice"];
            assert_eq!(stored["jd"], preview);
            assert_eq!(stored["edited_jd"], draft);
            if stale {
                assert!(get(item, "jd")?.starts_with(truncated));
                assert!(get(item, "jd")?.contains("所选岗位原文补充"));
                assert!(!get(stored, "edited_jd")?.contains("Python"));
            } else {
                assert_eq!(item["jd"], draft);
            }
            assert!(get(item, "jd")?.contains("Python"));
            if requirements.contains("办公软件") {
                assert!(preview.contains("办公软件"));
                assert!(get(item, "jd")?.contains("办公软件"));
            }
            assert_eq!(item["screening"]["level"], "hard");
            assert_eq!(item["quality"]["eligibility"], "exclude");
            assert_eq!(item["quality"]["state"], "ineligible");
            assert!(item["quality"]["evidence"]
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e["status"] == "hard"
                    && e["quote"].as_str().is_some_and(|s| s.contains("Python"))));
            assert!(host.access()?.vault.state.jobs.is_empty());
            assert_eq!(
                handle(
                    &host,
                    json!({"op":"search_import","ids":[id],
                "versions":{(id):item["version"]},"consent":true})
                )?["added"],
                1
            );
            let state = host.snapshot()?;
            let job = &state["jobs"][0];
            assert_eq!(job["check"]["level"], "exclude");
            assert_eq!(
                state["learned"]["rows"][get(job, "id")?]["quality"]["eligibility"],
                "exclude"
            );
            assert_eq!(job["approval"], "");
            assert_eq!(job["doc"], "");
        }
    }
    Ok(())
}

#[test]
fn same_notice_work_minima_reach_both_screenings_without_exposing_the_draft() -> Res<()> {
    let dir = tempfile::tempdir().unwrap();
    let host = Host::open(dir.path())?;
    let mut req = notice();
    let jd = concat!(
        "工作性质：全职\n学历：大专\n工作经验：3年\n",
        "岗位职责：负责用户调研、产品迭代及用户反馈。\n",
        "指标管理：跟踪用户增长及反馈，推动产品优化。\n",
        "任职要求：本科及以上学历，专业不限。\n",
        "工作经验：有2年以上客服/电商/物流相关工作经验；具备用户回访或运营相关经验，希望长期发展。"
    );
    req["confirmed"] = json!(true);
    req["notice"] = json!({"text":format!("岗位名称：产品运营\n{jd}")});
    req["items"][0]["jd"] = json!(jd);
    assert_eq!(handle(&host, req)?["added"], 1);
    let list = |filter| handle(&host, json!({"op":"search_results","filter":filter}));
    let hard = list("hard")?;
    assert_eq!(hard["total"], 1);
    assert_public_list(&hard);
    let row = &hard["items"][0];
    assert_eq!(row["screening"]["level"], "hard");
    let q = &row["quality"];
    assert_eq!(q["fields"]["scope"], "conflict");
    assert_eq!(q["fields"]["experience"], "conflict");
    assert_eq!(q["eligibility"], "exclude");
    assert_eq!(q["state"], "ineligible");
    assert_eq!(
        q["evidence"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e["kind"] == "工作年限" && e["status"] == "hard")
            .count(),
        2
    );
    let history = handle(&host, json!({"op":"search_history","id":row["id"]}))?;
    let stored = &history["sources"][0]["notice"];
    assert_eq!(stored["jd"], jd);
    assert_eq!(stored["edited_jd"], jd);
    host.edit(|s, _| s.apply(json!({"op":"rules","rules":{"no_experience":false}})))?;
    assert_eq!(list("hard")?["total"], 0);
    let review = list("review")?;
    assert_public_list(&review);
    assert_eq!(review["items"][0]["id"], row["id"]);
    assert_eq!(review["items"][0]["quality"]["eligibility"], "review");
    assert!(host.access()?.vault.state.jobs.is_empty());
    Ok(())
}

#[test]
fn unmatched_or_ambiguous_drafts_never_become_notice_evidence() -> Res<()> {
    for title in ["产品运营", "另一岗位"] {
        let dir = tempfile::tempdir().unwrap();
        let host = Host::open(dir.path())?;
        let mut req = notice();
        req["notice"] = json!({"text":"统一要求：本科及以上\n具体岗位见附件",
            "attachments":[{"kind":"tsv","text":"岗位编号\t岗位名称\t岗位职责\t专业要求\n101\t产品运营\t第一行独有信息\t专业不限\n102\t产品运营\t第二行独有信息\t仅限金融学"}]});
        req["confirmed"] = json!(true);
        req["items"][0]["title"] = json!(title);
        req["items"][0]["jd"] = json!("暂存编辑内容，尚未核对原文");
        assert_eq!(handle(&host, req)?["added"], 1);
        let page = handle(&host, json!({"op":"search_results"}))?;
        assert_public_list(&page);
        assert!(!page.to_string().contains("独有信息"));
        let item = &page["items"][0];
        assert_eq!(item["jd"], "暂存编辑内容，尚未核对原文");
        assert_eq!(item["quality"]["eligibility"], "review");
        let history = handle(&host, json!({"op":"search_history","id":item["id"]}))?;
        let stored = &history["sources"][0]["notice"];
        assert_eq!(stored["evidence"], json!([]));
        assert_eq!(stored["edited_jd"].as_str().unwrap_or_default(), "");
        assert_eq!(stored["jd"], "");
        assert!(!history.to_string().contains("独有信息"));
        assert!(host.access()?.vault.state.jobs.is_empty());
    }
    Ok(())
}

#[test]
fn missing_notice_attachment_never_qualifies_from_one_visible_clause() -> Res<()> {
    let dir = tempfile::tempdir().unwrap();
    let host = Host::open(dir.path())?;
    let mut req = notice();
    let jd = "学历：本科\n工作经验：不限\n岗位职责：负责用户反馈和产品迭代。";
    req["confirmed"] = json!(true);
    req["notice"] = json!({"text":format!("岗位名称：产品运营\n{jd}"),"attachment_required":true});
    req["items"][0]["jd"] = json!(jd);
    assert_eq!(handle(&host, req)?["added"], 1);
    let page = handle(&host, json!({"op":"search_results"}))?;
    let item = &page["items"][0];
    assert_eq!(item["quality"]["eligibility"], "review");
    assert_ne!(item["quality"]["state"], "recommended");
    assert_eq!(item["quality"]["qualificationComplete"], false);
    assert!(host.access()?.vault.state.jobs.is_empty());
    Ok(())
}

#[test]
fn old_analysis_and_state_share_official_experience_gates() -> Res<()> {
    let mut s = Workspace::default();
    s.rules.no_experience = true;
    let id = s.add_job(Job {
        company: "示例机构".into(),
        title: "产品运营".into(),
        jd: "岗位职责：负责用户反馈和产品上线。任职要求：本科及以上，专业不限。".into(),
        notes: "官网经验要求：两年以上工作经验".into(),
        ..Default::default()
    })?;
    let check = &s.job(&id)?.check;
    assert_eq!(check.level, "exclude");
    assert_eq!(
        crate::tailoring::analyze(&s, &id)?["hard"],
        json!(check.hard)
    );
    assert_eq!(
        crate::learning::overview(&s)["rows"][&id]["quality"]["state"],
        "ineligible"
    );
    Ok(())
}

#[test]
fn unreadable_optional_index_keeps_history_visible_but_disables_rotation() -> Res<()> {
    let dir = tempfile::tempdir().unwrap();
    let host = Host::open(dir.path())?;
    handle(&host, json!({"op":"search_status"}))?;
    let id = host.edit(|s, _| {
        s.add_job(Job {
            company: "隔离科技".into(),
            title: "产品运营".into(),
            jd: LISTING_JD.into(),
            ..Default::default()
        })
    })?;
    // Shadow only the temporary test connection's catalog.
    host.access()?.vault.records(|tx| {
        tx.db
            .execute_batch("CREATE TEMP TABLE jobs_public_v1(unavailable TEXT)")
            .map_err(sql)
    })?;
    let snapshot = host.snapshot()?;
    assert_eq!(snapshot["jobs"][0]["id"], id);
    assert!(snapshot["learned"]["error"].is_string());
    assert_eq!(snapshot["learned"]["mix"], json!([]));
    assert!(handle(&host, json!({"op":"learn_rotate"})).is_err());
    Ok(())
}

#[test]
fn preview_and_unconfirmed_attachment_cannot_persist() -> Res<()> {
    let dir = tempfile::tempdir().unwrap();
    let host = Host::open(dir.path())?;
    let mut req = notice();
    let text = "统一要求：本科及以上\n具体岗位见附件";
    let attachments = json!([{"kind":"tsv","text":"岗位名称\t岗位职责\t专业要求\n产品运营\t跟踪用户反馈\t专业不限"}]);
    let summary = handle(
        &host,
        json!({"op":"search_notice_evidence","text":text,
        "url":req["url"],"company":req["name"],"attachments":attachments}),
    )?;
    assert!(summary["rows"].is_array());
    req["notice"] = json!({"text":text,"attachments":attachments});
    req["confirmed"] = json!(false);
    assert!(handle(&host, req).is_err());
    assert_eq!(handle(&host, json!({"op":"search_status"}))?["total"], 0);
    Ok(())
}

#[test]
fn only_selected_attachment_row_and_common_requirements_survive_reopen() -> Res<()> {
    let dir = tempfile::tempdir().unwrap();
    let host = Host::open(dir.path())?;
    let mut req = notice();
    let table = "岗位编号\t岗位名称\t岗位职责\t专业要求\n101\t产品运营\t整理用户反馈并跟踪验收\t专业不限\n102\t产品运营\t不得存入的其他岗位\t仅限统计学";
    req["notice"] = json!({
        "text":"统一要求：硕士及以上\n具体岗位见附件",
        "attachments":[{"kind":"tsv","text":table,"url":"https://example.org/files/jobs.tsv"}]
    });
    req["confirmed"] = json!(true);
    req["items"][0]["code"] = json!("101");
    req["items"][0]["jd"] = json!("工作职责：整理用户反馈并跟踪验收。任职要求：专业不限。");
    let mut forged = req.clone();
    forged["notice"]["complete"] = json!(true);
    assert!(handle(&host, forged).is_err());
    assert_eq!(handle(&host, req)?["added"], 1);
    drop(host);
    let host = Host::open(dir.path())?;
    assert!(host.access()?.vault.state.jobs.is_empty());
    let page = handle(&host, json!({"op":"search_results"}))?;
    assert_eq!(page["total"], 1);
    assert_public_list(&page);
    assert!(!page.to_string().contains("不得存入的其他岗位"));
    let row = &page["items"][0];
    assert_eq!(row["quality"]["state"], "ineligible", "{row}");
    let id = get(row, "id")?;
    let history = handle(&host, json!({"op":"search_history","id":id}))?;
    let evidence = &history["sources"][0]["notice"];
    assert_eq!(evidence["code"], "101");
    assert!(evidence["common_requirements"]
        .as_str()
        .unwrap()
        .contains("硕士"));
    assert!(evidence["evidence"]
        .as_array()
        .unwrap()
        .iter()
        .any(|e| e["row"] == 2 && e["source"] == "https://example.org/files/jobs.tsv"));
    assert!(!history.to_string().contains("不得存入的其他岗位"));
    let import =
        json!({"op":"search_import","ids":[id],"versions":{(id):row["version"]},"consent":true});
    assert_eq!(handle(&host, import)?["added"], 1);
    let state = host.snapshot()?;
    let j = &state["jobs"][0];
    assert_eq!(j["check"]["level"], "exclude");
    assert_eq!(
        state["learned"]["rows"][get(j, "id")?]["quality"]["state"],
        "ineligible"
    );
    assert_eq!(j["approval"], "");
    assert_eq!(j["doc"], "");
    assert_eq!(j["confirmed"], "");
    Ok(())
}

#[test]
fn a_job_decision_is_not_shared_by_other_vacancies_on_the_same_notice() -> Res<()> {
    let dir = tempfile::tempdir().unwrap();
    let host = Host::open(dir.path())?;
    let mut req = notice();
    req["items"][0]["jd"] =
        json!("负责分析用户反馈，推进产品迭代。本科及以上，专业不限，接受应届生。");
    let mut sibling = req["items"][0].clone();
    sibling["title"] = json!("内容运营");
    req["items"].as_array_mut().unwrap().push(sibling);
    assert_eq!(handle(&host, req)?["added"], 2);
    let page = handle(&host, json!({"op":"search_results"}))?;
    let mut versions = json!({});
    let mut ids = Vec::new();
    for row in page["items"].as_array().unwrap() {
        let id = get(row, "id")?;
        versions[id] = row["version"].clone();
        ids.push(id);
    }
    assert_eq!(ids.len(), 2);
    let import = json!({"op":"search_import","ids":ids,"versions":versions,"consent":true});
    assert_eq!(handle(&host, import)?["added"], 2);
    let before = host.snapshot()?;
    let change = |action| {
        handle(
            &host,
            json!({"op":"search_decision","id":ids[0],"version":versions[ids[0]],"action":action}),
        )
    };
    change("dismiss")?;
    let after = host.snapshot()?;
    assert_eq!(before["jobs"], after["jobs"]);
    for j in after["jobs"].as_array().unwrap() {
        let row = &after["learned"]["rows"][get(j, "id")?];
        assert_eq!(
            row["quality"]["state"] == "exited",
            j["title"] == page["items"][0]["title"]
        );
    }
    change("restore")?;
    assert_eq!(host.snapshot()?["learned"], before["learned"]);
    Ok(())
}

#[test]
fn different_codes_disambiguate_same_title_through_import_edits_and_exits() -> Res<()> {
    let dir = tempfile::tempdir().unwrap();
    let host = Host::open(dir.path())?;
    let mut req = notice();
    req["notice"] = json!({"text":"统一要求：本科及以上\n具体岗位见附件",
        "attachments":[{"kind":"tsv","text":
          "岗位编号\t岗位名称\t岗位职责\t专业要求\n101\t产品运营\t跟踪用户反馈\t专业不限\n102\t产品运营\t跟踪用户反馈\t专业不限"}]});
    req["confirmed"] = json!(true);
    req["items"][0]["code"] = json!("101");
    req["items"][0]["jd"] = json!("工作职责：跟踪用户反馈。任职要求：专业不限。");
    let mut second = req["items"][0].clone();
    second["code"] = json!("102");
    req["items"].as_array_mut().unwrap().push(second);
    assert_eq!(handle(&host, req.clone())?["added"], 2);
    let list = || handle(&host, json!({"op":"search_results"}));
    let page = list()?;
    let mut versions = json!({});
    let mut ids = Vec::new();
    for row in page["items"].as_array().unwrap() {
        let id = get(row, "id")?;
        versions[id] = row["version"].clone();
        ids.push(id);
    }
    assert_eq!(ids.len(), 2);
    let import = json!({"op":"search_import","ids":ids,"versions":versions,"consent":true});
    assert_eq!(handle(&host, import.clone())?["added"], 2);
    assert_eq!(handle(&host, import)?["duplicate"], 2);
    let jobs = host.access()?.vault.state.jobs.clone();
    let first = jobs
        .iter()
        .find(|j| catalog::evidence::formal_code(j) == "101")
        .unwrap();
    let other = jobs
        .iter()
        .find(|j| catalog::evidence::formal_code(j) == "102")
        .unwrap();
    assert!(!first.duplicate(other));
    let mut legacy = first.clone();
    legacy.origin.clear();
    assert!(legacy.duplicate(other) && other.duplicate(&legacy));
    let mut forged = first.clone();
    forged.origin = forged.origin.replace("101", "103");
    assert!(handle(&host, json!({"op":"create","job":forged})).is_err());
    host.edit(|s, _| s.update_job(legacy))?;
    assert_eq!(
        host.access()?.vault.state.job(&first.id)?.origin,
        first.origin
    );
    let row = page["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["code"] == "101")
        .unwrap();
    let decision = |action| {
        handle(
            &host,
            json!({"op":"search_decision","id":row["id"],
        "version":row["version"],"action":action}),
        )
    };
    decision("dismiss")?;
    let snapshot = host.snapshot()?;
    assert_eq!(
        snapshot["learned"]["rows"][&first.id]["quality"]["state"],
        "exited"
    );
    assert_ne!(
        snapshot["learned"]["rows"][&other.id]["quality"]["state"],
        "exited"
    );
    decision("restore")?;
    host.edit(|s, _| {
        s.job_mut(&first.id)?.archived = true;
        Ok(())
    })?;
    let remaining = list()?;
    assert_eq!(remaining["total"], 1);
    assert_eq!(remaining["items"][0]["code"], "102");
    assert_ne!(remaining["items"][0]["quality"]["state"], "exited");
    assert!(handle(&host, req.clone()).is_err());
    req["items"].as_array_mut().unwrap().remove(0);
    assert_eq!(handle(&host, req)?["unchanged"], 1);
    Ok(())
}

#[test]
fn verified_alias_cannot_rearm_a_timed_source_after_restore() -> Res<()> {
    let dir = tempfile::tempdir().unwrap();
    let host = Host::open(dir.path())?;
    let initial = handle(&host, json!({"op":"search_status"}))?;
    assert_eq!(initial["sources"].as_array().unwrap().len(), 25);
    assert!(initial["coverage"]["entries"].is_number());
    let mut alias =
        Source::make(&json!({"name":"Tencent","url":"https://fixture.jobs.feishu.cn/campus/"}))?;
    alias.enabled = true;
    alias.verified = true;
    alias.last_success = now();
    host.access()?.vault.records(|tx| alias.save(tx))?;
    let phase = |name| {
        handle(
            &host,
            json!({"op":"search_lifecycle","name":"腾讯","phase":name}),
        )
    };
    phase("blocked")?;
    host.access()?.vault.records(|tx| {
        let index = lifecycle::Index::read(tx)?;
        assert!(index.blocked(&alias.name, &alias.url));
        assert!(!index.blocked("不同主体", "https://sibling.jobs.feishu.cn/campus/"));
        Ok(())
    })?;
    phase("active")?;
    let restored = handle(&host, json!({"op":"search_status"}))?;
    let row = restored["sources"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == alias.id)
        .unwrap();
    assert_eq!(row["enabled"], false);
    assert_eq!(restored["armed"], false);
    assert_eq!(restored["running"], false);
    Ok(())
}
