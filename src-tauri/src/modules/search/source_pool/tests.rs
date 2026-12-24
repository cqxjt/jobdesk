//! Only synthetic receipts and a temporary, locally encrypted database.
use super::*;
use crate::{contracts::source_v1::Page, vault::Vault};

fn fixture() -> (tempfile::TempDir, Vault) {
    let dir = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(dir.path()).unwrap();
    vault.records(super::super::init).unwrap();
    (dir, vault)
}

fn example(url: &str) -> Source {
    let mut row = Source::make(&json!({"name":"样例机器人","url":url})).unwrap();
    row.verified = true;
    row.enabled = true;
    row.last_success = "2026-12-24 09:00:00".into();
    row
}

fn page(offset: u64, total: u64, ids: &[u64]) -> Output {
    Output {
        authoritative: true,
        discovered: vec![],
        next: String::new(),
        page: Page {
            jobs: ids.iter().map(|id| json!({
                "company":"样例机器人", "title":"公开产品岗位", "external_id":id.to_string(),
                "source":format!("https://fixture.jobs.feishu.cn/campus/position/{id}/detail"),
                "jd":"负责整理用户需求。任职要求为中文表达清晰。"
            })).collect(),
            offset, total, scope:"样例校招".into(), missing:0,
        },
    }
}

fn optional(tx: &Records, s: &Source) -> Res<Target> {
    s.save(tx)?;
    let t = targets(tx)?.into_iter().find(|t| t.id == s.id).unwrap();
    assert!(!t.enabled);
    set_enabled(tx, &t.name, true)?;
    plan(tx)?
        .into_iter()
        .find(|t| t.id == s.id)
        .ok_or_else(|| "缺少可选来源".into())
}

#[test]
fn unified_inventory_counts_entrances_not_jobs_or_approvals() -> Res<()> {
    let (_td, mut v) = fixture();
    v.records(|tx| {
        let data = coverage(tx, "")?;
        let inv = &data["inventory"];
        assert_eq!(inv["legacy"], 23);
        assert_eq!(inv["preset"], 25);
        assert_eq!(inv["candidate"], 147);
        assert_eq!(inv["distinctEntries"], 172);
        assert_eq!(inv["legacyPresetOverlap"], 5);
        assert_eq!(inv["legacyCandidateOverlap"], 18);
        assert_eq!(data["verified"], 0);
        assert_eq!(data["authRequired"], 2);
        assert!(data["suitable"].is_null());
        assert_eq!(data["pilot"]["companies"], 30);
        for tier in ["央国企", "大厂与科技企业", "科技中小企业"] {
            assert_eq!(data["pilot"]["tiers"][tier]["companies"], 10);
            assert_eq!(data["pilot"]["tiers"][tier]["verified"], 0);
        }
        assert_eq!(plan(tx)?.len(), 23);
        assert!(plan(tx)?.iter().all(|s| s.legacy && s.page == 1));
        assert_eq!(coverage(tx, "unobserved")?["companies"], 22);
        assert_eq!(sources(tx)?.len(), 25);
        Ok(())
    })
}

#[test]
fn optional_daily_consent_is_independent_of_session_and_rechecked() -> Res<()> {
    let (_td, mut v) = fixture();
    v.records(|tx| {
        let mut s = example("https://fixture.jobs.feishu.cn/campus/");
        s.state = "candidate".into();
        s.save(tx)?;
        assert!(!targets(tx)?.iter().any(|x| x.id == s.id));
        s.state = "idle".into();
        s.verified = false;
        s.save(tx)?;
        assert!(!targets(tx)?.iter().any(|x| x.id == s.id));
        s.verified = true;
        let t = optional(tx, &s)?;
        assert_eq!(t.driver, "jobdesk.source.feishu");
        assert_eq!(t.request().name, s.name);
        let sibling = optional(tx, &example("https://fixture.jobs.feishu.cn/social/"))?;
        assert_eq!(t.company_id, sibling.company_id);
        assert_ne!(t.name, sibling.name);
        assert!(claim(tx, &t, "batch")?);
        assert!(!claim(tx, &t, "batch")?);
        let mut timer = vec![s.clone()];
        retain_scheduled(tx, &mut timer)?;
        assert!(timer.is_empty());
        set_enabled(tx, &t.name, false)?;
        assert!(record(tx, &t, "batch", Ok(&page(0, 1, &[1]))).is_err());
        assert!(!claim(tx, &t, "late")?);
        assert!(sources(tx)?.iter().find(|x| x.id == s.id).unwrap().enabled);
        Ok(())
    })
}

