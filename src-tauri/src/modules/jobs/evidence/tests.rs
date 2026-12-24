use super::*;

fn sample() -> Value {
    json!({"company":"合成智能","title":"产品顾问","city":"上海","batch":"2027届",
           "source":"https://fixture.example.org/jobs/17","external_id":"17",
           "jd":"岗位职责：收集产品使用反馈。任职要求：本科，专业不限。","pay":"8-12K"})
}

const BASE: &str = "https://fixture.example.org/jobs";
fn page<'a>(source: &'a str, run: &'a str, items: &'a [Value]) -> ObservedPage<'a> {
    ObservedPage {
        source,
        run,
        items,
        base: BASE,
        coverage: Coverage::Observations,
    }
}
fn save(tx: &Records, source: &str, run: &str, item: &Value, level: Level) -> Res<Delta> {
    ingest(tx, page(source, run, std::slice::from_ref(item)), level)
}
fn fixture(test: impl FnOnce(&Records) -> Res<()>) {
    let temp = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(temp.path()).unwrap();
    vault
        .records(|tx| {
            catalog::init(tx)?;
            test(tx)
        })
        .unwrap();
    assert!(vault.state.jobs.is_empty());
    let db = std::fs::read(temp.path().join("desk.sqlite3")).unwrap();
    assert!(!String::from_utf8_lossy(&db).contains("合成智能"));
}

