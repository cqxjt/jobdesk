//! Daily feed. A private search snapshot lives beside the catalog, not in the formal job list.
//! The Windows task uses the same binary, preferences, encrypted records and document worker.
use super::{catalog, extensions, lifecycle, source_pool, sql, Host, Policy};
use crate::{
    documents,
    domain::*,
    feeds,
    vault::{Records, Vault},
};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use detail::link_allowed;
use rusqlite::{params, OptionalExtension};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{json, Value};
use source_pool::Target;
use std::{
    collections::{BTreeMap, HashSet},
    fs::OpenOptions,
    os::windows::fs::OpenOptionsExt,
    path::Path,
};
mod detail;
mod ranking;
mod runner;
pub use runner::run;
#[cfg(test)]
mod tests;

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct Settings {
    paused: bool,
    scheduled: bool,
    disabled: HashSet<String>,
    ignored: BTreeMap<String, String>,
    ignored_links: BTreeMap<String, String>,
}
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Pool {
    stamp: String,
    end: String,
    items: BTreeMap<String, Item>,
    sites: BTreeMap<String, Site>,
    seen: HashSet<String>,
}
#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default)]
struct Site {
    at: String,
    msg: String,
    ok: bool,
    count: usize,
    error: String,
    fail: usize,
    paused: bool,
    terms: Vec<(String, usize)>,
    offset: usize,
    page: u32,
    detail_offset: usize,
    details: usize,
    pending: usize,
}
#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default)]
struct Item {
    name: String,
    company: String,
    base: String,
    external_id: String,
    notes: String,
    level: String,
    status_quote: String,
    observed: String,
    failure: String,
    changed: bool,
    title: String,
    city: String,
    batch: String,
    pay: String,
    jd: String,
    source_date: String,
    deadline: String,
    first: String,
    last: String,
    term: String,
}
#[derive(Serialize, Deserialize, Default)]
struct Rank {
    grade: String,
    why: Vec<String>,
    risk: Vec<String>,
    score: i32,
}
struct Candidate<'a> {
    id: String,
    item: &'a Item,
    job: Job,
    rank: Rank,
    quality: Value,
    known: Option<String>,
    draft: String,
}
impl Candidate<'_> {
    fn main(&self) -> bool {
        self.quality["state"] == "recommended" && self.known.is_none()
    }
}
fn init(tx: &Records) -> Res<()> {
    lifecycle::init(tx)?;
    extensions::init(tx)?;
    catalog::init(tx)?;
    tx.db
        .execute_batch(
            "CREATE TABLE IF NOT EXISTS daily_v1(id TEXT PRIMARY KEY,data BLOB NOT NULL)",
        )
        .map_err(sql)
}
fn load_row<T: Default + DeserializeOwned>(tx: &Records, k: &str) -> Res<T> {
    let raw: Option<Vec<u8>> = tx
        .db
        .query_row("SELECT data FROM daily_v1 WHERE id=?1", [k], |r| r.get(0))
        .optional()
        .map_err(sql)?;
    match raw {
        Some(data) => tx.read(&format!("daily:v1:{k}"), &data),
        None => Ok(T::default()),
    }
}
fn save(tx: &Records, k: &str, v: &impl Serialize) -> Res<()> {
    let raw = tx.seal(&format!("daily:v1:{k}"), v)?;
    tx.db.execute("INSERT INTO daily_v1(id,data) VALUES(?1,?2) ON CONFLICT(id) DO UPDATE SET data=excluded.data",params![k,raw]).map_err(sql)?;
    Ok(())
}
fn browser_name(n: &str) -> &str {
    if n == "腾讯校招" {
        "腾讯"
    } else {
        n
    }
}
fn valid_job(u: &str, x: &Item) -> Job {
    Job {
        company: if x.company.is_empty() {
            browser_name(&x.name).into()
        } else {
            x.company.clone()
        },
        notes: x.notes.clone(),
        title: x.title.clone(),
        source: u.into(),
        city: x.city.clone(),
        batch: x.batch.clone(),
        jd: x.jd.clone(),
        source_date: x.source_date.clone(),
        deadline: x.deadline.clone(),
        pay: x.pay.clone(),
        channel: "web".into(),
        origin: "每日搜岗 · 公开资料待核实".into(),
        ..Default::default()
    }
}
fn finished(job: &Job) -> bool {
    job.archived
        || !job.confirmed.is_empty()
        || !job.pending.is_empty()
        || matches!(
            job.stage.as_str(),
            "已拒绝"
                | "已撤回"
                | "流程结束"
                | "未通过"
                | "已投递"
                | "已投"
                | "已申请"
                | "面试中"
                | "笔试中"
                | "已录用"
        )
}

