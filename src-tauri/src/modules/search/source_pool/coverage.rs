//! Never infer usable recruitment coverage from candidate count, adapter
//! availability, a successful probe, or a different daily batch.
use super::*;

#[derive(Default)]
struct Employer {
    entries: u64,
    complete: u64,
    with_jobs: bool,
    partial: bool,
    failed: bool,
    paused: bool,
}

#[derive(Default)]
struct Counts(BTreeMap<String, Employer>);

impl Counts {
    fn add(&mut self, id: &str, status: &str, read: u64) {
        let e = self.0.entry(id.to_owned()).or_default();
        e.entries += 1;
        e.with_jobs |= read > 0;
        match status {
            "complete" | "empty" => e.complete += 1,
            "partial" | "reading" => e.partial = true,
            "failed" => e.failed = true,
            "paused" => e.paused = true,
            _ => {}
        }
    }

    fn summary(&self) -> Value {
        let mut entries = 0;
        let (
            mut verified,
            mut empty,
            mut with_jobs,
            mut partial,
            mut failed,
            mut paused,
            mut unverified,
        ) = (0, 0, 0, 0, 0, 0, 0);
        for e in self.0.values() {
            entries += e.entries;
            with_jobs += usize::from(e.with_jobs);
            // Every selected portal for this company must be complete.
            if e.complete == e.entries {
                verified += 1;
                empty += usize::from(!e.with_jobs);
            } else if e.partial || e.complete > 0 || e.with_jobs {
                partial += 1;
            } else if e.failed {
                failed += 1;
            } else if e.paused {
                paused += 1;
            } else {
                unverified += 1;
            }
        }
        json!({"entries":entries,"companies":self.0.len(),"verified":verified,"withJobs":with_jobs,
            "suitable":null,"empty":empty,"partial":partial,"failed":failed,
            "paused":paused,"unverified":unverified})
    }
}

fn registered(s: &Source) -> (&'static str, u64) {
    if s.state == "failed" {
        return ("failed", 0);
    }
    if s.state == "blocked" || s.state == "paused" {
        return ("paused", 0);
    }
    if s.state == "complete"
        && s.verified
        && !s.last_success.is_empty()
        && !s.scope.is_empty()
        && s.scope == s.last_complete_scope
        && s.checked == s.total
    {
        return (if s.total == 0 { "empty" } else { "complete" }, s.checked);
    }
    if matches!(s.state.as_str(), "partial" | "ready" | "running") {
        return ("partial", s.checked);
    }
    ("unverified", 0)
}

fn platform(url: &str) -> Option<&'static str> {
    let u = url::Url::parse(url).ok()?;
    let host = u.domain()?.trim_end_matches('.');
    [
        ("boss", &["zhipin.com", "bosszhipin.com"][..]),
        ("zhaopin", &["zhaopin.com", "zhaopin.cn"]),
        ("51job", &["51job.com", "51job.com.cn", "51job.cn"]),
        ("liepin", &["liepin.com", "liepin.cn"]),
        ("lagou", &["lagou.com", "lagou.cn"]),
        ("nowcoder", &["nowcoder.com", "nowcoder.net"]),
        ("shixiseng", &["shixiseng.com", "shixiseng.cn"]),
    ]
    .into_iter()
    .find_map(|(id, domains)| {
        domains
            .iter()
            .any(|d| host == *d || host.strip_suffix(*d).is_some_and(|s| s.ends_with('.')))
            .then_some(id)
    })
}

