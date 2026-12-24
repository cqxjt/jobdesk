use super::*;
use crate::{
    catalog::evidence::{self, Level},
    contracts::{
        jobs_v1::{Coverage, ObservedPage},
        source_v1::{Output, Request, VERSION},
    },
    public_search,
};
use std::{sync::atomic::AtomicBool, time::Duration};

type Rows = BTreeMap<String, Item>;

fn update(v: &mut Vault, msg: &str) -> Res<Settings> {
    v.records(|tx| {
        save(tx, "progress", &msg)?;
        load_row(tx, "settings")
    })
}

fn restricted(s: &str) -> bool {
    let lower = s.to_lowercase();
    [
        "登录",
        "验证",
        "禁止",
        "限制",
        "受阻",
        "受限",
        "拒绝",
        "跳转",
        "401",
        "403",
        "405",
        "429",
        "captcha",
        "login",
        "权限",
        "拦截",
        "access denied",
        "forbidden",
        "rate limit",
    ]
    .iter()
    .any(|w| lower.contains(w))
}

fn safe_error(error: &str) -> String {
    if restricted(error) {
        return "登录、验证、跳转或访问受限，已停止此入口".into();
    }
    if error.contains(['@', '=', '\n', '\r'])
        || error.contains("://")
        || error.chars().count() > 180
    {
        return "公开页面回执异常，需重新核对".into();
    }
    error.into()
}

fn active(v: &mut Vault, s: &Target) -> Res<bool> {
    if !v.secret("pin")?.is_empty() {
        return Err("已设置口令，停止读取".into());
    }
    v.records(|tx| {
        let f = Filters::read(tx)?;
        if f.cfg.paused {
            return Err("已暂停，保留上次结果".into());
        }
        Ok(f.targets
            .iter()
            .any(|t| t == s && !t.paused && !f.blocked(t)))
    })
}

fn decode(s: &Target, jobs: &[Value], term: &str) -> Res<(Rows, usize)> {
    let mut rows = BTreeMap::new();
    let mut skipped = 0;
    for raw in jobs {
        let item = match detail::parse(raw, &s.name, &s.url, term) {
            Ok(x) => x,
            Err(e) => {
                // An explicitly external Tencent listing remains outside the
                // automatic scope. Never follow its application URL.
                if raw["notes"]
                    .as_str()
                    .is_some_and(|x| x.contains("Workday 外部职位"))
                    && matches!(
                        s.driver.as_str(),
                        "jobdesk.source.tencent-campus" | "jobdesk.source.tencent-social"
                    )
                {
                    skipped += 1;
                    continue;
                }
                return Err(e);
            }
        };
        let url = get(raw, "source")?;
        let key = evidence::canonical_url(url)?;
        if rows.insert(key, (url.to_owned(), item)).is_some() {
            return Err("清单同页出现重复岗位链接".into());
        }
    }
    Ok((rows.into_values().collect(), skipped))
}

fn merge(rows: &mut Rows, more: Rows) -> Res<()> {
    let mut seen = rows
        .keys()
        .map(|u| evidence::canonical_url(u))
        .collect::<Res<HashSet<_>>>()?;
    for (u, item) in more {
        if seen.insert(evidence::canonical_url(&u)?) {
            rows.insert(u, item);
        }
    }
    Ok(())
}

fn allowed(tx: &Records, s: &Target, rows: &mut Rows) -> Res<()> {
    let f = Filters::read(tx)?;
    if f.cfg.paused || f.blocked(s) || !f.targets.iter().any(|t| t == s && t.enabled && !t.paused) {
        return Err("来源已停用或本轮已暂停".into());
    }
    rows.retain(|url, item| !f.excluded(url, item));
    Ok(())
}

