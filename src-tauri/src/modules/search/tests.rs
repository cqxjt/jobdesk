use super::*;
use crate::{contracts::source_v1::Page, vault::Vault};
fn source() -> Source {
    fixture_source("https://fixture.zhiye.com/campus/jobs")
}
fn structured_source() -> Source {
    fixture_source("https://example.org/jobs")
}
fn fixture_source(url: &str) -> Source {
    let mut s = Source::make(&json!({"name":"示例公司","url":url,"category":"大厂"})).unwrap();
    s.reset();
    s
}
fn item(post: u32, jd: &str) -> Value {
    json!({"company":"示例公司","title":"用户运营","city":"上海","source":format!("https://example.org/jobs/{post}"),"batch":"春季","jd":jd,"pay":"","notes":"","source_date":""})
}
#[test]
fn company_tracking_tags_and_confirmed_outcomes_stay_scoped() {
    let (_td, mut v) = desk();
    let a = fixture_source("https://corp.example.org/jobs?tenant=alpha&utm_source=spring");
    let b = fixture_source("https://corp.example.org/jobs?tenant=beta");
    v.records(|tx| {
        a.save(tx)?;
        lifecycle::handle(
            tx,
            &json!({"op":"search_lifecycle","phase":"blocked","id":a.id}),
        )?;
        let index = lifecycle::Index::read(tx)?;
        assert!(index.blocked(
            "其他名称",
            "https://corp.example.org/jobs?utm_medium=hello&tenant=alpha"
        ));
        assert!(!index.blocked("其他名称", &b.url));
        Ok(())
    })
    .unwrap();
    let one = item(8, DESC);
    let mut j = Job {
        company: "示例公司".into(),
        title: "用户运营".into(),
        city: "上海".into(),
        batch: "春季".into(),
        source: one["source"].as_str().unwrap().into(),
        stage: "已拒绝".into(),
        ..Default::default()
    };
    let mut w = Workspace::default();
    w.jobs.push(j.clone());
    assert!(!capture::Closed::read(&w).contains(&j.company, &j.source, &one));
    j.confirmed = "2026-10-01 12:00:00".into();
    w.jobs.push(j.clone());
    let closed = capture::Closed::read(&w);
    assert!(closed.contains(&j.company, &j.source, &one));
    let mut sibling = one.clone();
    sibling["title"] = json!("交付顾问");
    assert!(!closed.contains(&j.company, &j.source, &sibling));
}