fn same_post(old: &Job, job: &Job) -> bool {
    old.source == job.source
        || old.duplicate(job)
        || (!old.source.is_empty()
            && catalog::evidence::canonical_url(&old.source).is_ok_and(|link| {
                catalog::evidence::canonical_url(&job.source).as_ref() == Ok(&link)
            }))
}

struct Filters {
    targets: Vec<Target>,
    policy: Policy,
    evidence: BTreeMap<String, Value>,
    index: lifecycle::Index,
    exited: HashSet<String>,
    cfg: Settings,
}
impl Filters {
    fn read(tx: &Records) -> Res<Self> {
        init(tx)?;
        Ok(Self {
            targets: source_pool::targets(tx)?,
            policy: Policy::read(tx)?,
            evidence: BTreeMap::new(),
            index: lifecycle::Index::read(tx)?,
            exited: catalog::daily_exits(tx)?
                .into_iter()
                .map(|u| catalog::evidence::canonical_url(&u).unwrap_or(u))
                .collect(),
            cfg: load_row(tx, "settings")?,
        })
    }
    fn blocked(&self, s: &Target) -> bool {
        !s.enabled
            || self.cfg.disabled.contains(&s.name)
            || self.policy.authorize(&s.url).ok() != Some(s.driver.as_str())
            || source_pool::blocked(&self.index, &s.company, &s.url)
            || source_pool::blocked(&self.index, &s.name, &s.url)
    }
    fn excluded(&self, url: &str, x: &Item) -> bool {
        self.cfg.ignored.contains_key(&hash(url.as_bytes()))
            || catalog::evidence::canonical_url(url).is_ok_and(|u| {
                self.exited.contains(&u) || self.cfg.ignored_links.values().any(|v| v == &u)
            })
            || source_pool::blocked(&self.index, browser_name(&x.name), url)
            || (!x.company.is_empty() && source_pool::blocked(&self.index, &x.company, url))
    }
    fn current(&mut self, tx: &Records, pool: &Pool) -> Res<()> {
        for (url, x) in &pool.items {
            if x.base.is_empty() || x.jd.is_empty() || self.excluded(url, x) {
                continue;
            }
            if let Some(v) = catalog::evidence::lookup(tx, &detail::row(x, url), &x.base)? {
                self.evidence.insert(url.clone(), v);
            }
        }
        Ok(())
    }
}
fn candidates<'a>(pool: &'a Pool, s: &Workspace, f: &Filters) -> Res<Vec<Candidate<'a>>> {
    let mut rows = vec![];
    let basis = hash(&serde_json::to_vec(&s.owner).map_err(|_| "简历资料不可用")?);
    for (url, x) in &pool.items {
        let Some(source) = f
            .targets
            .iter()
            .find(|b| b.name == x.name && (b.url == x.base || x.base.is_empty() && b.legacy))
        else {
            continue;
        };
        if (!pool.stamp.is_empty() && x.last != pool.stamp)
            || matches!(x.term.as_str(), "售前" | "解决方案")
            || f.blocked(source)
            || !link_allowed(url, &source.url)
            || f.excluded(url, x)
        {
            continue;
        }
        let id = hash(url.as_bytes());
        let job = valid_job(url, x);
        let mut known = None;
        let mut hidden = false;
        for old in &s.jobs {
            if same_post(old, &job) {
                if finished(old) {
                    hidden = true;
                    break;
                }
                known = Some(old.id.clone());
            }
        }
        if hidden {
            continue;
        }
        let Some((rank, quality)) = ranking::assess(
            &job,
            x,
            &s.rules,
            &pool.stamp,
            known.is_some(),
            f.evidence.get(url),
        ) else {
            continue;
        };
        let draft = format!(
            "word:{}",
            hash(
                json!([basis, id, x.title, x.city, x.jd])
                    .to_string()
                    .as_bytes()
            )
        );
        rows.push(Candidate {
            id,
            item: x,
            job,
            rank,
            quality,
            known,
            draft,
        });
    }
    rows.sort_by(|a, b| {
        b.rank
            .score
            .cmp(&a.rank.score)
            .then_with(|| b.item.source_date.cmp(&a.item.source_date))
            .then_with(|| a.job.title.cmp(&b.job.title))
    });
    // Different posting IDs (including branch and batch specific openings)
    // are retained even when the descriptions are identical.
    let mut seen = HashSet::new();
    rows.retain(|r| seen.insert(r.quality["catalogId"].as_str().unwrap_or(&r.id).to_owned()));
    Ok(rows)
}
fn acquire(path: &Path) -> Res<std::fs::File> {
    OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .share_mode(0)
        .open(path.join("daily.lck"))
        .map_err(|_| "每日搜岗正在运行或目录暂不可用".into())
}
fn running(path: &Path) -> bool {
    acquire(path).is_err()
}

