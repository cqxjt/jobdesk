use super::*;
#[test]
fn daily_rules_and_sources() {
    let s: Value = serde_json::from_str(include_str!("sources.json")).unwrap();
    assert_eq!(s["sources"].as_array().unwrap().len(), 23);
    let rules = Rules {
        year: 2026,
        major: "环境工程".into(),
        ..Default::default()
    };
    let mut job = Job {
        company: "腾讯校招".into(),
        title: "产品运营".into(),
        city: "上海".into(),
        jd: "2026届本科，专业不限。负责用户反馈和数据分析，产品迭代。".repeat(4),
        batch: "应届毕业生".into(),
        ..Default::default()
    };
    let rank = |j: &Job| {
        let item = Item {
            jd: j.jd.clone(),
            level: "listing".into(),
            ..Default::default()
        };
        ranking::assess(j, &item, &rules, "2026-12-23", false, None).map(|(rank, _)| rank)
    };
    assert_eq!(rank(&job).unwrap().grade, "待核");
    job.batch = "应届实习".into();
    assert_eq!(rank(&job).unwrap().grade, "排除");
    job.batch = "校招".into();
    job.jd = "仅限 2027 届".into();
    assert_eq!(rank(&job).unwrap().grade, "排除");
    job.jd = "校招 2027 届".into();
    assert_eq!(rank(&job).unwrap().grade, "届别待核");
    job.jd = "协助售前技术方案".into();
    assert!(rank(&job).is_none());
    assert!(!link_allowed(
        "https://example.org/jobdesc.html?postId=44",
        "https://careers.tencent.com/"
    ));
    assert!(link_allowed(
        "https://join.qq.com/post_detail.html?postid=-42",
        "https://join.qq.com/"
    ));
}

#[test]
fn rotated_drafts_remain_read_only() -> Res<()> {
    let dir = tempfile::tempdir().unwrap();
    let host = Host::open(dir.path())?;
    let stamp = now();
    {
        let mut g = host.access()?;
        g.vault.change(|s, _| {
            s.owner.header = "测试同学".into();
            s.owner.education = "示例大学  本科".into();
            s.owner.projects = "参与整理反馈，分析使用场景。".into();
            Ok(())
        })?;
    }
    let original = B64.encode(documents::docx("测试同学，往期合成文档")?);
    migrate(
        &host,
        json!({"pool":{"stamp":stamp,"end":stamp,"items":{"https://join.qq.com/post_detail.html?postid=-999997":{"title":"测试产品运营","name":"腾讯校招","city":"上海","jd":"负责产品体验与用户反馈，互联网产品迭代。专业不限，不限届。".repeat(6),"first":stamp,"last":stamp,"source_date":stamp}}},"originals":{"https://join.qq.com/post_detail.html?postid=-999997":original}}),
    )?;
    let view = || handle(&host, &json!({"op":"daily_view"}));
    let data = view()?;
    assert_eq!(data["rows"][0]["draft"], true);
    assert_ne!(data["rows"][0]["quality"]["state"], "recommended");
    assert_eq!(data["rows"][0]["quality"]["verifiedAt"], "");
    assert_eq!(data["past"], json!([]));
    let next = Pool {
        stamp: "next".into(),
        end: "next".into(),
        ..Default::default()
    };
    publish(&mut host.access()?.vault, &next, &BTreeMap::new())?;
    let data = view()?;
    assert_eq!(data["rows"], json!([]));
    assert_eq!(data["past"][0]["past"], true);
    for op in ["daily_add", "daily_detail", "daily_ignore"] {
        assert!(handle(
            &host,
            &json!({"op":op,"id":data["past"][0]["id"],"stamp":"next","consent":true})
        )
        .is_err());
    }
    handle(
        &host,
        &json!({"op":"daily_control","action":"site","name":"腾讯校招","enabled":false}),
    )?;
    assert_eq!(view()?["past"], json!([]));
    Ok(())
}