fn observe(tx: &Records, s: &Target, stamp: &str, rows: &Rows) -> Res<()> {
    let source = hash(format!("daily|{}", s.url).as_bytes());
    let mut listing = Vec::new();
    let mut detail_rows = Vec::new();
    let mut failed = Vec::new();
    let mut open = Vec::new();
    let mut closed = Vec::new();
    for (url, x) in rows {
        if x.jd.trim().chars().count() < 4 {
            continue;
        }
        let raw = detail::row(x, url);
        let prior = evidence::lookup(tx, &raw, &s.url)?;
        if prior.as_ref().is_some_and(|p| {
            p["quality"]["state"] == "exited"
                || matches!(p["decision"].as_str(), Some("reject" | "dismiss"))
        }) {
            continue;
        }
        match x.level.as_str() {
            "official_open" if x.company == s.company && !x.status_quote.is_empty() => {
                open.push(raw)
            }
            "official_closed" if x.company == s.company && !x.status_quote.is_empty() => {
                closed.push(raw)
            }
            "detail" => detail_rows.push(raw),
            "read_failed" => failed.push(raw),
            _ => listing.push(raw),
        }
    }
    for (items, level) in [
        (listing, Level::Listing),
        (detail_rows, Level::Detail),
        (failed, Level::ReadFailed),
        (open, Level::OfficialOpen),
        (closed, Level::OfficialClosed),
    ] {
        if !items.is_empty() {
            evidence::ingest(
                tx,
                ObservedPage {
                    source: &source,
                    base: &s.url,
                    run: stamp,
                    items: &items,
                    coverage: Coverage::Observations,
                },
                level,
            )?;
        }
    }
    Ok(())
}

// Load only a specific public posting identified by a structured board. The
// same worker resolves its own manifest, DNS, origin, request and response
// limits. It cannot follow discovered links or issue application actions.
fn enrich(
    v: &mut Vault,
    s: &Target,
    rows: &mut Rows,
    site: &mut Site,
    read: &mut impl FnMut(&Request) -> Res<Output>,
    delay: &impl Fn(),
) -> Res<()> {
    if !matches!(
        s.driver.as_str(),
        "jobdesk.source.structured" | "jobdesk.source.moka"
    ) {
        return Ok(());
    }
    let mut targets: Vec<_> = rows
        .iter_mut()
        .filter(|(u, x)| **u != s.url && **u != s.next && x.level != "detail")
        .collect();
    targets.sort_by_key(|(_, x)| (!x.jd.is_empty() && !x.notes.contains("待核"), x.jd.len()));
    let n = targets.len();
    if n == 0 {
        return Ok(());
    }
    // A large structured board may repeat the same long list every day.
    // Rotate the bounded detail budget so later posts are also reached.
    targets.rotate_left(site.detail_offset % n);
    for (link, item) in targets.into_iter().take(10) {
        site.detail_offset = site.detail_offset.wrapping_add(1) % n;
        delay();
        if !active(v, s)? {
            return Err("来源已暂停，已停止补充详情".into());
        }
        let permitted = v.records(|tx| {
            let f = Filters::read(tx)?;
            Ok(!f.excluded(link, item) && f.policy.authorize(link).ok() == Some(s.driver.as_str()))
        })?;
        if !permitted {
            continue;
        }
        let req = Request {
            v: VERSION,
            name: detail::UNSTATED_COMPANY.into(),
            url: link.clone(),
            page: 1,
            next: String::new(),
        };
        let result = read(&req).and_then(|out| {
            if public_search::inventory().validate_coverage(link, &out)? {
                return Err("详情页不能替代清单".into());
            }
            detail::supplement(item, link, &out.page.jobs)
        });
        if let Err(e) = result {
            item.failure = safe_error(&e);
            item.level = "read_failed".into();
            site.error = item.failure.clone();
            if restricted(&site.error) {
                site.paused = true;
                break;
            }
        }
    }
    Ok(())
}