#[test]
fn complete_empty_partial_failed_and_paused_are_distinct() -> Res<()> {
    let (_td, mut v) = fixture();
    v.records(|tx| {
        let s = example("https://fixture.jobs.feishu.cn/campus/");
        let t = optional(tx, &s)?;
        assert!(claim(tx, &t, "a")?);
        record(tx, &t, "a", Ok(&page(0, 0, &[])))?;
        let c = coverage(tx, "a")?;
        assert_eq!(c["empty"], 1);
        assert_eq!(c["verified"], 1);
        assert_eq!(coverage(tx, "b")?["empty"], 0);
        let t = plan(tx)?.into_iter().find(|x| x.id == s.id).unwrap();
        assert!(claim(tx, &t, "b")?);
        record(tx, &t, "b", Ok(&page(0, 3, &[1, 2])))?;
        let c = coverage(tx, "b")?;
        assert_eq!(c["partial"], 1);
        assert_eq!(c["withJobs"], 1);
        assert_eq!(c["verified"], 0);
        let next = plan(tx)?.into_iter().find(|x| x.id == s.id).unwrap();
        assert_eq!(next.request().page, 2);
        assert!(!claim(tx, &next, "b")?);
        assert!(claim(tx, &next, "c")?);
        assert!(record(tx, &next, "c", Ok(&page(2, 3, &[2]))).is_err());
        assert_eq!(coverage(tx, "c")?["failed"], 1);
        assert!(!plan(tx)?.iter().any(|x| x.id == s.id));
        set_enabled(tx, &next.name, true)?;
        let retry = plan(tx)?.into_iter().find(|x| x.id == s.id).unwrap();
        assert_eq!(retry.page, 1);
        assert!(claim(tx, &retry, "d")?);
        record(tx, &retry, "d", Err("HTTP 429 token=private"))?;
        let c = coverage(tx, "d")?;
        assert_eq!(c["paused"], 1);
        assert!(!c.to_string().contains("private"));
        assert!(!plan(tx)?.iter().any(|x| x.id == s.id));
        Ok(())
    })
}

#[test]
fn alias_exit_never_spreads_across_shared_hosts_or_subsidiaries() -> Res<()> {
    let (_td, mut v) = fixture();
    v.records(|tx| {
        let index = |tx: &Records| lifecycle::Index::read(tx);
        let a = "https://sokon.zhiye.com/campus/jobs";
        lifecycle::handle(
            tx,
            &json!({"op":"search_lifecycle","name":"赛力斯","phase":"blocked"}),
        )?;
        let i = index(tx)?;
        assert!(blocked(&i, "塞力斯", a));
        assert!(blocked(&i, "赛力斯集团股份有限公司", ""));
        assert!(!blocked(
            &i,
            "塞力斯",
            "https://other.zhiye.com/campus/jobs"
        ));
        assert!(!blocked(&i, "赛力斯子公司", "https://other.zhiye.com/"));
        assert_eq!(
            company_id("塞力斯", a),
            company_id("赛力斯", "https://sokon.zhiye.com/")
        );
        assert_ne!(
            company_id("塞力斯", "https://other.zhiye.com/"),
            company_id("赛力斯", a)
        );
        assert_ne!(
            company_id(
                "惠州市德赛西威汽车",
                "https://desaysv.zhiye.com/campus/jobs"
            ),
            company_id("德赛西威", "https://yesv-desaysv.jobs.feishu.cn/campus")
        );
        assert_eq!(
            company_id("腾讯校招", "https://join.qq.com/"),
            company_id("腾讯", "https://careers.tencent.com/")
        );
        revoke_blocked(tx)?;
        lifecycle::handle(
            tx,
            &json!({"op":"search_lifecycle","name":"赛力斯","phase":"active"}),
        )?;
        assert!(!plan(tx)?.iter().any(|t| t.name == "赛力斯"));
        set_enabled(tx, "赛力斯", true)?;
        assert!(plan(tx)?.iter().any(|t| t.name == "赛力斯"));
        Ok(())
    })
}