const DESC: &str = "计算机专业优先，接受跨专业转岗。联系 test@example.org";
fn page(offset: u64, total: u64, ids: &[u32]) -> Output {
    Output {
        authoritative: true,
        next: String::new(),
        discovered: vec![],
        page: Page {
            offset,
            total,
            jobs: ids.iter().map(|i| item(*i, DESC)).collect(),
            missing: 0,
            scope: "示例校招".into(),
        },
    }
}
fn desk() -> (tempfile::TempDir, Vault) {
    let folder = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(folder.path()).unwrap();
    vault.records(init).unwrap();
    (folder, vault)
}
fn result(v: &mut Vault) -> Value {
    v.records(|tx| catalog::list(tx, &json!({}))).unwrap()
}
fn source_status(v: &mut Vault) -> Source {
    v.records(sources)
        .unwrap()
        .into_iter()
        .find(|s| s.name == "示例公司")
        .unwrap()
}
#[test]
fn probe_is_not_an_import_and_empty_discovery_needs_review() {
    let (_td, mut v) = desk();
    let s = structured_source();
    let mut sample = page(0, 1, &[1]);
    sample.authoritative = false;
    v.records(|tx| commit(tx, s.clone(), sample, true, 1))
        .unwrap();
    assert_eq!(result(&mut v)["total"], 0);
    assert!(source_status(&mut v).verified);
    let mut out = page(0, 0, &[]);
    out.authoritative = false;
    out.discovered
        .push(("新招聘入口".into(), "https://jobs.example.org/".into()));
    v.records(|tx| commit(tx, s, out, true, 2)).unwrap();
    assert!(!source_status(&mut v).verified);
    let list = v.records(sources).unwrap();
    let candidate = list.iter().find(|s| s.state == "candidate").unwrap();
    assert!(!candidate.enabled && !candidate.auto());
    assert_eq!(candidate.name, "示例公司");
    assert!(candidate.tags.contains("新招聘入口"));
    assert!(v
        .records(|tx| pick(tx, &json!({"ids":[candidate.id]})))
        .is_err());
    assert!(v
        .records(|tx| configure(
            tx,
            &json!({"op":"search_accept_batch","ids":[candidate.id,"nonexistent"],"consent":true})
        ))
        .is_err());
    v.records(|tx| {
        configure(
            tx,
            &json!({"op":"search_accept","id":candidate.id,"name":"示例子公司"}),
        )
    })
    .unwrap();
    assert!(v
        .records(sources)
        .unwrap()
        .iter()
        .any(|s| s.id == candidate.id && s.name == "示例子公司" && !s.enabled));
    assert!(v.state.jobs.is_empty());
}
#[test]
fn page_and_cursor_are_atomic_across_overlap_coverage_change_and_restart() {
    let (dir, mut v) = desk();
    let s = v
        .records(|tx| commit(tx, source(), page(0, 4, &[1, 2]), false, 1))
        .unwrap()
        .unwrap();
    assert_eq!(s.page, 2);
    for bad in [
        page(2, 4, &[3, 2]),
        page(2, 5, &[3, 4]),
        page(1, 4, &[3, 4]),
        page(2, 4, &[]),
    ] {
        assert!(v
            .records(|tx| commit(tx, s.clone(), bad, false, 1))
            .is_err());
        assert_eq!(result(&mut v)["total"], 2);
        assert_eq!(source_status(&mut v).checked, 2);
    }
    drop(v);
    let mut v = Vault::open(dir.path()).unwrap();
    v.records(init).unwrap();
    let resume = source_status(&mut v);
    assert_eq!(resume.state, "paused");
    assert_eq!(resume.run, s.run);
    v.records(|tx| commit(tx, resume, page(2, 4, &[3, 4]), false, 1))
        .unwrap();
    assert_eq!(result(&mut v)["total"], 4);
    assert_eq!(source_status(&mut v).state, "complete");
    let data = std::fs::read(dir.path().join("desk.sqlite3")).unwrap();
    assert!(!String::from_utf8_lossy(&data).contains("示例公司"));
    assert!(v.state.jobs.is_empty());
}
#[test]
fn incremental_versions_are_searchable_and_require_confirmation() {
    let (_td, mut v) = desk();
    v.records(|tx| commit(tx, source(), page(0, 2, &[1, 2]), false, 1))
        .unwrap();
    let found = result(&mut v);
    assert!(!found.to_string().contains("test@example"));
    let chosen = found["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|j| j["source"] == "https://example.org/jobs/1")
        .unwrap();
    let id = chosen["id"].as_str().unwrap();
    let mut cmd = json!({"ids":[id],"versions":{(id):1},"consent":true});
    let mut changed = page(0, 2, &[1, 2]);
    changed.page.jobs[0]["jd"] = json!("需要产品演示，经验不限。");
    v.records(|tx| commit(tx, source(), changed, false, 1))
        .unwrap();
    let rows = v
        .records(|tx| catalog::list(tx, &json!({"query":"演示","filter":"changed"})))
        .unwrap();
    assert_eq!(rows["total"], 1);
    assert_eq!(rows["items"][0]["version"], 2);
    let history = v.records(|tx| catalog::history(tx, id)).unwrap();
    assert_eq!(history["items"].as_array().unwrap().len(), 2);
    assert_eq!(history["items"][0]["version"], 2);
    assert!(history["items"][1]["jd"].as_str().unwrap().contains("优先"));
    assert!(!history.to_string().contains("test@example"));
    assert_eq!(result(&mut v)["total"], 2);
    assert!(catalog::import(&mut v, &cmd).is_err());
    cmd["versions"][id] = json!(2);
    assert_eq!(catalog::import(&mut v, &cmd).unwrap()["added"], 1);
    assert_eq!(catalog::import(&mut v, &cmd).unwrap()["duplicate"], 1);
    let j = &v.state.jobs[0];
    assert!(
        !j.source_ok
            && !j.qualification_ok
            && j.confirmed.is_empty()
            && j.approval.is_empty()
            && j.doc.is_empty()
    );
    assert_eq!(v.state.confirmed(), 0);
}
#[test]
fn missing_requires_two_complete_rounds_and_recovers() {
    let (_td, mut v) = desk();
    v.records(|tx| commit(tx, source(), page(0, 2, &[1, 2]), false, 1))
        .unwrap();
    let mut s = source_status(&mut v);
    s.reset();
    let mut changed_scope = page(0, 1, &[1]);
    changed_scope.page.scope = "其他栏目".into();
    assert!(v
        .records(|tx| commit(tx, s, changed_scope, false, 1))
        .is_err());
    assert_eq!(v.records(catalog::totals).unwrap().2, 0);
    v.records(|tx| commit(tx, source(), page(0, 1, &[1]), false, 1))
        .unwrap();
    v.records(|tx| fail(tx, source(), "HTTP 403", 1)).unwrap();
    assert_eq!(source_status(&mut v).state, "blocked");
    assert_eq!(v.records(catalog::totals).unwrap().2, 0);
    v.records(|tx| commit(tx, source(), page(0, 1, &[1]), false, 1))
        .unwrap();
    assert_eq!(v.records(catalog::totals).unwrap().2, 1);
    v.records(|tx| commit(tx, source(), page(0, 2, &[1, 2]), false, 1))
        .unwrap();
    assert_eq!(v.records(catalog::totals).unwrap().2, 0);
}
#[test]
fn backoff_then_stop_and_pause_revokes_authorization() {
    let (_td, mut v) = desk();
    let mut s = source();
    s.enabled = true;
    s.verified = true;
    for i in 1..=3 {
        v.records(|tx| fail(tx, s.clone(), "采集超时", 2)).unwrap();
        s = source_status(&mut v);
        assert_eq!(s.failures, i);
        assert_eq!(s.enabled, i < 3);
        assert!(s.due > Local::now().timestamp() + 3600);
    }
    let temp = tempfile::tempdir().unwrap();
    let host = Host::open(temp.path()).unwrap();
    dispatch(&host, &json!({"op":"search_status"})).unwrap();
    s.enabled = true;
    s.verified = true;
    s.schedule(86400);
    host.access()
        .unwrap()
        .vault
        .records(|tx| s.save(tx))
        .unwrap();
    dispatch(
        &host,
        &json!({"op":"search_arm","consent":true,"armed":true}),
    )
    .unwrap();
    assert!(host.access().unwrap().search.timer.is_some());
    dispatch(&host, &json!({"op":"search_pause"})).unwrap();
    assert!(host.access().unwrap().search.timer.is_none());
    host.access().unwrap().vault.records(disable_plans).unwrap();
    assert!(!source_status(&mut host.access().unwrap().vault).enabled);
    assert!(dispatch(
        &host,
        &json!({"op":"search_arm","consent":true,"armed":true})
    )
    .is_err());
}
#[test]
fn strategies_survive_reopen_and_have_no_network_side_effects() {
    let (folder, mut v) = desk();
    let id = v.records(sources).unwrap()[0].id.clone();
    let mut request = json!({"op":"search_save_strategy","name":"交付","filter":"changed","query":"客户成功","source":id});
    v.records(|tx| strategy(tx, &request)).unwrap();
    request["query"] = json!("项目交付");
    v.records(|tx| strategy(tx, &request)).unwrap();
    drop(v);
    let mut v = Vault::open(folder.path()).unwrap();
    v.records(init).unwrap();
    let saved = v.records(status).unwrap();
    assert_eq!(saved["strategies"].as_array().unwrap().len(), 1);
    assert_eq!(saved["strategies"][0]["query"], "项目交付");
    assert_eq!(saved["logs"], json!([]));
    v.records(|tx| {
        strategy(
            tx,
            &json!({"op":"search_remove_strategy","id":saved["strategies"][0]["id"]}),
        )
    })
    .unwrap();
    assert_eq!(v.records(status).unwrap()["strategies"], json!([]));
    assert!(Source::make(&json!({"name":"企业","url":"https://example.org/#/jobs"})).is_err());
}
#[test]
fn native_id_merges_routes_and_preserves_detailed_originals() {
    let (_dir, mut v) = desk();
    let mut data = page(0, 1, &[1]);
    data.page.jobs[0]["external_id"] = json!("13800000001");
    v.records(|tx| commit(tx, source(), data, false, 1))
        .unwrap();
    let s = fixture_source("https://fixture.zhiye.com/social/jobs");
    let mut other = page(0, 1, &[2]);
    other.page.jobs[0]["external_id"] = json!("13800000001");
    v.records(|tx| commit(tx, s, other, false, 1)).unwrap();
    let mut incomplete = page(0, 1, &[1]);
    incomplete.page.jobs[0]["external_id"] = json!("13800000001");
    incomplete.page.jobs[0]["notes"] = json!("详情待核");
    incomplete.page.jobs[0]["jd"] = json!("仅有标题，待核官网");
    v.records(|tx| commit(tx, source(), incomplete, false, 1))
        .unwrap();
    let list = result(&mut v);
    assert_eq!(list["total"], 1);
    assert_eq!(list["items"][0]["version"], 1);
    assert!(list["items"][0]["jd"].as_str().unwrap().contains("优先"));
    assert_eq!(list["items"][0]["external_id"], "13800000001");
}
#[test]
fn keyword_groups_use_job_text_only_and_allow_required_terms() {
    let (_dir, mut v) = desk();
    let mut data = page(0, 3, &[1, 2, 3]);
    data.page.jobs[0]["title"] = json!("AI 产品运营");
    data.page.jobs[1]["source"] = json!("https://example.org/campaign/2");
    data.page.jobs[2]["title"] = json!("交付工程师");
    data.page.jobs[2]["city"] = json!("北京");
    v.records(|tx| commit(tx, source(), data, false, 1))
        .unwrap();
    for (q, n) in [
        ("ai，交付", 2),
        ("ai 交付 +上海", 1),
        ("+北京 +交付", 1),
        ("ai +北京", 0),
        ("example.org", 0),
    ] {
        assert_eq!(
            v.records(|tx| catalog::list(tx, &json!({"query":q})))
                .unwrap()["total"],
            n,
            "{q}"
        );
    }
}
#[test]
fn stale_job_ad_ids_cannot_alias() {
    let make = |key: &str| Job {
        company: "同一公司".into(),
        title: "同名岗位".into(),
        city: "同城".into(),
        source: format!("https://test.zhiye.com/social/jobs?jobAdId={key}"),
        ..Default::default()
    };
    assert!(!make("1234").duplicate(&make("1235")));
}

const STRUCTURED: &str = "jobdesk.source.structured";

fn set_extension(id: &str, revision: u64, enabled: bool) -> Value {
    json!({"op":"search_extension_set","id":id,"revision":revision,"enabled":enabled})
}

#[test]
fn extension_blocks_every_mode_and_preserves_history_and_plan_across_restart() {
    let (dir, mut v) = desk();
    let mut partial = page(0, 1, &[1]);
    partial.authoritative = false;
    partial.next = "https://example.org/jobs?page=2".into();
    v.records(|tx| commit(tx, structured_source(), partial, false, 1))
        .unwrap();
    let mut s = source_status(&mut v);
    s.verified = true;
    s.enabled = true;
    s.schedule(86400);
    v.records(|tx| s.save(tx)).unwrap();
    drop(v);
    let host = Host::open(dir.path()).unwrap();
    let arm = json!({"op":"search_arm","consent":true,"armed":true});
    dispatch(&host, &arm).unwrap();
    let off = set_extension(STRUCTURED, 0, false);
    assert!(handles("search_extension_set"));
    dispatch(&host, &off).unwrap();
    assert!(dispatch(&host, &off).is_err());
    assert!(host.access().unwrap().search.timer.is_none());
    drop(host);
    let host = Host::open(dir.path()).unwrap();
    let snap = dispatch(&host, &json!({"op":"search_status"})).unwrap();
    let ext = snap["extensions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["id"] == STRUCTURED)
        .unwrap();
    assert_eq!(ext["enabled"], false);
    assert_eq!(ext["previousEnabled"], true);
    assert_eq!(snap["total"], 1);
    assert_eq!(snap["logs"].as_array().unwrap().len(), 1);
    let saved = source_status(&mut host.access().unwrap().vault);
    assert_eq!((saved.page, saved.run, saved.enabled), (2, s.run, true));
    assert!(dispatch(&host, &arm).is_err());
    assert!(host
        .access()
        .unwrap()
        .vault
        .records(scheduled)
        .unwrap()
        .is_empty());
    for mode in ["probe", "full", "resume"] {
        let cmd = json!({"op":"search_start","mode":mode,"ids":[s.id],"consent":true});
        assert!(dispatch(&host, &cmd).is_err());
    }
    assert!(dispatch(
        &host,
        &json!({"op":"search_config","enabled":true,"hours":6,"ids":[s.id]})
    )
    .is_err());
    let restore = json!({"op":"search_extension_restore","id":STRUCTURED,"revision":1});
    assert!(handles("search_extension_restore"));
    assert_eq!(dispatch(&host, &restore).unwrap()["enabled"], true);
    assert!(dispatch(
        &host,
        &json!({"op":"search_extension_restore","id":STRUCTURED,"revision":2})
    )
    .is_err());
    assert!(host.access().unwrap().search.timer.is_none());
    let allowed = host.access().unwrap().vault.records(scheduled).unwrap();
    assert_eq!(allowed.len(), 1);
    assert_eq!(allowed[0].id, s.id);
}

#[test]
fn extension_isolation_no_manual_unlock_or_downgrade() {
    let td = tempfile::tempdir().unwrap();
    let host = Host::open(td.path()).unwrap();
    for suffix in [
        "boss",
        "zhaopin",
        "career-agent",
        "job-hunter",
        "hiring-radar",
        "bogus",
    ] {
        let id = format!("jobdesk.source.{suffix}");
        assert!(dispatch(&host, &set_extension(&id, 0, true)).is_err());
        assert!(dispatch(
            &host,
            &json!({"op":"search_extension_restore","id":id,"revision":0})
        )
        .is_err());
    }
    let id = "jobdesk.source.tencent-campus";
    dispatch(&host, &set_extension(id, 0, false)).unwrap();
    let mut g = host.access().unwrap();
    g.vault
        .records(|tx| {
            let list = sources(tx)?;
            let campus = list
                .iter()
                .find(|s| s.url == "https://join.qq.com/")
                .unwrap();
            let social = list
                .iter()
                .find(|s| s.url == "https://careers.tencent.com/")
                .unwrap();
            assert!(pick(tx, &json!({"ids":[campus.id,social.id]})).is_err());
            assert!(pick(tx, &json!({"ids":[social.id]})).is_ok());
            for url in [
                "https://join.qq.com/",
                "https://join.qq.com/?x=1",
                "https://join.qq.com./post.html",
                "https://test.jobs.feishu.cn/index/?x=1",
                "https://test.zhiye.com/jobs?x=1",
                "https://www.zhipin.com/jobs",
                "https://www.zhaopin.com/",
            ] {
                let feed = Feed {
                    url: url.into(),
                    active: true,
                    ..Default::default()
                };
                assert!(ensure_feeds_allowed(tx, &[feed]).is_err(), "{url}");
            }
            ensure_feeds_allowed(
                tx,
                &[Feed {
                    url: social.url.clone(),
                    active: true,
                    ..Default::default()
                }],
            )
        })
        .unwrap();
}

#[test]
fn disabling_in_flight_only_invalidates_one_driver_and_old_tokens_stay_revoked() {
    let dir = tempfile::tempdir().unwrap();
    let host = Host::open(dir.path()).unwrap();
    dispatch(&host, &json!({"op":"search_status"})).unwrap();
    let mut running = structured_source();
    running.state = "running".into();
    let other = Source::make(&json!({"name":"示例","url":"https://demo.zhiye.com/"})).unwrap();
    let batch = {
        let mut g = host.access().unwrap();
        let batch = g
            .vault
            .records(|tx| {
                running.save(tx)?;
                Batch::authorize(tx, &[running.clone(), other.clone()])
            })
            .unwrap();
        let batch = Arc::new(batch);
        g.search.active = Some(batch.clone());
        batch
    };
    dispatch(&host, &set_extension(STRUCTURED, 0, false)).unwrap();
    assert!(batch.token(&running).unwrap().load(Ordering::Acquire));
    assert!(!batch.token(&other).unwrap().load(Ordering::Acquire));
    let saved = source_status(&mut host.access().unwrap().vault);
    assert_eq!(saved.state, "paused");
    assert_eq!(saved.run, running.run);
    dispatch(&host, &set_extension(STRUCTURED, 1, true)).unwrap();
    assert!(batch.token(&running).unwrap().load(Ordering::Acquire));
    let restored = dispatch(
        &host,
        &json!({"op":"search_extension_restore","id":STRUCTURED,"revision":2}),
    )
    .unwrap();
    assert_eq!(restored["enabled"], false);
    dispatch(&host, &json!({"op":"search_pause"})).unwrap();
    assert!(batch.token(&other).unwrap().load(Ordering::Acquire));
}

#[test]
fn corrupt_extension_settings_fail_closed_without_disabling_other_collectors() {
    let (_dir, mut vault) = desk();
    vault
        .records(|tx| {
            extensions::update(tx, &set_extension(STRUCTURED, 0, false))?;
            let raw: Vec<u8> = tx
                .db
                .query_row(
                    "SELECT data FROM search_extensions_v1 WHERE id=?",
                    [STRUCTURED],
                    |row| row.get(0),
                )
                .map_err(sql)?;
            assert!(!String::from_utf8_lossy(&raw).contains("previousEnabled"));
            tx.db
                .execute(
                    "UPDATE search_extensions_v1 SET data=x'0000' WHERE id=?",
                    [STRUCTURED],
                )
                .map_err(sql)?;
            let policy = Policy::read(tx)?;
            assert!(policy.authorize("https://example.org/jobs").is_err());
            assert!(policy.authorize("https://demo.zhiye.com/").is_ok());
            assert!(extensions::update(tx, &set_extension(STRUCTURED, 1, true)).is_err());
            let snap = status(tx)?;
            assert!(snap["extensions"]
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e["id"] == STRUCTURED
                    && e["configError"].is_string()
                    && e["enabled"] == false));
            Ok(())
        })
        .unwrap();
}

#[test]
fn disabling_shrinks_timer_scope_and_reenabling_requires_fresh_consent() {
    let dir = tempfile::tempdir().unwrap();
    let host = Host::open(dir.path()).unwrap();
    dispatch(&host, &json!({"op":"search_status"})).unwrap();
    let a = structured_source();
    let b = Source::make(&json!({"name":"示例","url":"https://demo.zhiye.com/"})).unwrap();
    host.access()
        .unwrap()
        .vault
        .records(|tx| {
            for mut row in [a.clone(), b.clone()] {
                row.verified = true;
                row.enabled = true;
                row.schedule(86400);
                row.save(tx)?;
            }
            Ok(())
        })
        .unwrap();
    dispatch(
        &host,
        &json!({"op":"search_arm","consent":true,"armed":true}),
    )
    .unwrap();
    let off = crate::service::handle(&host, set_extension(STRUCTURED, 0, false)).unwrap();
    assert_eq!(off["disarmed"], false);
    let snap = dispatch(&host, &json!({"op":"search_status"})).unwrap();
    assert_eq!(snap["armed"], true);
    let rows = snap["sources"].as_array().unwrap();
    assert!(rows
        .iter()
        .any(|r| r["id"] == a.id && r["extensionEnabled"] == false && r["enabled"] == true));
    assert!(rows
        .iter()
        .any(|r| r["id"] == b.id && r["extensionEnabled"] == true));
    let eligible = host.access().unwrap().vault.records(scheduled).unwrap();
    assert_eq!(eligible.len(), 1);
    assert_eq!(eligible[0].id, b.id);
    let on = crate::service::handle(&host, set_extension(STRUCTURED, 1, true)).unwrap();
    assert_eq!(on["disarmed"], true);
    assert!(host.access().unwrap().search.timer.is_none());
}

#[test]
fn host_rejects_forged_listing_coverage_before_any_evidence_or_checkpoint_changes() {
    let (_dir, mut vault) = desk();
    let mut observed = page(0, 2, &[1, 2]);
    observed.authoritative = false;
    vault
        .records(|tx| commit(tx, structured_source(), observed, false, 1))
        .unwrap();
    let prior = source_status(&mut vault);
    assert_eq!(prior.state, "partial");
    for probe in [true, false, false] {
        let mut s = structured_source();
        s.adapter = source().adapter;
        let err = vault
            .records(|tx| commit(tx, s, page(0, 1, &[1]), probe, 1))
            .unwrap_err();
        assert!(err.contains("覆盖范围"));
    }
    assert_eq!(source_status(&mut vault).run, prior.run);
    assert_eq!(vault.records(catalog::totals).unwrap().2, 0);
    let snap = vault.records(status).unwrap();
    assert_eq!(snap["total"], 2);
    assert_eq!(snap["logs"].as_array().unwrap().len(), 1);
    assert_eq!(source_status(&mut vault).last_complete_scope, "");
}

#[test]
fn listing_drivers_reject_observations_and_structured_continuations() {
    let (_dir, mut vault) = desk();
    for url in [
        "https://join.qq.com/",
        "https://careers.tencent.com/",
        "https://fixture.jobs.feishu.cn/campus/",
        "https://fixture.zhiye.com/",
    ] {
        let mut local = page(0, 1, &[1]);
        local.authoritative = false;
        let mut next = page(0, 1, &[1]);
        next.next = format!("{url}?page=2");
        let mut discovered = page(0, 1, &[1]);
        discovered
            .discovered
            .push(("候选".into(), "https://example.org/".into()));
        for bad in [local, next, discovered] {
            let err = vault
                .records(|tx| commit(tx, fixture_source(url), bad, false, 1))
                .unwrap_err();
            assert!(err.contains("覆盖范围"), "{url}");
        }
        assert!(public_search::inventory()
            .validate_coverage(url, &page(0, 1, &[1]))
            .unwrap());
    }
    assert_eq!(vault.records(catalog::totals).unwrap().0, 0);
}