pub(in super::super) fn coverage(tx: &Records, stamp: &str) -> Res<Value> {
    let book = Registry::read(tx)?;
    let daily = !stamp.is_empty();
    let mut total = Counts::default();
    let mut pilot = Counts::default();
    let mut tiers = BTreeMap::<String, Counts>::new();
    let mut channels = BTreeMap::<String, Counts>::new();
    let mut sites = Vec::new();
    let mut platforms = Vec::new();
    let mut employers = HashSet::new();
    let mut registered_count = 0;
    let mut candidate_only = 0;
    for (id, e) in &book.rows {
        let s = e.source();
        registered_count += usize::from(e.registered.is_some());
        candidate_only +=
            usize::from(e.candidate && !e.legacy && !e.preset && e.registered.is_none());
        if let Some(channel) = platform(&s.url) {
            if e.registered.is_some() || e.preset {
                platforms.push(json!({"channel":channel,"mode":"authorizedVisiblePage",
                    "status":"authRequired","automatic":false,"verifiedPages":null}));
            }
            continue;
        }
        let company = company_id(&s.name, &s.url);
        employers.insert(company.clone());
        if !e.legacy && e.registered.is_none() && e.tier.is_empty() {
            continue;
        }
        let state = State::load(tx, id)?;
        let selected = if daily {
            e.legacy || state.enabled == Some(true) || state.stamp == stamp
        } else {
            e.registered.is_some()
        };
        let (status, read) = if e.conflict {
            ("unverified", 0)
        } else if e.forbidden(&book) {
            ("paused", 0)
        } else if !daily {
            e.registered.as_ref().map_or(("unverified", 0), registered)
        } else if state.stamp == stamp && !state.status.is_empty() {
            (state.status.as_str(), state.read)
        } else if state.paused || state.enabled == Some(false) {
            ("paused", 0)
        } else {
            ("unverified", 0)
        };
        if !e.tier.is_empty() {
            pilot.add(&company, status, read);
            tiers
                .entry(e.tier.clone())
                .or_default()
                .add(&company, status, read);
        }
        if !selected {
            continue;
        }
        total.add(&company, status, read);
        let route = public_search::inventory().route(&s.url).unwrap_or("manual");
        channels
            .entry(route.to_owned())
            .or_default()
            .add(&company, status, read);
        let mut site = json!({"id":id,"companyId":company,"driver":route,"tier":e.tier,
            "status":status,"read":read,"legacy":e.legacy,"registered":e.registered.is_some(),
            "candidateOrigin":e.candidate,"identityConflict":e.conflict});
        if daily {
            site["attemptedPage"] = json!((state.stamp == stamp).then_some(state.attempted_page));
            site["nextPage"] = json!(state.cursor.page.max(1));
            site["retryAt"] = json!((state.retry_at > 0).then_some(state.retry_at));
            site["reason"] = json!(state.reason);
            site["cycleComplete"] = json!(state.stamp == stamp && state.cycle_complete);
        }
        sites.push(site);
    }
    let count = |predicate: fn(&Entry) -> bool| book.rows.values().filter(|e| predicate(e)).count();
    let summarize = |map: BTreeMap<String, Counts>| {
        map.into_iter()
            .map(|(k, v)| (k, v.summary()))
            .collect::<BTreeMap<_, _>>()
    };
    let mut result = total.summary();
    result["scope"] = json!(if daily { "daily" } else { "registered" });
    result["authRequired"] = json!(platforms.len());
    result["platforms"] = json!(platforms);
    result["sites"] = json!(sites);
    result["channels"] = json!(summarize(channels));
    result["inventory"] = json!({
        "legacy":count(|e|e.legacy),"preset":count(|e|e.preset),"candidate":count(|e|e.candidate),
        "registered":registered_count,"distinctEntries":book.rows.len(),"candidateOnly":candidate_only,
        "identityConflicts":count(|e|e.conflict),
        "employerKeys":employers.len(),"legacyPresetOverlap":count(|e|e.legacy && e.preset),
        "legacyCandidateOverlap":count(|e|e.legacy && e.candidate)
    });
    result["pilot"] = pilot.summary();
    result["pilot"]["tiers"] = json!(summarize(tiers));
    result["pilot"]["classification"] = "samplingCandidates".into();
    Ok(result)
}