#[test]
fn checkpoint_reopens_without_replaying_a_batch_or_claiming_a_full_listing() -> Res<()> {
    let (td, mut v) = fixture();
    let s = example("https://fixture.jobs.feishu.cn/campus/");
    v.records(|tx| {
        let t = optional(tx, &s)?;
        assert!(claim(tx, &t, "first")?);
        record(tx, &t, "first", Ok(&page(0, 3, &[1, 2])))
    })?;
    drop(v);
    let mut reopened = Vault::open(td.path())?;
    reopened.records(|tx| {
        let second = plan(tx)?.into_iter().find(|t| t.id == s.id).unwrap();
        assert_eq!(second.page, 2);
        assert!(!claim(tx, &second, "first")?);
        assert!(claim(tx, &second, "second")?);
        record(tx, &second, "second", Ok(&page(2, 3, &[3])))?;
        let c = coverage(tx, "second")?;
        assert_eq!(c["verified"], 0);
        assert_eq!(c["partial"], 1);
        let completed = State::load(tx, &s.id)?;
        assert!(completed.cycle_complete);
        assert_eq!(
            plan(tx)?.into_iter().find(|t| t.id == s.id).unwrap().page,
            1
        );
        assert!(record(tx, &second, "second", Ok(&page(2, 3, &[3]))).is_err());
        Ok(())
    })
}

#[test]
fn manual_platforms_and_untrusted_continuations_never_enter_the_daily_plan() -> Res<()> {
    let (_dir, mut v) = fixture();
    v.records(|tx| {
        for host in [
            "m.zhipin.com",
            "jobs.zhaopin.com",
            "jobs.51job.com",
            "liepin.com",
            "lagou.com",
            "www.nowcoder.com",
            "www.shixiseng.com",
            "www.51job.com.cn",
        ] {
            example(&format!("https://{host}/positions")).save(tx)?;
        }
        assert_eq!(targets(tx)?.len(), 23);
        assert_eq!(coverage(tx, "")?["authRequired"], 10);
        let s = example("https://app.mokahr.com/campus-recruitment/example/123");
        let t = optional(tx, &s)?;
        let mut out = page(0, 0, &[]);
        out.authoritative = false;
        out.next = format!("{}?page=2", s.url);
        assert!(claim(tx, &t, "static")?);
        record(tx, &t, "static", Ok(&out))?;
        assert_eq!(coverage(tx, "static")?["empty"], 0);
        let next = plan(tx)?.into_iter().find(|t| t.id == s.id).unwrap();
        assert_eq!(next.request().next, out.next);
        out.next = "https://app.mokahr.com/campus-recruitment/another/123?page=3".into();
        assert!(claim(tx, &next, "bad")?);
        assert!(record(tx, &next, "bad", Ok(&out)).is_err());
        assert_eq!(coverage(tx, "bad")?["verified"], 0);
        assert!(!plan(tx)?.iter().any(|t| t.id == s.id));
        Ok(())
    })
}

#[test]
fn session_first_and_repeated_timer_claims_do_not_run_twice() -> Res<()> {
    let (_dir, mut v) = fixture();
    v.records(|tx| {
        let s = example("https://fixture.jobs.feishu.cn/campus/");
        let t = optional(tx, &s)?;
        let mut slots = vec![s.clone(), s];
        retain_scheduled(tx, &mut slots)?;
        assert_eq!(slots.len(), 1);
        assert!(!claim(tx, &t, "daily-late")?);
        retain_scheduled(tx, &mut slots)?;
        assert!(slots.is_empty());
        assert!(!plan(tx)?.iter().any(|row| row.id == t.id));
        Ok(())
    })
}

#[test]
fn reactivation_of_a_driver_never_restores_daily_consent() -> Res<()> {
    let (_dir, mut v) = fixture();
    v.records(|tx| {
        let s = example("https://fixture.jobs.feishu.cn/campus/");
        let t = optional(tx, &s)?;
        assert!(claim(tx, &t, "in-flight")?);
        let id = "jobdesk.source.feishu";
        extensions::update(
            tx,
            &json!({"op":"search_extension_set","id":id,"enabled":false,"revision":0}),
        )?;
        revoke_blocked(tx)?;
        assert!(set_enabled(tx, &t.name, true).is_err());
        extensions::update(
            tx,
            &json!({"op":"search_extension_restore","id":id,"revision":1}),
        )?;
        assert!(!plan(tx)?.iter().any(|row| row.id == t.id));
        set_enabled(tx, &t.name, true)?;
        assert!(record(tx, &t, "in-flight", Ok(&page(0, 1, &[1]))).is_err());
        revoke_all(tx)?;
        assert!(plan(tx)?.is_empty());
        Ok(())
    })
}