#[test]
fn native_id_is_scoped_and_multiple_sources_do_not_reopen_a_decision() {
    fixture(|tx| {
        let mut row = sample();
        save(tx, "board", "1", &row, Level::Detail)?;
        let before = lookup(tx, &row, BASE)?.unwrap();
        let id = get(&before, "id")?;
        catalog::decision(tx, &json!({"id":id,"version":1,"action":"reject"}))?;
        row["company"] = json!("合成　智能");
        row["source"] = json!("https://fixture.example.org/channel/17?utm_medium=daily");
        assert_eq!(save(tx, "daily", "2", &row, Level::Detail)?.duplicate, 1);
        let after = lookup(tx, &row, BASE)?.unwrap();
        assert_eq!(after["id"], id);
        assert_eq!(after["quality"]["sourceCount"], 2);
        assert_eq!(after["quality"]["state"], "exited");
        assert_eq!(after["version"], 1);
        assert!(catalog::daily_exits(tx)?.contains("https://fixture.example.org/channel/17"));
        assert_eq!(
            catalog::history(tx, id)?["sources"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        for (k, v) in [
            ("company", "合成智能上海分公司"),
            ("city", "北京"),
            ("batch", "2028届"),
            ("external_id", "18"),
        ] {
            let mut other = row.clone();
            other[k] = json!(v);
            assert_eq!(save(tx, "daily", k, &other, Level::Detail)?.added, 1, "{k}");
        }
        for tenant in ["red", "green"] {
            let base = format!("{BASE}?tenant={tenant}");
            let items = [row.clone()];
            let mut p = page("other", tenant, &items);
            p.base = &base;
            assert_eq!(ingest(tx, p, Level::Detail)?.added, 1);
        }
        assert_eq!(catalog::totals(tx)?.0, 7);
        Ok(())
    })
}

#[test]
fn official_closure_and_expiry_win_over_old_cards_even_at_import() {
    fixture(|tx| {
        let mut row = sample();
        save(tx, "official", "1", &row, Level::OfficialOpen)?;
        let before = lookup(tx, &row, BASE)?.unwrap();
        assert_eq!(before["quality"]["availability"], "open");
        assert_eq!(before["quality"]["complete"], true);
        let id = get(&before, "id")?;
        let cmd = json!({"ids":[id],"versions":{(id):1},"consent":true});
        save(tx, "official", "2", &row, Level::OfficialClosed)?;
        row["jd"] = json!("平台旧卡，详情待核");
        save(tx, "platform", "1", &row, Level::Platform)?;
        let next = lookup(tx, &row, BASE)?.unwrap();
        assert_eq!(next["quality"]["availability"], "closed");
        assert_eq!(next["importable"], false);
        assert_eq!(next["jd"], before["jd"]);
        assert!(catalog::check_import(tx, &cmd, &|_, _, _| false).is_err());
        row = sample();
        row["deadline"] = json!("2001-03-01 12:00:00");
        save(tx, "official", "3", &row, Level::OfficialOpen)?;
        save(tx, "platform", "2", &sample(), Level::Platform)?;
        assert_eq!(
            lookup(tx, &row, BASE)?.unwrap()["quality"]["state"],
            "expired"
        );
        assert_eq!(catalog::list(tx, &json!({"filter":"expired"}))?["total"], 1);
        Ok(())
    })
}

#[test]
fn failed_read_does_not_verify_a_saved_detail_or_invent_absent_fields() {
    fixture(|tx| {
        let mut row = sample();
        row["source_date"] = json!("2001-01-01");
        save(tx, "site", "1", &row, Level::Detail)?;
        let old = lookup(tx, &row, BASE)?.unwrap();
        let q = &old["quality"];
        assert_eq!(q["verifiedAt"], "");
        assert_eq!(q["availability"], "unknown");
        assert_eq!(q["needsRecheck"], true);
        assert_eq!(q["fields"]["major"], "unrestricted");
        assert_eq!(q["fields"]["language"], "not_stated");
        assert_eq!(q["fields"]["fixed"], "not_stated");
        let mut fail = row.clone();
        fail["jd"] = json!("详情读取失败");
        save(tx, "site", "2", &fail, Level::ReadFailed)?;
        let current = lookup(tx, &fail, BASE)?.unwrap();
        assert_eq!(current["version"], 1);
        assert_eq!(current["jd"], row["jd"]);
        assert_eq!(current["quality"]["firstSeen"], q["firstSeen"]);
        assert_eq!(current["quality"]["fields"]["requirements"], "read_failed");
        assert_eq!(current["quality"]["complete"], false);
        Ok(())
    })
}

#[test]
fn conflicting_sources_keep_individual_quotes_and_never_flap_versions() {
    fixture(|tx| {
        let row = sample();
        let mut other = row.clone();
        other["jd"] = json!("岗位职责：收集产品使用反馈。任职要求：仅限生物专业，本科。");
        save(tx, "a", "1", &row, Level::Detail)?;
        save(tx, "b", "1", &other, Level::Detail)?;
        let first = lookup(tx, &row, BASE)?.unwrap();
        assert_eq!(first["conflict"], true);
        assert_eq!(first["quality"]["fields"]["major"], "conflict");
        assert_eq!(first["quality"]["complete"], false);
        save(tx, "a", "2", &row, Level::Detail)?;
        save(tx, "b", "2", &other, Level::Detail)?;
        let second = lookup(tx, &row, BASE)?.unwrap();
        assert_eq!(second["version"], first["version"]);
        let history = catalog::history(tx, get(&first, "id")?)?;
        assert!(history["sources"].to_string().contains("仅限生物专业"));
        assert!(history["sources"].to_string().contains("专业不限"));
        Ok(())
    })
}

#[test]
fn notice_codes_separate_identical_titles_and_keep_original_positions() {
    fixture(|tx| {
        let mut job = sample();
        job.as_object_mut().unwrap().remove("external_id");
        job["source"] = json!(BASE);
        let rows = [job.clone(), job.clone()];
        let mut proofs=["101","102"].map(|code|json!({
            "source":BASE, "code":code,"company":"合成智能","title":"产品顾问","jd":"原始单行要求",
            "common_requirements":"公共条件：须为本科毕业生","complete":true,"version":"doc1",
            "fields":{"major":"unrestricted"},"evidence":[{"field":"major","text":"专业不限",
                "source":"https://fixture.example.org/table.tsv","sheet":"A","row":3,"row_end":3,
                "column":4,"attachment":1,"scope":"row","version":"table1"}]
        }));
        let delta = ingest_notice(tx, page("notice", "1", &rows), &proofs)?;
        assert_eq!(delta.added, 2);
        let mut keyed = job.clone();
        keyed["code"] = json!("101");
        let first = lookup(tx, &keyed, BASE)?.unwrap();
        let id = get(&first, "id")?;
        let source = &catalog::history(tx, id)?["sources"][0];
        assert_eq!(source["notice"]["jd"], "原始单行要求");
        assert_eq!(source["jd"], job["jd"]);
        assert_eq!(source["notice"]["evidence"][0]["row_end"], 3);
        assert_eq!(source["notice"]["evidence"][0]["scope"], "row");
        let request = json!({"ids":[id],"versions":{(id):1},"consent":true});
        let selected = catalog::selected(tx, &request, &|_, _, _| false)?;
        assert!(selected[0].jd.contains("公共条件：须为本科毕业生"));
        assert!(!selected[0].jd.contains("原始单行要求"));
        proofs[0]["common_requirements"] = json!("公共条件：须为硕士毕业生");
        assert_eq!(
            ingest_notice(tx, page("notice", "2", &rows), &proofs)?.changed,
            1
        );
        assert!(catalog::selected(tx, &request, &|_, _, _| false).is_err());
        assert_eq!(catalog::history(tx, id)?["items"][1]["version"], 1);
        Ok(())
    })
}

#[test]
fn legacy_evidence_and_new_daily_url_address_the_same_decision() {
    fixture(|tx| {
        let base = "https://careers.tencent.com/search.html";
        let mut item = sample();
        item["source"] = json!("https://careers.tencent.com/jobdesc.html?postId=17");
        let id = identity(&item, base)?;
        let old = tx.seal(&key(&id, 1), &item)?;
        let at = "2025-01-01 01:02:03";
        tx.db
            .execute(
                "INSERT INTO jobs_history_v1 VALUES(?1,1,?2,?3)",
                params![id, old, at],
            )
            .map_err(sql)?;
        tx.db
            .execute(
                "INSERT INTO jobs_public_v1 VALUES(?1,1,'old','new',0,?2,?3)",
                params![id, at, old],
            )
            .map_err(sql)?;
        tx.db
            .execute(
                "INSERT INTO jobs_evidence_v1 VALUES('site',?1,'a',0,?2)",
                params![id, tx.seal(&format!("evidence:site:{id}"), &item)?],
            )
            .map_err(sql)?;
        catalog::decision(tx, &json!({"id":id,"version":1,"action":"dismiss"}))?;
        item.as_object_mut().unwrap().remove("external_id");
        item["source"] = json!("https://careers.tencent.com/jobdesc.html?utm_source=abc&postId=17");
        let items = [item.clone()];
        let mut p = page("daily", "next", &items);
        p.base = base;
        assert_eq!(ingest(tx, p, Level::Detail)?.duplicate, 1);
        let result = lookup(tx, &item, base)?.unwrap();
        assert_eq!(result["decision"], "dismiss");
        assert_eq!(result["quality"]["sourceCount"], 2);
        assert_eq!(result["quality"]["firstSeen"], at);
        assert_eq!(result["quality"]["verifiedAt"], "");
        Ok(())
    })
}

#[test]
fn partial_scans_do_not_count_and_failed_cards_cannot_keep_a_job_alive() {
    fixture(|tx| {
        let row = sample();
        save(tx, "site", "initial", &row, Level::Listing)?;
        save(tx, "daily", "1", &row, Level::Detail)?;
        let complete = |run| {
            let mut p = page("site", run, &[]);
            p.coverage = Coverage::CompleteListing;
            ingest(tx, p, Level::Listing)
        };
        complete("2")?;
        ingest(tx, page("site", "partial", &[]), Level::Listing)?;
        assert_eq!(catalog::totals(tx)?.2, 0);
        complete("3")?;
        assert_eq!(catalog::totals(tx)?.2, 0);
        save(tx, "daily", "4", &row, Level::ReadFailed)?;
        assert_eq!(catalog::totals(tx)?.2, 0);
        complete("5")?;
        assert_eq!(catalog::totals(tx)?.2, 1);
        save(tx, "daily", "6", &row, Level::Detail)?;
        assert_eq!(catalog::totals(tx)?.2, 0);
        Ok(())
    })
}

#[test]
fn forged_trust_or_mismatched_native_id_rolls_back_the_page() {
    let dir = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(dir.path()).unwrap();
    vault.records(catalog::init).unwrap();
    for field in ["_proof", "verifiedAt", "level", "complete", "approval"] {
        let mut bad = sample();
        bad[field] = json!("official_open");
        assert!(vault
            .records(|tx| ingest(tx, page("site", "1", &[sample(), bad]), Level::Detail))
            .is_err());
        assert_eq!(vault.records(catalog::totals).unwrap().0, 0);
    }
    let mut bad = sample();
    bad["source"] = json!("https://careers.tencent.com/jobdesc.html?postId=42");
    assert!(vault
        .records(|tx| {
            let items = [bad];
            let mut p = page("site", "wrong", &items);
            p.base = "https://careers.tencent.com/search.html";
            ingest(tx, p, Level::Detail)
        })
        .is_err());
    assert_eq!(vault.records(catalog::totals).unwrap().0, 0);
}

#[test]
fn ambiguous_text_is_a_group_not_an_identity_or_a_verification() {
    fixture(|tx| {
        let mut one = sample();
        one.as_object_mut().unwrap().remove("external_id");
        let mut two = one.clone();
        two["source"] = json!("https://fixture.example.org/jobs/18");
        save(tx, "links", "1", &one, Level::Platform)?;
        save(tx, "links", "2", &two, Level::Platform)?;
        let a = lookup(tx, &one, BASE)?.unwrap();
        let b = lookup(tx, &two, BASE)?.unwrap();
        assert_ne!(a["id"], b["id"]);
        assert_ne!(a["quality"]["duplicateGroup"], "");
        assert_eq!(
            a["quality"]["duplicateGroup"],
            b["quality"]["duplicateGroup"]
        );
        assert_eq!(a["quality"]["state"], "lead");
        assert_eq!(a["quality"]["verifiedAt"], "");
        let q = assess(
            &json!({"_proof":{"level":"official_open"},"verifiedAt":"2026-12-01","jd":"仅有标题，专业未披露"}),
        );
        assert_eq!(q["availability"], "unknown");
        assert_eq!(q["fields"]["major"], "not_stated");
        Ok(())
    })
}

#[test]
fn only_same_notice_with_two_actual_codes_can_override_formal_fallback() {
    let formal = |code: &str, url: &str| Job {
        origin: formal_origin(&json!({"_proof":{"notice":{"code":code}}})),
        source: url.to_owned(),
        ..Default::default()
    };
    let a = formal("101", BASE);
    let b = formal("102", &format!("{BASE}/?utm_source=x"));
    assert!(distinct_notice_rows(&a, &b));
    assert!(!distinct_notice_rows(&a, &formal("", BASE)));
    assert!(!distinct_notice_rows(
        &a,
        &formal("102", "https://another.example.org/jobs")
    ));
    assert!(!distinct_notice_rows(&a, &a));
}

#[test]
fn quality_does_not_upgrade_a_new_version_on_an_old_check() {
    fixture(|tx| {
        let mut row = sample();
        save(tx, "board", "1", &row, Level::OfficialOpen)?;
        let verified = lookup(tx, &row, BASE)?.unwrap();
        row["jd"] = json!("岗位职责：负责项目交付。任职要求：仅限计算机专业。");
        save(tx, "board", "2", &row, Level::Listing)?;
        let after = lookup(tx, &row, BASE)?.unwrap();
        assert_eq!(
            after["quality"]["verifiedAt"],
            verified["quality"]["verifiedAt"]
        );
        assert_eq!(after["quality"]["availability"], "unknown");
        assert_eq!(after["quality"]["complete"], false);
        Ok(())
    })
}

#[test]
fn previous_simple_notice_is_not_reopened_by_evidence_metadata_alone() {
    fixture(|tx| {
        let mut row = sample();
        row.as_object_mut().unwrap().remove("external_id");
        row["source"] = json!(BASE);
        save(tx, "notice", "1", &row, Level::Listing)?;
        let prev = lookup(tx, &row, BASE)?.unwrap();
        catalog::decision(tx, &json!({"id":prev["id"],"version":1,"action":"reject"}))?;
        let proof = json!({"source":BASE,"jd":row["jd"],"complete":true,"version":"snapshot-2"});
        let d = ingest_notice(
            tx,
            page("notice", "2", std::slice::from_ref(&row)),
            &[proof],
        )?;
        assert_eq!(d.duplicate, 1);
        assert_eq!(lookup(tx, &row, BASE)?.unwrap()["decision"], "reject");
        Ok(())
    })
}

#[test]
fn same_title_different_codes_survive_formal_save_without_changing_the_title() {
    let dir = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(dir.path()).unwrap();
    let request = vault
        .records(|tx| {
            catalog::init(tx)?;
            let mut item = sample();
            item.as_object_mut().unwrap().remove("external_id");
            item["source"] = json!(BASE);
            let jobs = [item.clone(), item];
            let proofs =
                ["A1", "A2"].map(|code| json!({"code":code,"complete":true,"source":BASE}));
            ingest_notice(tx, page("notice", "one", &jobs), &proofs)?;
            let results = catalog::list(tx, &json!({}))?;
            let mut ids = Vec::new();
            let mut versions = json!({});
            for job in results["items"].as_array().unwrap() {
                let id = get(job, "id")?;
                ids.push(id);
                versions[id] = job["version"].clone();
            }
            Ok(json!({"ids":ids,"versions":versions,"consent":true}))
        })
        .unwrap();
    assert_eq!(catalog::import(&mut vault, &request).unwrap()["added"], 2);
    assert_eq!(
        catalog::import(&mut vault, &request).unwrap()["duplicate"],
        2
    );
    for job in &vault.state.jobs {
        assert_eq!(job.title, "产品顾问");
        assert!(matches!(formal_code(job), "A1" | "A2"));
        assert!(job.confirmed.is_empty() && job.approval.is_empty());
    }
}

#[test]
fn pending_details_are_findable_and_missing_is_not_unrestricted() {
    fixture(|tx| {
        let mut job = sample();
        job["jd"] =
            json!("岗位职责：负责技术产品演示，提升专业能力。任职要求：学历不限，工作经验未披露。");
        save(tx, "manual", "one", &job, Level::Platform)?;
        let incomplete = catalog::list(tx, &json!({"filter":"incomplete"}))?;
        assert_eq!(incomplete["total"], 1);
        let fields = &incomplete["items"][0]["quality"]["fields"];
        assert_eq!(fields["education"], "unrestricted");
        assert_eq!(fields["experience"], "not_stated");
        assert_eq!(fields["major"], "not_stated");
        Ok(())
    })
}

#[test]
fn removed_primary_does_not_freeze_a_surviving_sources_updates() {
    fixture(|tx| {
        let mut row = sample();
        save(tx, "board", "a", &row, Level::Detail)?;
        save(tx, "daily", "a", &row, Level::Detail)?;
        tx.db
            .execute("DELETE FROM jobs_evidence_v1 WHERE source='board'", [])
            .map_err(sql)?;
        row["jd"] = json!("工作内容：负责更新产品文档。任职要求：相关专业本科。");
        assert_eq!(save(tx, "daily", "b", &row, Level::Detail)?.changed, 1);
        let saved = lookup(tx, &row, BASE)?.unwrap();
        assert_eq!(saved["jd"], row["jd"]);
        assert_eq!(saved["quality"]["sourceCount"], 1);
        Ok(())
    })
}

#[test]
fn attributed_experience_notice_survives_both_internal_checks_only() {
    fixture(|tx| {
        let first = "3 年";
        let second =
            "有2年以上客服/电商/物流相关工作经验；具备用户回访或运营相关经验，希望长期发展";
        let jd=format!("工作经验：{first}\n岗位职责：跟进用户反馈，优化产品体验。\n任职要求：本科，专业不限。\n工作经验：{second}");
        let item = json!({"company":"合成智能","title":"产品运营","source":BASE,"jd":jd});
        let fact = |row, text: &str| {
            json!({"field":"experience","scope":"job","status":"extracted",
            "row":row,"text":text,"source":BASE,"version":"synthetic-origin"})
        };
        let notice = json!({"company":item["company"],"title":item["title"],"source":BASE,
            "jd":jd,"edited_jd":jd,"fields":{"experience":"conflict","scope":"conflict"},
            "complete":false,"reasons":["未识别栏目，需核对原文适用范围","同一字段出现多次，需核对原文"],
            "evidence":[fact(3,first),fact(6,second),{"field":"other","scope":"job","row":4,"text":"办公地址：甲地"}]});
        ingest_notice(
            tx,
            page("notice", "one", std::slice::from_ref(&item)),
            &[notice],
        )?;
        let mut workspace = Workspace::default();
        workspace.rules.no_experience = true;
        let query = json!({"notice":{"jd":"伪造正文"},"_proof":{"notice":{"title":"其他岗位"}}});
        let mut result = catalog::list_with_rules(tx, &query, &|_, _, _| false, &workspace.rules)?;
        let row = &mut result["items"][0];
        assert!(row.get("_proof").is_none());
        assert_eq!(row["notice"]["jd"], jd);
        assert_eq!(row["screening"]["level"], "hard");
        crate::modules::jobs::quality::catalog(row, &workspace);
        assert_eq!(row["quality"]["eligibility"], "exclude");
        for public in [
            row.clone(),
            catalog::list(tx, &json!({}))?["items"][0].clone(),
            lookup(tx, &item, BASE)?.unwrap(),
        ] {
            assert!(public.get("_proof").is_none() && public.get("notice").is_none());
            assert!(public["quality"].get("notice").is_none());
            assert!(!public.to_string().contains("edited_jd"));
        }
        assert!(catalog::history(tx, get(row, "id")?)?["sources"][0]["notice"]["edited_jd"] == jd);
        // A second source must not receive the single-notice exception.
        save(tx, "second", "two", &item, Level::Listing)?;
        let multiple = catalog::list_with_rules(tx, &query, &|_, _, _| false, &workspace.rules)?;
        let row = &multiple["items"][0];
        assert_eq!(row["quality"]["sourceCount"], 2);
        assert!(row.get("_proof").is_none() && row.get("notice").is_none());
        Ok(())
    })
}
