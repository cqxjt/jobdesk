use super::*;

fn sample(n: usize, jd: &str) -> Value {
    json!({"company":"样例智能","title":"售前顾问","city":"杭州","jd":jd,
        "source":format!("https://example.org/jobs/{n}"), "batch":"校招","pay":"面议"})
}
fn collect(tx: &Records, run: &str, items: &[Value]) -> Res<Delta> {
    ingest(
        tx,
        ObservedPage {
            source: "fixture",
            base: "https://example.org/jobs",
            run,
            items,
            coverage: Coverage::Observations,
        },
    )
}
fn request(item: &Value) -> Value {
    let id = item["id"].as_str().unwrap();
    json!({"ids":[id],"versions":{(id):item["version"]},"consent":true})
}

fn notice(tx: &Records, run: &str, item: &Value) -> Res<Delta> {
    ingest(
        tx,
        ObservedPage {
            source: "notice",
            base: get(item, "source")?,
            run,
            items: std::slice::from_ref(item),
            coverage: Coverage::Observations,
        },
    )
}

#[test]
fn rejected_notice_survives_reordered_query_slash_and_company_spacing() {
    let dir = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(dir.path()).unwrap();
    vault
        .records(|tx| {
            init(tx)?;
            let mut item = sample(1, "售前技术支持，接受应届");
            item["source"] = json!("https://example.org/jobs?tenant=t1&id=4&utm_source=A");
            assert_eq!(notice(tx, "first", &item)?.added, 1);
            let initial = list(tx, &json!({}))?["items"][0].clone();
            let id = get(&initial, "id")?;
            decision(tx, &json!({"id":id, "version":1, "action":"reject"}))?;
            for (run, link, name) in [
                (
                    "order",
                    "https://example.org/jobs?id=4&tenant=t1",
                    "样例智能",
                ),
                (
                    "slash",
                    "https://example.org/jobs/?id=4&tenant=t1",
                    "样例智能",
                ),
                (
                    "space",
                    "https://example.org/jobs/?id=4&tenant=t1",
                    "样例　智能",
                ),
            ] {
                item["source"] = json!(link);
                item["company"] = json!(name);
                assert_eq!(notice(tx, run, &item)?.duplicate, 1);
                assert_eq!(list(tx, &json!({}))?["total"], 0);
                let hidden = list(tx, &json!({"filter":"rejected"}))?;
                assert_eq!(hidden["total"], 1);
                assert_eq!(hidden["items"][0]["id"], id);
                assert_eq!(hidden["items"][0]["version"], 1);
                assert_eq!(history(tx, id)?["items"].as_array().unwrap().len(), 1);
            }
            for (field, value) in [
                ("source", "https://example.org/jobs?id=5&tenant=t1"),
                ("source", "https://example.org/jobs?id=4&tenant=t2"),
                ("city", "厦门"),
                ("batch", "社招"),
                ("title", "产品运营"),
                ("external_id", "native-one"),
                ("external_id", "native-two"),
            ] {
                let mut different = item.clone();
                different[field] = json!(value);
                assert_eq!(notice(tx, value, &different)?.added, 1, "{field} {value}");
            }
            item["jd"] = json!("岗位职责改为项目交付");
            assert_eq!(notice(tx, "revision", &item)?.changed, 1);
            assert_eq!(history(tx, id)?["items"][0]["version"], 2);
            Ok(())
        })
        .unwrap();
}

#[test]
fn legacy_notice_id_survives_upgrade_and_source_removal() {
    let dir = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(dir.path()).unwrap();
    vault
        .records(|tx| {
            init(tx)?;
            let mut item = sample(1, "售前技术支持，接受应届");
            item["source"] = json!("https://example.org/jobs/?tenant=t1&id=4");
            item["company"] = json!("样例 智能");
            // Exact 0.6.0 ID, including JSON quotes around city and batch.
            let id = hash(
                r#"https://example.org/jobs/?tenant=t1&id=4|样例 智能|售前顾问|"杭州"|"校招""#
                    .as_bytes(),
            );
            let sealed = tx.seal(&key(&id, 1), &item)?;
            tx.db
                .execute(
                    "INSERT INTO jobs_history_v1 VALUES(?1,1,?2,?3)",
                    params![id, sealed, now()],
                )
                .map_err(sql)?;
            tx.db
                .execute(
                    "INSERT INTO jobs_public_v1 VALUES(?1,1,?2,'new',0,?3,?4)",
                    params![id, hash(item.to_string().as_bytes()), now(), sealed],
                )
                .map_err(sql)?;
            decision(tx, &json!({"id":id,"version":1,"action":"dismiss"}))?;
            tx.db
                .execute("DROP TABLE jobs_identity_v2", [])
                .map_err(sql)?;
            init(tx)?;
            init(tx)?;
            item["source"] = json!("https://example.org/jobs?id=4&tenant=t1");
            item["company"] = json!("样例智能");
            assert_eq!(notice(tx, "upgrade", &item)?.duplicate, 1);
            tx.db
                .execute("DELETE FROM jobs_evidence_v1 WHERE id=?", [&id])
                .map_err(sql)?;
            tx.db
                .execute("DELETE FROM jobs_public_v1 WHERE id=?", [&id])
                .map_err(sql)?;
            assert_eq!(notice(tx, "again", &item)?.duplicate, 1);
            assert_eq!(list(tx, &json!({}))?["total"], 0);
            let hidden = list(tx, &json!({"filter":"dismissed"}))?;
            assert_eq!(hidden["items"][0]["id"], id);
            assert_eq!(history(tx, &id)?["items"].as_array().unwrap().len(), 1);
            Ok(())
        })
        .unwrap();
}