fn collect(
    v: &mut Vault,
    s: &Target,
    site: &mut Site,
    keys: &[String],
    read: &mut impl FnMut(&Request) -> Res<Output>,
    focus: &mut impl FnMut(&str, &str, &str) -> Res<Value>,
    delay: &impl Fn(),
) -> Res<(Output, Rows)> {
    let out = read(&s.request())?;
    let listing = public_search::inventory().validate_coverage(&s.url, &out)?;
    let (mut rows, skipped) = decode(s, &out.page.jobs, "")?;
    if skipped > 0 {
        site.error = format!("{skipped} 个外部岗位仅限人工核对，未跟随链接");
    }
    // Never widen campus to an all-category portal. If the one list page
    // already covers everything, extra keyword requests are redundant.
    if s.legacy
        && listing
        && !keys.is_empty()
        && (out.page.offset > 0 || out.page.total > out.page.jobs.len() as u64)
    {
        for n in 0..keys.len().min(2) {
            delay();
            if !active(v, s)? {
                return Err("已停止此来源的定向搜索".into());
            }
            let word = &keys[(site.offset + n) % keys.len()];
            let result = focus(&s.url, &s.company, word).and_then(|raw| {
                let jobs = raw["data"]["page"]["jobs"]
                    .as_array()
                    .ok_or("未返回定向清单")?;
                decode(s, jobs, word)
            });
            match result {
                Ok((hits, skipped)) => {
                    if skipped > 0 {
                        site.error = "外部职位需人工核对，未跟随链接".into();
                    }
                    site.terms.push((word.clone(), hits.len()));
                    merge(&mut rows, hits)?;
                }
                Err(e) => {
                    site.paused = restricted(&e);
                    site.error = safe_error(&e);
                    break;
                }
            }
        }
    }
    v.records(|tx| allowed(tx, s, &mut rows))?;
    if v.state.jobs.iter().any(finished) {
        rows.retain(|link, x| {
            let job = valid_job(link, x);
            !v.state
                .jobs
                .iter()
                .any(|old| finished(old) && same_post(old, &job))
        });
    }
    if !site.paused {
        enrich(v, s, &mut rows, site, read, delay)?;
    }
    Ok((out, rows))
}

fn finish(
    v: &mut Vault,
    s: &Target,
    stamp: &str,
    site: &Site,
    result: Res<(Output, Rows)>,
) -> Res<Rows> {
    let (out, mut rows) = match result {
        Ok(x) => x,
        Err(e) => {
            v.records(|tx| Ok(source_pool::record(tx, s, stamp, Err(&e))))??;
            return Err(e);
        }
    };
    // Advance the cursor and write observations atomically. If evidence cannot
    // be saved the success is rolled back and the same page remains due.
    let committed = v.records(|tx| {
        allowed(tx, s, &mut rows)?;
        if let Err(e) = source_pool::record(tx, s, stamp, Ok(&out)) {
            return Ok(Err(e));
        }
        observe(tx, s, stamp, &rows)?;
        if site.paused {
            source_pool::pause(tx, s, &site.error)?;
        }
        Ok(Ok(()))
    });
    match committed {
        Ok(Ok(())) => Ok(rows),
        Ok(Err(e)) => Err(e),
        Err(e) => {
            v.records(|tx| Ok(source_pool::record(tx, s, stamp, Err(&e))))??;
            Err(e)
        }
    }
}