fn draft_keys(tx: &Records) -> Res<HashSet<String>> {
    let mut st = tx
        .db
        .prepare("SELECT id FROM daily_v1 WHERE id LIKE 'word:%'")
        .map_err(sql)?;
    let keys = st
        .query_map([], |r| r.get(0))
        .map_err(sql)?
        .collect::<Result<_, _>>()
        .map_err(sql)?;
    Ok(keys)
}
fn publish(v: &mut Vault, pool: &Pool, originals: &BTreeMap<String, String>) -> Res<()> {
    let (filters, keys) = v.records(|tx| {
        let mut f = Filters::read(tx)?;
        f.current(tx, pool)?;
        Ok((f, draft_keys(tx)?))
    })?;
    let rows = candidates(pool, &v.state, &filters)?;
    let mut docs = vec![];
    let mut errors = 0;
    for c in rows
        .iter()
        .filter(|c| originals.contains_key(&c.job.source) || (originals.is_empty() && c.main()))
        .take(if originals.is_empty() {
            4
        } else {
            originals.len()
        })
    {
        if keys.contains(&c.draft) {
            continue;
        }
        let raw = if let Some(original) = originals.get(&c.job.source) {
            let bytes = B64.decode(original).map_err(|_| "原始草稿无法解码")?;
            if bytes.len() > 4_000_000 || !bytes.starts_with(b"PK\x03\x04") {
                return Err("原稿格式错误".into());
            }
            documents::docx_text(&bytes)?;
            bytes
        } else {
            let owner = &v.state.owner;
            if owner.header.trim().is_empty()
                || owner.education.trim().is_empty()
                || owner.projects.trim().is_empty()
            {
                continue;
            }
            let text = documents::draft_text(owner, &c.job);
            match documents::docx(&text) {
                Ok(x) => x,
                Err(_) => {
                    errors += 1;
                    continue;
                }
            }
        };
        docs.push((c, B64.encode(raw)));
    }
    if !originals.is_empty() && docs.len() != originals.len() {
        return Err("原稿与岗位未一一匹配，已取消迁移".into());
    }
    v.records(|tx| {
        let cfg: Settings = load_row(tx, "settings")?;
        if cfg.paused {
            return Err("每日搜岗已暂停".into());
        }
        // Preserve the latest draft per posting when tomorrow's keywords rotate it out.
        if !docs.is_empty() {
            let mut archive: Pool = load_row(tx, "archive")?;
            for (c, bytes) in docs {
                save(tx, &c.draft, &bytes)?;
                archive.items.insert(c.job.source.clone(), c.item.clone());
            }
            save(tx, "archive", &archive)?;
        }
        save(tx, "pool", pool)?;
        save(tx, "attempt", &pool.stamp)?;
        save(tx, "end", &pool.end)?;
        save(
            tx,
            "progress",
            &if errors > 0 {
                format!("{errors} 份简历生成失败，岗位结果已保存")
            } else {
                String::new()
            },
        )
    })
}