#[test]
fn detail_links_are_scoped_to_the_board_and_job() {
    let tenant = "https://unit.zhiye.com/campus/jobs";
    let id = "49ed2f6b-c4c5-484d-ae9b-4aff99fb795d";
    let link = format!("https://unit.zhiye.com/campus/detail?jobAdId={id}");
    assert!(link_allowed(&link, tenant));
    assert!(!link_allowed(&link.replace("campus", "social"), tenant));
    assert!(!link_allowed(&link.replace("campus", "apply"), tenant));
    assert!(!link_allowed(
        &link.replace(id, &uuid::Uuid::nil().to_string()),
        tenant
    ));
    assert!(link_allowed(
        "https://unit.jobs.feishu.cn/campus/position/123/detail",
        "https://unit.jobs.feishu.cn/campus"
    ));
    assert!(!link_allowed(
        "https://unit.jobs.feishu.cn/social/position/123/detail",
        "https://unit.jobs.feishu.cn/campus"
    ));
    let base = "https://career.example.com/jobs";
    assert!(link_allowed("https://career.example.com/jobs/123", base));
    for u in [
        "/jobs/123/apply",
        "/jobs/123?redirect=other",
        "/apply",
        "/jobs/%61pply/1",
        "/jobs/123#apply",
    ] {
        assert!(
            !link_allowed(&format!("https://career.example.com{u}"), base),
            "{u}"
        );
    }
    assert!(!link_allowed(
        "https://www.zhipin.com/jobs/123",
        "https://www.zhipin.com/jobs"
    ));
    assert!(!link_allowed(
        "https://app.mokahr.com/campus-recruitment/other/23",
        "https://app.mokahr.com/campus-recruitment/one/23"
    ));
}

#[test]
fn preserve_long_original_and_only_supplement_matching_detail() -> Res<()> {
    let base = "https://career.example.com/jobs";
    let link = "https://career.example.com/jobs/23";
    let lead = json!({"title":"产品运营","company":"测试科技","jd":"岗位职责：整理用户反馈","source":link,"source_date":"0001-01-01"});
    let mut item = detail::parse(&lead, "测试入口", base, "运营")?;
    assert!(item.source_date.is_empty());
    let full = json!({"title":"产品运营","company":"测试科技","jd":format!("岗位职责：{}\n任职要求：限本科，专业不限。","整理反馈。".repeat(2700)),"source":link,"deadline":"2028-01-02 10:00:00","source_date":"2026-10-02"});
    for key in ["title", "company", "source"] {
        let mut mismatch = full.clone();
        mismatch[key] = json!("不同的岗位");
        assert!(detail::supplement(&mut item, link, &[mismatch]).is_err());
        assert!(item.deadline.is_empty());
    }
    detail::supplement(&mut item, link, &[full])?;
    assert!(item.jd.ends_with("专业不限。"));
    assert!(item.jd.chars().count() > 13000);
    assert_eq!(item.deadline, "2028-01-02 10:00:00");
    assert_eq!(item.source_date, "2026-10-02");
    assert_eq!(item.level, "detail");
    assert_eq!(item.term, "运营");
    Ok(())
}

#[test]
fn provider_id_must_match_and_fetch_is_not_availability() -> Res<()> {
    let base = "https://join.qq.com/";
    let mut row = json!({"source":"https://join.qq.com/post_detail.html?postid=-42","external_id":"-41","company":"腾讯","title":"产品运营","jd":"岗位职责：负责产品体验。\n任职要求：本科。","notes":"腾讯官网职位 ID -42"});
    assert!(detail::parse(&row, "腾讯校招", base, "").is_err());
    row["external_id"] = json!("-42");
    let item = detail::parse(&row, "腾讯校招", base, "")?;
    assert_eq!(item.level, "detail");
    assert!(item.deadline.is_empty());
    assert_eq!(item.external_id, "-42");
    row["notes"] = json!("腾讯官网职位 ID -42，详情不完整，职责和资格待核");
    assert_ne!(detail::parse(&row, "腾讯校招", base, "")?.level, "detail");
    Ok(())
}