#[test]
fn ordinary_failures_back_off_while_retaining_the_network_checkpoint() -> Res<()> {
    let (_dir, mut v) = fixture();
    v.records(|tx| {
        let s = example("https://fixture.jobs.feishu.cn/campus/");
        let t = optional(tx, &s)?;
        assert!(claim(tx, &t, "first")?);
        record(tx, &t, "first", Ok(&page(0, 3, &[1, 2])))?;
        for n in 1..=3 {
            let t = plan(tx)?.into_iter().find(|t| t.id == s.id).unwrap();
            assert_eq!(t.page, 2);
            let stamp = format!("retry-{n}");
            assert!(claim(tx, &t, &stamp)?);
            record(tx, &t, &stamp, Err("网络读取超时"))?;
            let mut state = State::load(tx, &s.id)?;
            assert_eq!(state.failures, n);
            assert_eq!(state.paused, n == 3);
            assert_eq!(state.retry_at > Local::now().timestamp(), n < 3);
            assert!(!plan(tx)?.iter().any(|x| x.id == s.id));
            state.retry_at = 0;
            state.save(tx, &s.id)?;
        }
        assert!(!plan(tx)?.iter().any(|x| x.id == s.id));
        Ok(())
    })
}

#[test]
fn additional_companies_rotate_without_counting_two_portals_as_two_employers() -> Res<()> {
    let (_dir, mut v) = fixture();
    v.records(|tx| {
        for i in 0..12 {
            let mut s = example(&format!("https://example-{i}.jobs.feishu.cn/campus/"));
            s.name = format!("虚构企业{i}");
            s.save(tx)?;
        }
        for t in targets(tx)?.into_iter().filter(|t| !t.legacy) {
            set_enabled(tx, &t.name, true)?;
        }
        let first = plan(tx)?;
        assert_eq!(first.iter().filter(|t| t.legacy).count(), 23);
        assert_eq!(
            first
                .iter()
                .map(|t| &t.company_id)
                .collect::<HashSet<_>>()
                .len(),
            30
        );
        let mut ids = HashSet::new();
        for t in first.iter().filter(|t| !t.legacy) {
            assert!(claim(tx, t, "rotate-a")?);
            record(tx, t, "rotate-a", Ok(&page(0, 0, &[])))?;
            ids.insert(t.id.clone());
        }
        assert_eq!(ids.len(), 8);
        for t in plan(tx)?.into_iter().filter(|t| !t.legacy) {
            ids.insert(t.id);
        }
        assert_eq!(ids.len(), 12);
        Ok(())
    })
}

#[test]
fn a_relabelled_candidate_cannot_replace_the_pilot_employer() -> Res<()> {
    let (_dir, mut v) = fixture();
    v.records(|tx| {
        // Reproduce a label collision through the real registry: the same
        // tenant URL originally belongs to a different sampling-frame row.
        let mut row = example("https://sast.zhiye.com/campus/jobs");
        row.name = "腾讯".into();
        row.state = "complete".into();
        row.scope = "独立校招栏目".into();
        row.last_complete_scope = row.scope.clone();
        row.checked = 1;
        row.total = 1;
        row.save(tx)?;
        let c = coverage(tx, "")?;
        assert_eq!(c["pilot"]["companies"], 30);
        assert_eq!(c["pilot"]["tiers"]["央国企"]["companies"], 10);
        assert_eq!(c["pilot"]["verified"], 0);
        assert_eq!(c["inventory"]["identityConflicts"], 1);
        assert!(!targets(tx)?.iter().any(|t| t.id == row.id));
        let mut scheduled = vec![row];
        retain_scheduled(tx, &mut scheduled)?;
        assert!(scheduled.is_empty());
        Ok(())
    })
}