/// One-time migration called by the local upgrade utility. Never accepts data from a webview.
pub fn migrate(host: &Host, payload: Value) -> Res<Value> {
    let _lock = acquire(&host.folder)?;
    let mut g = host.access()?;
    let v = &mut g.vault;
    let prev: Pool = v.records(|tx| {
        init(tx)?;
        load_row(tx, "pool")
    })?;
    if !prev.stamp.is_empty() {
        return Err("已有每日记录，未覆盖".into());
    }
    let mut pool: Pool =
        serde_json::from_value(payload["pool"].clone()).map_err(|_| "旧记录不可读")?;
    let originals: BTreeMap<String, String> =
        serde_json::from_value(payload["originals"].clone()).map_err(|_| "缺少原稿清单")?;
    if pool.stamp.is_empty() || pool.items.is_empty() {
        return Err("旧搜岗记录为空".into());
    }
    for url in pool.items.keys() {
        pool.seen.insert(hash(url.as_bytes()));
    }
    let count = pool.items.len();
    pool.items
        .retain(|_, x| x.last == pool.stamp && !matches!(x.term.as_str(), "售前" | "解决方案"));
    publish(v, &pool, &originals)?;
    let mut cfg = Settings {
        scheduled: true,
        ..Default::default()
    };
    for line in payload["blocked"]
        .as_str()
        .unwrap_or("")
        .lines()
        .map(str::trim)
        .filter(|x| !x.is_empty() && !x.starts_with('#'))
    {
        if line.starts_with("https://") {
            cfg.ignored
                .insert(hash(line.as_bytes()), "原设置中的已忽略岗位".into());
        } else {
            cfg.disabled.insert(line.to_owned());
        }
    }
    v.records(|tx| save(tx, "settings", &cfg))?;
    Ok(
        json!({"history":count,"current":pool.items.len(),"documents":originals.len(),"revision":v.state.revision}),
    )
}