#[test]
fn one_version_only_and_never_the_company() {
    let dir = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(dir.path()).unwrap();
    let mut one = sample(1, "计算机专业优先，接受应届");
    let two = sample(2, "必须熟练掌握 Python");
    let picked = vault
        .records(|tx| {
            init(tx)?;
            collect(tx, "first", &[one.clone(), two.clone()])?;
            let picked = list(tx, &json!({"filter":"potential"}))?["items"][0].clone();
            assert_eq!(picked["source"], one["source"]);
            assert_eq!(list(tx, &json!({"filter":"hard"}))?["total"], 1);
            assert_eq!(
                list_for(tx, &json!({}), &|name, _, _| name == "样例智能")?["total"],
                0
            );
            assert!(
                check_import(tx, &request(&picked), &|_, link, _| link.ends_with("/1")).is_err()
            );
            Ok(picked)
        })
        .unwrap();
    let mut action = json!({"id":picked["id"],"version":1,"action":"reject"});
    vault.records(|tx| decision(tx, &action)).unwrap();
    let cmd = request(&picked);
    assert!(import(&mut vault, &cmd).is_err());
    vault
        .records(|tx| {
            assert_eq!(list(tx, &json!({}))?["total"], 1);
            let rejected = list(tx, &json!({"filter":"rejected"}))?;
            assert_eq!(rejected["items"][0]["decision"], "reject");
            assert_eq!(rejected["items"][0]["importable"], false);
            action["action"] = json!("restore");
            decision(tx, &action)?;
            check_import(tx, &cmd, &|_, _, _| false)?;
            action["action"] = json!("dismiss");
            decision(tx, &action)?;
            one["source"] = json!("https://example.org/jobs/1?utm_source=sample");
            assert_eq!(
                collect(tx, "repeat", std::slice::from_ref(&one))?.duplicate,
                1
            );
            assert_eq!(list(tx, &json!({"filter":"dismissed"}))?["total"], 1);
            // Simulate removing the final source while preserving history.
            let id = picked["id"].as_str().unwrap();
            tx.db
                .execute("DELETE FROM jobs_evidence_v1 WHERE id=?", [id])
                .map_err(sql)?;
            tx.db
                .execute("DELETE FROM jobs_public_v1 WHERE id=?", [id])
                .map_err(sql)?;
            collect(tx, "reappear", std::slice::from_ref(&one))?;
            assert_eq!(
                list(tx, &json!({"filter":"dismissed"}))?["items"][0]["version"],
                1
            );
            one["jd"] = json!("职责更新，提供产品演示");
            assert_eq!(
                collect(tx, "changed", std::slice::from_ref(&one))?.changed,
                1
            );
            assert_eq!(list(tx, &json!({"filter":"exited"}))?["total"], 0);
            let current = list(tx, &json!({"filter":"changed"}))?["items"][0].clone();
            assert_eq!(current["version"], 2);
            assert_eq!(current["decision"], "");
            assert_eq!(current["jd"], one["jd"]);
            assert!(decision(tx, &action).is_err());
            check_import(tx, &request(&current), &|_, _, _| false)?;
            Ok(())
        })
        .unwrap();
    assert!(import(&mut vault, &cmd).is_err());
    assert!(vault.state.jobs.is_empty());
}

#[test]
fn expiry_and_filtering_precede_paging_and_import() {
    let dir = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(dir.path()).unwrap();
    let mut items: Vec<_> = (0..25).map(|n| sample(n, "专业不限，接受应届")).collect();
    items[0]["deadline"] = json!("2001-04-06 23:59:59");
    assert!(!potential(&items[0]));
    let cmd = vault
        .records(|tx| {
            init(tx)?;
            collect(tx, "large", &items)?;
            let page = list_for(
                tx,
                &json!({"filter":"potential","offset":20}),
                &|_, url, _| url.ends_with("/2"),
            )?;
            assert_eq!(page["total"], 23);
            assert_eq!(page["items"].as_array().unwrap().len(), 3);
            let old = list(tx, &json!({"filter":"expired"}))?["items"][0].clone();
            assert_eq!(old["importable"], false);
            let cmd = request(&old);
            assert!(check_import(tx, &cmd, &|_, _, _| false).is_err());
            Ok(cmd)
        })
        .unwrap();
    assert!(import(&mut vault, &cmd).is_err());
    assert!(vault.state.jobs.is_empty());
}

#[test]
fn separate_requirements_preferences_and_compensation() {
    for (text, level) in [
        ("需现场写代码，计算机相关专业优先", "hard"),
        ("要求熟练掌握 Python、Java 中的一种", "hard"),
        ("仅限计算机相关专业", "hard"),
        ("计算机专业优先且必须现场写代码", "hard"),
        ("专业不限，熟悉 Python 优先，无需编程", "potential"),
        ("未明确是否要求独立编程", "review"),
        ("计算机、自动化等理工科相关专业", "review"),
    ] {
        let item = sample(10, text);
        let screen = json!(screening::inspect(&item));
        assert_eq!(screen["level"], level, "{text}");
        for key in ["hard", "preferred", "watch"] {
            for proof in screen[key].as_array().unwrap() {
                assert!(text.contains(proof["text"].as_str().unwrap()));
            }
        }
    }
    let mut item = sample(20, "2026届本科，薪资面议。计算机专业优先。");
    let report = json!(screening::inspect(&item));
    assert_eq!(report["preferred"][0]["text"], "计算机专业优先");
    assert_eq!(report["salary"]["kind"], "unknown");
    for (pay, kind) in [
        ("固定底薪6000元＋提成", "mixed"),
        ("综合薪资1万", "variable"),
        ("8-12K", "reported"),
        ("基本工资5000元", "base"),
    ] {
        item["pay"] = json!(pay);
        assert_eq!(screening::inspect(&item).salary.kind, kind);
    }
}
