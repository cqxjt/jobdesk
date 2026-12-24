use super::*;
use std::sync::LazyLock;

pub(in super::super) fn presets() -> Res<Vec<Source>> {
    let mut seeds: Vec<Value> = serde_json::from_str(include_str!("../../../companies.json"))
        .map_err(|_| "来源清单无效")?;
    seeds.extend([
        json!({"name":"腾讯","url":"https://join.qq.com/","category":"大厂","tags":"校园招聘 实习 互联网"}),
        json!({"name":"蔚来","url":"https://nio.jobs.feishu.cn/index/","category":"大厂","tags":"汽车 社会招聘"}),
        json!({"name":"智元机器人","url":"https://agirobot.jobs.feishu.cn/socialrecruitment/","category":"其他","tags":"机器人 社会招聘"}),
        json!({"name":"BOSS 直聘","url":"https://www.zhipin.com/","category":"招聘软件"}),
        json!({"name":"智联招聘","url":"https://www.zhaopin.com/","category":"招聘软件"}),
    ]);
    seeds.iter().map(Source::make).collect()
}

#[derive(Default, Clone)]
pub(super) struct Entry {
    pub base: Source,
    pub registered: Option<Source>,
    pub legacy: bool,
    pub preset: bool,
    pub candidate: bool,
    pub conflict: bool,
    pub tier: String,
}

impl Entry {
    pub fn source(&self) -> &Source {
        // Preserve historical site names/URLs. Additional sources use the
        // exact URL that was registered and probed, not a catalog suggestion.
        if self.legacy || self.conflict {
            &self.base
        } else {
            self.registered.as_ref().unwrap_or(&self.base)
        }
    }

    pub fn forbidden(&self, book: &Registry) -> bool {
        let denied = |s: &Source| blocked(&book.index, &s.name, &s.url);
        self.conflict
            || denied(&self.base)
            || self
                .registered
                .as_ref()
                .is_some_and(|s| denied(s) || s.state == "blocked" || s.failures >= 3)
            || book.policy.authorize(&self.source().url).is_err()
    }

    pub fn target(&self, book: &Registry, state: &State) -> Option<Target> {
        let s = self.source();
        if !self.legacy
            && (self.conflict
                || !self
                    .registered
                    .as_ref()
                    .is_some_and(|r| r.verified && r.auto() && !r.last_success.is_empty()))
        {
            return None;
        }
        let driver = public_search::inventory().route(&s.url).ok()?;
        let name = if self.legacy {
            s.name.clone()
        } else {
            // Stable even if another portal for this employer is added later.
            let marker = if s.url.contains("/campus") {
                "校招"
            } else if s.url.contains("/social") {
                "社招"
            } else {
                "公开"
            };
            format!("{} · {} {}", s.name, marker, &self.base.id[..12])
        };
        Some(Target {
            id: self.base.id.clone(),
            name,
            company: identity::canonical(&s.name, &s.url).to_owned(),
            company_id: company_id(&s.name, &s.url),
            url: s.url.clone(),
            legacy: self.legacy,
            enabled: state.enabled.unwrap_or(self.legacy) && !self.forbidden(book),
            paused: state.paused,
            driver: driver.to_owned(),
            page: state.cursor.page.max(1),
            next: state.cursor.next.clone(),
            version: state.version,
        })
    }
}

fn catalog() -> Res<BTreeMap<String, Entry>> {
    let mut rows = BTreeMap::new();
    for s in presets()? {
        rows.insert(
            s.id.clone(),
            Entry {
                base: s,
                preset: true,
                ..Entry::default()
            },
        );
    }
    let offline: Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../extensions/sources/career-agent/reference/offline-candidates.json"
    )))
    .map_err(|_| "内置候选目录无效")?;
    for item in offline["candidates"].as_array().ok_or("缺少候选入口")? {
        if item["state"] != "candidate" {
            return Err("候选入口状态无效".into());
        }
        let s = Source::make(item)?;
        rows.entry(s.id.clone())
            .or_insert_with(|| Entry {
                base: s,
                ..Entry::default()
            })
            .candidate = true;
    }
    let daily: Value =
        serde_json::from_str(include_str!("../daily/sources.json")).map_err(|_| "每日入口无效")?;
    for item in daily["sources"].as_array().ok_or("缺少每日入口")? {
        let s = Source::make(item)?;
        let e = rows.entry(s.id.clone()).or_default();
        if e.legacy {
            return Err("每日入口重复".into());
        }
        e.base = s;
        e.legacy = true;
    }
    // This is a sampling frame, not a list of successful or authorized sites.
    let pilot: Vec<[String; 3]> =
        serde_json::from_str(include_str!("cohort.json")).map_err(|_| "分层核对名录无效")?;
    let mut employers = HashSet::new();
    for [tier, name, url] in pilot {
        let key = source_key(feeds::check_web_link(&url)?);
        let e = rows.get_mut(&key).ok_or("抽样入口已不在来源名录")?;
        if e.base.name != name || e.base.url != url || !employers.insert(company_id(&name, &url)) {
            return Err("分层核对名录重复或主体不一致".into());
        }
        e.tier = tier;
    }
    Ok(rows)
}

pub(super) struct Registry {
    pub rows: BTreeMap<String, Entry>,
    pub policy: Policy,
    pub index: lifecycle::Index,
}

impl Registry {
    pub fn read(tx: &Records) -> Res<Self> {
        // Calling search::init from the Windows task would seed or interrupt
        // the session collector. The registry is optional on old workspaces.
        init(tx)?;
        static BUILTIN: LazyLock<Res<BTreeMap<String, Entry>>> = LazyLock::new(catalog);
        let mut rows = BUILTIN.as_ref().map_err(Clone::clone)?.clone();
        let present:bool=tx.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='search_sources_v1')",
            [],|r|r.get(0)).map_err(sql)?;
        if present {
            for s in sources(tx)? {
                // Older records may predate canonical tracking-parameter removal.
                let id = source_key(feeds::check_web_link(&s.url)?);
                let e = rows.entry(id.clone()).or_insert_with(|| Entry {
                    base: Source { id, ..s.clone() },
                    ..Entry::default()
                });
                // A source probe confirms readability only. It cannot prove
                // that a user label and the catalog owner are aliases.
                if e.registered.is_some()
                    || company_id(&e.base.name, &e.base.url) != company_id(&s.name, &s.url)
                {
                    e.conflict = true;
                }
                e.registered = Some(s);
            }
        }
        Ok(Self {
            rows,
            policy: Policy::read(tx)?,
            index: lifecycle::Index::read(tx)?,
        })
    }
}