fn site_summary(pool: &Pool, f: &Filters) -> Vec<Value> {
    f.targets.iter().map(|s|{
        let mut info=pool.sites.get(&s.name).cloned();
        if s.paused {info.get_or_insert_with(Site::default).paused=true;}
        json!({"name":s.name,"company":s.company,"enabled":!f.blocked(s),
            "excluded":source_pool::blocked(&f.index,&s.company,&s.url)||source_pool::blocked(&f.index,&s.name,&s.url),
            "status":info})
    }).collect()
}
pub(in crate::service) fn handle(host: &Host, v: &Value) -> Res<Value> {
    let op = get(v, "op")?;
    let mut g = host.access()?;
    let vault = &mut g.vault;
    if op == "daily_run" {
        let cfg: Settings = vault.records(|tx| {
            init(tx)?;
            load_row(tx, "settings")
        })?;
        if cfg.paused {
            return Err("请先恢复每日搜岗".into());
        }
        if running(&host.folder) {
            return Err("已有一轮正在运行".into());
        }
        if g.search.active.is_some() {
            return Err("登记来源正在采集，请在结束后重试".into());
        }
        if !g.vault.secret("pin")?.is_empty() {
            return Err("已设置口令，后台搜岗不可用".into());
        }
        let path = host.folder.clone();
        std::thread::Builder::new()
            .name("daily-search".into())
            .spawn(move || {
                let _ = run(&path, false);
            })
            .map_err(|_| "启动失败")?;
        return Ok(json!({"ok":true}));
    }
    if op == "daily_control" {
        return vault.records(|tx| {
            init(tx)?;
            let mut cfg: Settings = load_row(tx, "settings")?;
            match get(v, "action")? {
                "pause" => cfg.paused = true,
                "resume" => cfg.paused = false,
                "restore" => {
                    cfg.ignored.remove(get(v, "id")?);
                    cfg.ignored_links.remove(get(v, "id")?);
                }
                "site" => {
                    let n = get(v, "name")?;
                    let enabled = v["enabled"].as_bool().ok_or("请选择来源启停状态")?;
                    source_pool::set_enabled(tx, n, enabled)?;
                    if enabled {
                        cfg.disabled.remove(n);
                        let mut p: Pool = load_row(tx, "pool")?;
                        if let Some(b) = p.sites.get_mut(n) {
                            b.paused = false;
                            b.fail = 0;
                            save(tx, "pool", &p)?
                        }
                    } else {
                        cfg.disabled.insert(n.to_owned());
                    }
                }
                _ => return Err("未知操作".into()),
            }
            save(tx, "settings", &cfg)?;
            Ok(json!({"ok":true}))
        });
    }
    let busy = running(&host.folder);
    if op == "daily_progress" {
        return vault.records(|tx| {
            init(tx)?;
            let cfg: Settings = load_row(tx, "settings")?;
            let end: String = load_row(tx, "end")?;
            let progress: String = load_row(tx, "progress")?;
            Ok(json!({"busy":busy,"progress":progress,"paused":cfg.paused,"end":end}))
        });
    }
    let preview = matches!(op, "daily_word" | "daily_export");
    let (f, progress, pool, keys, mut archive, coverage) = vault.records(|tx| {
        let mut f = Filters::read(tx)?;
        let pool = load_row::<Pool>(tx, "pool")?;
        f.current(tx, &pool)?;
        let coverage = if op == "daily_view" {
            let last = load_row::<String>(tx, "attempt")?;
            let batch = if !last.is_empty() {
                &last
            } else if !pool.stamp.is_empty() {
                &pool.stamp
            } else {
                "-"
            };
            let mut c = source_pool::coverage(tx, batch)?;
            c["attempt"] = json!(batch);
            c["previousResults"] = json!(batch != "-" && batch != pool.stamp);
            c
        } else {
            Value::Null
        };
        Ok((
            f,
            load_row::<String>(tx, "progress")?,
            pool,
            draft_keys(tx)?,
            if preview || op == "daily_view" {
                load_row::<Pool>(tx, "archive")?
            } else {
                Pool::default()
            },
            coverage,
        ))
    })?;
    let rows = candidates(&pool, &vault.state, &f)?;
    archive.items.retain(|u, _| !pool.items.contains_key(u));
    let mut previous = candidates(&archive, &vault.state, &f)?;
    previous.retain(|c| keys.contains(&c.draft));
    previous.sort_by(|a, b| b.item.last.cmp(&a.item.last));
    if op == "daily_view" {
        let past=previous.iter().map(|r|json!({"id":r.id,"company":r.item.name,"title":r.job.title,"city":r.job.city,"pay":r.job.pay,"published":r.item.source_date,"first":false,"batch":r.job.batch,"rank":{"grade":"往期草稿","risk":["本轮未收录，需重新核实"],"why":["仅供查看或另存"]},"known":null,"note":"","draft":true,"past":true})).collect::<Vec<_>>();
        let entries=rows.iter().map(|r|json!({"id":r.id,"company":r.job.company,"title":r.job.title,"city":r.job.city,"pay":r.job.pay,"published":r.item.source_date,"deadline":r.job.deadline,"source":r.job.source,"quality":r.quality,"first":r.quality["freshness"]=="new","batch":r.job.batch,"rank":r.rank,"note":ranking::fit(&r.job.title),"known":r.known,"draft":keys.contains(&r.draft)})).collect::<Vec<_>>();
        return Ok(
            json!({"stamp":pool.stamp,"end":pool.end,"count":pool.items.len(),"rows":entries,"past":past,"sites":site_summary(&pool,&f),"coverage":coverage,"paused":f.cfg.paused,"ignored":f.cfg.ignored,"scheduled":f.cfg.scheduled,"busy":busy,"progress":progress,"pin":!vault.secret("pin")?.is_empty()}),
        );
    }
    if v["stamp"] != pool.stamp {
        return Err("本轮结果已更新，请刷新后重试".into());
    }
    let r = rows
        .iter()
        .chain(previous.iter())
        .find(|x| v["id"] == x.id)
        .ok_or("岗位已更新或退出，请刷新列表")?;
    match op {
        "daily_detail" => Ok(
            json!({"jd":r.job.jd,"source":r.job.source,"deadline":r.job.deadline,"keyword":r.item.term,"first":r.item.first,"quality":r.quality,"notes":r.job.notes,"observed":r.item.observed,"level":r.item.level,"base":r.item.base}),
        ),
        "daily_open" => {
            crate::service::open_web(&r.job.source)?;
            Ok(json!({"ok":true}))
        }
        "daily_ignore" => vault.records(|tx| {
            let mut cfg: Settings = load_row(tx, "settings")?;
            cfg.ignored_links.insert(
                r.id.clone(),
                catalog::evidence::canonical_url(&r.job.source)?,
            );
            cfg.ignored
                .insert(r.id.clone(), format!("{} · {}", r.item.name, r.item.title));
            save(tx, "settings", &cfg)?;
            Ok(json!({"ok":true}))
        }),
        "daily_word" | "daily_export" => {
            let raw: String = vault.records(|tx| load_row(tx, &r.draft))?;
            if raw.is_empty() {
                return Err("当前版本尚无简历".into());
            }
            let bytes = B64.decode(raw).map_err(|_| "草稿无法读取")?;
            let name = documents::safe_name(&format!("{}-{}-待核对", r.job.company, r.job.title));
            let session = g.session.clone();
            drop(g);
            if op == "daily_word" {
                let text = documents::docx_text(&bytes)?;
                drop(host.same_session(&session)?);
                return Ok(json!({"text":text}));
            }
            let Some(mut path) = rfd::FileDialog::new()
                .set_title("另存为 Word 副本")
                .set_file_name(format!("{name}.docx"))
                .add_filter("Word", &["docx"])
                .save_file()
            else {
                return Ok(json!({"cancelled":true}));
            };
            path.set_extension("docx");
            drop(host.same_session(&session)?);
            crate::service::write_unique(&path, &bytes)?;
            Ok(json!({"ok":true}))
        }
        "daily_add" => {
            if v["consent"] != true
                || r.quality["conflict"] == true
                || matches!(
                    r.quality["state"].as_str(),
                    Some("expired" | "ineligible" | "exited" | "lead")
                )
                || r.job.jd.trim().chars().count() < 4
            {
                return Err("请先核对岗位信息".into());
            }
            if let Some(id) = &r.known {
                return Ok(json!({"id":id}));
            }
            let job = r.job.clone();
            vault.change(|s, _| {
                let id = s.add_job(job)?;
                s.event(&id, "每日搜岗入库", "保存岗位待核实，未投递", "");
                Ok(json!({"id":id}))
            })
        }
        _ => Err("不支持的每日搜岗操作".into()),
    }
}