#[test]
fn scheduled_page_observation_offline_keeps_history_and_checks_eligibility() -> Res<()> {
    use crate::contracts::source_v1::{Output, Page};
    let dir = tempfile::tempdir().unwrap();
    let host = Host::open(dir.path())?;
    let target = "https://join.qq.com/";
    let link = "https://join.qq.com/post_detail.html?postid=-42";
    let mut g = host.access()?;
    let vault = &mut g.vault;
    vault.change(|s, _| {
        s.owner.header = "仅本地合成资料".into();
        s.owner.education = "虚构大学 本科".into();
        s.owner.projects = "仅本地合成项目".into();
        s.rules.year = 2026;
        Ok(())
    })?;
    vault.records(|tx| {
        init(tx)?;
        let cfg = Settings {
            disabled: source_pool::targets(tx)?
                .into_iter()
                .filter(|t| t.url != target)
                .map(|t| t.name)
                .collect(),
            ..Default::default()
        };
        save(tx, "settings", &cfg)
    })?;
    let row = json!({"company":"腾讯","title":"产品运营","jd":"岗位职责：梳理用户反馈并开展产品迭代。\n任职要求：仅限2027届，本科。","source":link,"external_id":"-42","notes":"腾讯官网职位 ID -42","source_date":"2026-02-26"});
    let mut requests = 0;
    runner::scan_with(
        vault,
        |r| {
            assert_eq!(r.url, target);
            assert_eq!(r.page, 1);
            assert!(!serde_json::to_string(r).unwrap().contains("仅本地"));
            requests += 1;
            Ok(Output {
                authoritative: true,
                page: Page {
                    jobs: vec![row.clone()],
                    total: 1,
                    offset: 0,
                    missing: 0,
                    scope: "校招".into(),
                },
                next: String::new(),
                discovered: vec![],
            })
        },
        |_, _, _| panic!("完整单页不需要定向请求"),
        || {},
    )?;
    assert_eq!(requests, 1);
    assert!(vault.state.jobs.is_empty());
    vault.records(|tx| {
        assert!(draft_keys(tx)?.is_empty());
        let pool: Pool = load_row(tx, "pool")?;
        assert_eq!(pool.items[link].level, "detail");
        let evidence = catalog::evidence::lookup(tx, &row, target)?.ok_or("缺少采集库观察")?;
        assert_ne!(evidence["quality"]["availability"], "open");
        assert!(!evidence.to_string().contains("仅本地"));
        Ok(())
    })?;
    drop(g);
    let data = handle(&host, &json!({"op":"daily_view"}))?;
    let entry = &data["rows"][0];
    assert_eq!(entry["quality"]["state"], "ineligible");
    assert_eq!(entry["quality"]["verifiedAt"], "");
    assert_eq!(entry["draft"], false);
    let detail = handle(
        &host,
        &json!({"op":"daily_detail","stamp":data["stamp"],"id":entry["id"]}),
    )?;
    assert_eq!(detail["source"], link);
    assert_eq!(detail["quality"], entry["quality"]);
    assert!(handle(
        &host,
        &json!({"op":"daily_add","stamp":data["stamp"],"id":entry["id"],"consent":true})
    )
    .is_err());
    handle(
        &host,
        &json!({"op":"daily_ignore","stamp":data["stamp"],"id":entry["id"]}),
    )?;
    assert_eq!(
        handle(&host, &json!({"op":"daily_view"}))?["rows"],
        json!([])
    );
    handle(
        &host,
        &json!({"op":"daily_control","action":"restore","id":entry["id"]}),
    )?;
    assert_eq!(
        handle(&host, &json!({"op":"daily_view"}))?["rows"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    Ok(())
}

#[test]
fn closed_and_unknown_never_become_verified_from_a_scan() {
    let item = Item {
        company: "合成公司".into(),
        title: "产品运营".into(),
        jd: "岗位职责：负责用户反馈与产品迭代。\n任职要求：本科，专业不限。".into(),
        level: "listing".into(),
        observed: now(),
        source_date: "2026-02-26".into(),
        ..Default::default()
    };
    let job = valid_job("https://career.example.org/jobs/12", &item);
    let eval = |v: &Value| ranking::assess(&job, &item, &Rules::default(), "batch", false, Some(v));
    let (_, q) = eval(&json!({"quality":{"availability":"unknown"}})).unwrap();
    assert_ne!(q["state"], "recommended");
    assert_eq!(q["verifiedAt"], "");
    assert_eq!(q["availability"], "unknown");
    let (_, q) = eval(&json!({"quality":{"availability":"closed"}})).unwrap();
    assert_eq!(q["state"], "expired");
    assert!(eval(&json!({"decision":"reject"})).is_none());
    assert!(eval(&json!({"status":"missing"})).is_none());
}

// Exercise the real registry, cursor, daily transaction and evidence lookup.
// Only HTTP/worker replies and the inter-request delay are substituted.
fn registered_vault(url: &str) -> Res<(tempfile::TempDir, Vault, Target)> {
    let dir = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(dir.path())?;
    let t = vault.records(|tx| {
        super::super::init(tx)?;
        init(tx)?;
        let mut fixture = super::super::Source::make(&json!({"name":"合成科技","url":url}))?;
        fixture.verified = true;
        fixture.enabled = true;
        fixture.last_success = now();
        fixture.save(tx)?;
        let all = source_pool::targets(tx)?;
        let entry = all.iter().find(|t| t.id == fixture.id).unwrap();
        assert!(!entry.enabled);
        source_pool::set_enabled(tx, &entry.name, true)?;
        let cfg = Settings {
            disabled: all
                .iter()
                .filter(|t| t.id != fixture.id)
                .map(|t| t.name.clone())
                .collect(),
            ..Default::default()
        };
        save(tx, "settings", &cfg)?;
        Ok(source_pool::plan(tx)?
            .into_iter()
            .find(|t| t.id == fixture.id)
            .unwrap())
    })?;
    Ok((dir, vault, t))
}

fn receipt(
    jobs: Vec<Value>,
    authoritative: bool,
    offset: u64,
    total: u64,
) -> crate::contracts::source_v1::Output {
    use crate::contracts::source_v1::{Output, Page};
    Output {
        authoritative,
        next: String::new(),
        discovered: vec![],
        page: Page {
            jobs,
            offset,
            total,
            missing: 0,
            scope: "公开测试".into(),
        },
    }
}

#[test]
fn resumes_optional_site_page_two_without_keywords_or_delisting() -> Res<()> {
    let (dir, mut v, target) = registered_vault("https://synthetic.jobs.feishu.cn/campus/")?;
    let row = |id: u64| {
        json!({"company":"合成科技","title":"产品运营","city":"上海","batch":"校招",
        "jd":"岗位职责：整理用户需求及反馈。\n任职要求：本科，专业不限。","external_id":id.to_string(),
        "source":format!("https://synthetic.jobs.feishu.cn/campus/position/{id}/detail")})
    };
    v.records(|tx| {
        let prev = receipt((1..=10).map(row).collect(), true, 0, 12);
        assert!(source_pool::claim(tx, &target, "previous")?);
        source_pool::record(tx, &target, "previous", Ok(&prev))?;
        let id = hash(format!("daily|{}", target.url).as_bytes());
        catalog::evidence::ingest(
            tx,
            crate::contracts::jobs_v1::ObservedPage {
                source: &id,
                base: &target.url,
                run: "previous",
                items: &prev.page.jobs,
                coverage: crate::contracts::jobs_v1::Coverage::Observations,
            },
            catalog::evidence::Level::Listing,
        )?;
        Ok(())
    })?;
    drop(v);
    let mut reopened = Vault::open(dir.path())?;
    let mut calls = 0;
    runner::scan_with(
        &mut reopened,
        |req| {
            calls += 1;
            assert_eq!(req.page, 2);
            assert_eq!(req.url, target.url);
            Ok(receipt(vec![row(11), row(12)], true, 10, 12))
        },
        |_, _, _| panic!("登记来源不允许衍生定向查询"),
        || {},
    )?;
    assert_eq!(calls, 1);
    reopened.records(|tx| {
        let pool: Pool = load_row(tx, "pool")?;
        assert_eq!(pool.items.len(), 2);
        assert_eq!(pool.sites[&target.name].page, 2);
        assert_eq!(
            tx.db
                .query_row(
                    "SELECT COUNT(*) FROM jobs_evidence_v1 WHERE misses>0",
                    [],
                    |r| r.get::<_, u32>(0)
                )
                .map_err(sql)?,
            0
        );
        assert_eq!(source_pool::coverage(tx, &pool.stamp)?["partial"], 1);
        Ok(())
    })
}

#[test]
fn structured_detail_backfills_and_stops_on_restriction() -> Res<()> {
    let (_dir, mut v, s) = registered_vault("https://career.example.org/jobs")?;
    let row = |id: i32| json!({"company":"合成科技","title":format!("产品运营{id}"),"city":"上海","jd":"负责用户反馈及体验优化","source":format!("https://career.example.org/jobs/{id}")});
    let mut calls = vec![];
    runner::scan_with(
        &mut v,
        |req| {
            calls.push(req.url.clone());
            if req.url == s.url {
                return Ok(receipt(vec![row(1), row(2), row(3)], false, 0, 3));
            }
            if req.url.ends_with("/1") {
                let mut d = row(1);
                d["jd"] = json!("岗位职责：负责用户反馈及体验优化。任职要求：本科，专业不限。");
                d["deadline"] = json!("2028-03-31 23:59:59");
                return Ok(receipt(vec![d], false, 0, 1));
            }
            Err("HTTP 429".into())
        },
        |_, _, _| panic!("自有网站不得调用定向查询"),
        || {},
    )?;
    assert_eq!(calls.len(), 3);
    v.records(|tx| {
        let p: Pool = load_row(tx, "pool")?;
        assert!(p.sites[&s.name].paused);
        assert_eq!(
            p.items["https://career.example.org/jobs/1"].deadline,
            "2028-03-31 23:59:59"
        );
        assert_eq!(p.items["https://career.example.org/jobs/1"].level, "detail");
        assert_eq!(
            p.items["https://career.example.org/jobs/2"].level,
            "read_failed"
        );
        assert_eq!(
            p.items["https://career.example.org/jobs/3"].level,
            "listing"
        );
        assert!(!source_pool::plan(tx)?.iter().any(|t| t.id == s.id));
        Ok(())
    })
}

#[test]
fn failed_cycle_preserves_previous_rows_and_reports_separate_attempt() -> Res<()> {
    let (_dir, mut v, s) = registered_vault("https://career.example.org/jobs")?;
    v.records(|tx| {
        let mut old = Pool {
            stamp: "previous".into(),
            ..Default::default()
        };
        old.items.insert(
            "https://career.example.org/jobs/1".into(),
            Item {
                title: "保留原文".into(),
                ..Default::default()
            },
        );
        save(tx, "pool", &old)
    })?;
    assert!(runner::scan_with(
        &mut v,
        |_| Err("公开页面超时".into()),
        |_, _, _| panic!("失败后不得绕过清单"),
        || {}
    )
    .is_err());
    v.records(|tx| {
        let p: Pool = load_row(tx, "pool")?;
        assert_eq!(p.stamp, "previous");
        assert_eq!(
            p.items["https://career.example.org/jobs/1"].title,
            "保留原文"
        );
        assert!(!p.sites[&s.name].ok);
        let batch: String = load_row(tx, "attempt")?;
        assert_ne!(batch, p.stamp);
        assert_eq!(source_pool::coverage(tx, &batch)?["failed"], 1);
        Ok(())
    })
}

#[test]
fn canonical_link_exits_win_before_opening_details_or_observing() -> Res<()> {
    let (_dir, mut v, s) = registered_vault("https://board.example.org/jobs")?;
    let link = "https://board.example.org/jobs/7";
    let ignored = "https://board.example.org/jobs/8";
    v.change(|ws, _| {
        ws.jobs.push(Job {
            id: uid(),
            stage: "已投递".into(),
            source: link.into(),
            title: "往期标题".into(),
            company: "合成科技".into(),
            ..Default::default()
        });
        Ok(())
    })?;
    v.records(|tx| {
        let mut cfg: Settings = load_row(tx, "settings")?;
        cfg.ignored_links
            .insert(hash(ignored.as_bytes()), ignored.to_owned());
        save(tx, "settings", &cfg)
    })?;
    let mut calls = 0;
    runner::scan_with(
        &mut v,
        |req| {
            calls += 1;
            assert_eq!(req.url, s.url);
            let rows = [link, ignored]
                .into_iter()
                .map(|u| {
                    json!({"source":format!("{u}?utm_source=board"),
            "company":"合成科技","title":"新标题","jd":"岗位职责为整理用户需求"})
                })
                .collect();
            Ok(receipt(rows, false, 0, 2))
        },
        |_, _, _| panic!("登记入口不发起关键词查询"),
        || {},
    )?;
    assert_eq!(calls, 1);
    v.records(|tx| {
        assert!(load_row::<Pool>(tx, "pool")?.items.is_empty());
        assert_eq!(
            tx.db
                .query_row("SELECT COUNT(*) FROM jobs_evidence_v1", [], |r| r
                    .get::<_, u32>(0))
                .map_err(sql)?,
            0
        );
        Ok(())
    })
}

#[test]
fn date_conflicts_remain_visible_with_original_quotes() {
    let item=Item{company:"合成科技".into(),title:"产品运营".into(),
        jd:"岗位职责：负责用户体验优化。\n任职要求：本科，专业不限。报名截止时间：2027年4月3日。".into(),
        notes:"北森公开清单 · Data[].EndTime=2027-04-02T12:00:00Z · 正文「报名截止时间：2027年4月3日」 · 截止时间冲突，待核".into(),
        level:"listing".into(),observed:now(),..Default::default()};
    let job = valid_job(
        "https://fixture.zhiye.com/campus/detail?jobAdId=49ed2f6b-c4c5-484d-ae9b-4aff99fb795d",
        &item,
    );
    let (_, q) = ranking::assess(&job, &item, &Rules::default(), "batch", false, None).unwrap();
    assert_eq!(q["fields"]["deadline"], "conflict");
    assert_eq!(q["deadline"], "");
    assert_ne!(q["state"], "recommended");
    assert_eq!(
        q["evidence"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|x| x["field"] == "deadline" && x["status"] == "conflict")
            .count(),
        2
    );
}

#[test]
fn official_status_requires_matching_independent_detail_and_explicit_evidence() -> Res<()> {
    let (_dir, mut v, s) = registered_vault("https://board.example.org/jobs")?;
    let row = |id: usize| {
        json!({"source":format!("https://board.example.org/jobs/{id}"),
        "company":"合成科技","title":format!("产品运营{id}"),"jd":"负责产品体验优化及反馈整理"})
    };
    let today = chrono::Local::now().date_naive();
    let end = (today + chrono::Duration::days(25))
        .format("%Y-%m-%d 16:00:00")
        .to_string();
    let yesterday = (today - chrono::Duration::days(1))
        .format("%Y-%m-%d 16:00:00")
        .to_string();
    let started = (today - chrono::Duration::days(12)).to_string();
    let mut calls = 0;
    runner::scan_with(
        &mut v,
        |req| {
            calls += 1;
            if req.url == s.url {
                return Ok(receipt((1..=10).map(row).collect(), false, 0, 10));
            }
            let id = req
                .url
                .rsplit('/')
                .next()
                .unwrap()
                .parse::<usize>()
                .unwrap();
            let mut full = row(id);
            let status = match id {
                2 | 10 => "职位状态：已关闭",
                3 => "立即申请",
                4 => "职位状态：开放申请\n职位状态：已撤回",
                _ => "职位状态：开放申请",
            };
            let code = if id == 5 { 900 } else { id };
            full["jd"]=json!(format!("职位编号：{code}\n{status}\n岗位职责：负责产品体验优化及反馈整理。\n任职要求：本科，专业不限。"));
            full["source_date"] = json!(started);
            full["deadline"] = match id {
                6 => json!("9999-12-31 23:59:59"),
                7 => json!(""),
                8 => json!(yesterday),
                _ => json!(end),
            };
            // Use the same extractor as the structured worker. Only the
            // first detail supplies a company. Both absent-company cases
            // would appear to match if the request used the registry name.
            if matches!(id, 1 | 9 | 10) {
                let mut data = json!({"@type":"JobPosting","url":req.url,"title":full["title"],
                    "description":full["jd"],"datePosted":started,"validThrough":end});
                if id == 1 {
                    data["hiringOrganization"] = json!({"name":"合成科技"});
                }
                let j = feeds::extract_jobs(&req.url, &req.name, &data.to_string())?.remove(0);
                full["company"] = json!(j.company);
                full["jd"] = json!(j.jd);
                full["deadline"] = json!(j.deadline);
            }
            Ok(receipt(vec![full], false, 0, 1))
        },
        |_, _, _| panic!("禁止对登记站点展开关键词"),
        || {},
    )?;
    assert_eq!(calls, 11);
    v.records(|tx| {
        let p: Pool = load_row(tx, "pool")?;
        for id in 1..=10 {
            let link = format!("https://board.example.org/jobs/{id}");
            let x = &p.items[&link];
            let saved = catalog::evidence::lookup(tx, &detail::row(x, &link), &s.url)?.unwrap();
            let expected = match id {
                1 => "open",
                2 => "closed",
                8 => "expired",
                _ => "unknown",
            };
            assert_eq!(saved["quality"]["availability"], expected, "id={id}");
            assert_eq!(
                !saved["quality"]["verifiedAt"].as_str().unwrap().is_empty(),
                id <= 2
            );
            if matches!(id, 9 | 10) {
                assert!(x.failure.contains("招聘主体"));
                assert!(x.status_quote.is_empty());
                let job = valid_job(&link, x);
                let (_, q) =
                    ranking::assess(&job, x, &Rules::default(), &p.stamp, false, Some(&saved))
                        .unwrap();
                assert_eq!(q["needsRecheck"], true);
                assert!(q["questions"].to_string().contains("在招"));
            }
            if id == 1 {
                let job = valid_job(&link, x);
                let (_, q) =
                    ranking::assess(&job, x, &Rules::default(), &p.stamp, false, Some(&saved))
                        .unwrap();
                assert_eq!(q["availability"], "open");
                assert_eq!(q["needsRecheck"], false);
                assert_eq!(q["recommendationEnabled"], false);
                assert!(!q["questions"].to_string().contains("在招"));
                assert!(q["reasons"].to_string().contains("主推荐尚未启用"));
                assert_ne!(q["state"], "recommended");
                assert!(q["evidence"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|e| e["field"] == "availability" && e["quote"] == "职位状态：开放申请"));
            }
        }
        assert!(draft_keys(tx)?.is_empty());
        Ok(())
    })
}