pub(super) fn scan_with(
    v: &mut Vault,
    mut read: impl FnMut(&Request) -> Res<Output>,
    mut focus: impl FnMut(&str, &str, &str) -> Res<Value>,
    delay: impl Fn(),
) -> Res<()> {
    let (old, targets) = v.records(|tx| {
        init(tx)?;
        Ok((load_row::<Pool>(tx, "pool")?, source_pool::plan(tx)?))
    })?;
    let mut pool = Pool {
        stamp: now(),
        seen: old.seen,
        sites: old.sites,
        ..Default::default()
    };
    let terms: BTreeMap<String, Vec<String>> =
        serde_json::from_str(include_str!("terms.json")).map_err(|_| "定向关键词表无法读取")?;
    let default = terms.get("默认").ok_or("缺少公开关键词表")?;
    let mut succeeded = 0;
    let mut attempted = 0;
    let mut incomplete = false;
    for (i, s) in targets.iter().enumerate() {
        let cfg = update(
            v,
            &format!(
                "正在读取 {} / {} · {} · 第 {} 页",
                i + 1,
                targets.len(),
                s.name,
                s.page
            ),
        )?;
        if cfg.paused {
            return Err("已暂停，保留上次结果".into());
        }
        let site = pool.sites.entry(s.name.clone()).or_default();
        if site.paused || !active(v, s)? {
            continue;
        }
        if !v.records(|tx| source_pool::claim(tx, s, &pool.stamp))? {
            continue;
        }
        attempted += 1;
        let keys = terms.get(&s.name).unwrap_or(default);
        if !site.terms.is_empty() && !keys.is_empty() {
            site.offset = (site.offset + site.terms.len()) % keys.len();
        }
        *site = Site {
            at: now(),
            page: s.page,
            offset: site.offset,
            detail_offset: site.detail_offset,
            fail: site.fail,
            ..Default::default()
        };
        let result = collect(v, s, site, keys, &mut read, &mut focus, &delay);
        let result = if v.secret("pin")?.is_empty() {
            result
        } else {
            Err("已设置口令，未更新采集结果".into())
        };
        let rows = match finish(v, s, &pool.stamp, site, result) {
            Ok(rows) => rows,
            Err(e) => {
                site.fail = site.fail.saturating_add(1);
                site.paused = site.fail >= 3 || restricted(&e);
                site.msg = safe_error(&e);
                site.error = site.msg.clone();
                incomplete = true;
                delay();
                continue;
            }
        };
        succeeded += 1;
        incomplete |= !site.error.is_empty();
        site.count = rows.len();
        site.details = rows
            .values()
            .filter(|x| {
                matches!(
                    x.level.as_str(),
                    "detail" | "official_open" | "official_closed"
                )
            })
            .count();
        site.pending = site.count - site.details;
        site.fail = 0;
        site.ok = true;
        site.msg = format!(
            "第 {} 页及定向结果共 {} 条，独立详情 {} 条，待核 {} 条",
            s.page, site.count, site.details, site.pending
        );
        for (u, mut item) in rows {
            item.last = pool.stamp.clone();
            let id = hash(u.as_bytes());
            if pool.seen.insert(id) {
                item.first = pool.stamp.clone();
            } else if let Some(prior) = old.items.get(&u) {
                item.first = prior.first.clone();
                item.changed = detail::row(&item, &u) != detail::row(prior, &u);
            }
            pool.items
                .entry(u)
                .and_modify(|old| {
                    if old.level != "detail" && item.level == "detail" {
                        item.first.clone_from(&old.first);
                        *old = item.clone();
                    }
                })
                .or_insert(item);
        }
        delay();
    }
    if attempted == 0 {
        update(v, "当前没有已授权且到期的入口，保留上次结果")?;
        return Ok(());
    }
    if succeeded == 0 || pool.items.is_empty() && incomplete {
        // Keep the prior visible result and report this attempt separately.
        v.records(|tx| {
            let mut visible: Pool = load_row(tx, "pool")?;
            visible.sites = pool.sites;
            save(tx, "pool", &visible)?;
            save(tx, "attempt", &pool.stamp)
        })?;
        return Err("本轮未取得可用结果，已保留上次岗位，请核对入口记录".into());
    }
    if !v.secret("pin")?.is_empty() {
        return Err("已设置口令，未更新结果".into());
    }
    pool.end = now();
    publish(v, &pool, &BTreeMap::new())
}

/// The scheduled path runs before Tauri initializes the desktop or its single-instance plugin.
pub fn run(dir: &Path, scheduled: bool) -> Res<()> {
    if !dir.join("desk.sqlite3").is_file() {
        return Err("未找到工作台资料".into());
    }
    let _lock = acquire(dir)?;
    let mut v = Vault::open(dir)?;
    if !v.secret("pin")?.is_empty() {
        return Err("已设置口令，无法在后台搜岗".into());
    }
    let cfg: Settings = v.records(|tx| {
        init(tx)?;
        load_row(tx, "settings")
    })?;
    if cfg.paused || scheduled && !cfg.scheduled {
        return Ok(());
    }
    let result = scan_with(
        &mut v,
        |request| public_search::read_page(request, &AtomicBool::new(false)),
        public_search::focus,
        || std::thread::sleep(Duration::from_millis(850)),
    );
    if let Err(msg) = &result {
        let _ = update(&mut v, msg);
    }
    result
}
