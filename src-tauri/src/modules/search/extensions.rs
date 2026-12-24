//! Per-workspace activation state. The worker has no database or personal
//! settings. Authorize the resolved driver before creating each batch.
use super::*;
use std::collections::HashMap;

#[derive(Serialize, Deserialize, Clone, Copy)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Config {
    enabled: bool,
    previous_enabled: Option<bool>,
    revision: u64,
}

pub(super) fn init(tx: &Records) -> Res<()> {
    tx.db
        .execute_batch(
            "CREATE TABLE IF NOT EXISTS search_extensions_v1(
        id TEXT PRIMARY KEY, data BLOB NOT NULL
    )",
        )
        .map_err(sql)
}

pub(super) struct Policy(HashMap<String, Res<Config>>);

impl Policy {
    pub(super) fn read(tx: &Records) -> Res<Self> {
        let mut stmt = tx
            .db
            .prepare("SELECT id,data FROM search_extensions_v1")
            .map_err(sql)?;
        let mut rows = stmt.query([]).map_err(sql)?;
        let mut settings = HashMap::new();
        while let Some(r) = rows.next().map_err(sql)? {
            let id: String = r.get(0).map_err(sql)?;
            let raw: Vec<u8> = r.get(1).map_err(sql)?;
            // A corrupt record blocks this extension only. Never substitute
            // the default for an existing record that cannot be authenticated.
            settings.insert(id.clone(), tx.read(&format!("search:extension:{id}"), &raw));
        }
        Ok(Self(settings))
    }

    fn config(&self, id: &str) -> Res<Config> {
        self.0.get(id).cloned().unwrap_or(Ok(Config {
            enabled: true,
            previous_enabled: None,
            revision: 0,
        }))
    }

    pub(super) fn authorize(&self, url: &str) -> Res<&'static str> {
        let id = public_search::inventory().route(url)?;
        if !self.config(id)?.enabled {
            return Err("对应采集扩展已停用，请在来源管理中核对".into());
        }
        Ok(id)
    }

    pub(super) fn describe(&self) -> Vec<Value> {
        let mut entries = public_search::inventory().entries();
        for e in &mut entries {
            e["enabled"] = json!(false);
            if e["mode"] == "builtin" {
                match self.config(e["id"].as_str().unwrap_or_default()) {
                    Ok(config) => {
                        e["enabled"] = json!(config.enabled);
                        e["previousEnabled"] = json!(config.previous_enabled);
                        e["revision"] = json!(config.revision);
                    }
                    Err(_) => e["configError"] = json!("配置无法读取，已阻止采集"),
                }
            }
        }
        entries
    }
}

pub(super) fn update(tx: &Records, v: &Value) -> Res<Change> {
    let id = get(v, "id")?;
    public_search::inventory().builtin(id)?;
    let mut config = Policy::read(tx)?.config(id)?;
    if load::<u64>(v, "revision")? != config.revision {
        return Err("扩展配置已经变化，请刷新后重试".into());
    }
    let enabled = match get(v, "op")? {
        "search_extension_set" => load::<bool>(v, "enabled")?,
        "search_extension_restore" => config.previous_enabled.ok_or("没有可恢复的上次配置")?,
        _ => return Err("不支持的扩展操作".into()),
    };
    if enabled == config.enabled {
        return Err("扩展状态没有变化".into());
    }
    config.previous_enabled = (v["op"] == "search_extension_set").then_some(config.enabled);
    config.enabled = enabled;
    config.revision = config.revision.checked_add(1).ok_or("扩展配置版本异常")?;
    let data = tx.seal(&format!("search:extension:{id}"), &config)?;
    tx.db
        .execute(
            "INSERT INTO search_extensions_v1(id,data) VALUES(?,?)
        ON CONFLICT(id) DO UPDATE SET data=excluded.data",
            params![id, data],
        )
        .map_err(sql)?;

    let mut affects_timer = false;
    for mut row in sources(tx)? {
        if public_search::inventory().route(&row.url).ok() != Some(id) {
            continue;
        }
        affects_timer |= row.enabled && row.verified && row.state != "candidate";
        if !enabled && matches!(row.state.as_str(), "running" | "ready") {
            row.state = "paused".into();
            row.save(tx)?;
        }
    }
    // A smaller timer scope is safe. A larger one requires fresh consent.
    let disarm = affects_timer && (enabled || scheduled(tx)?.is_empty());
    Ok(Change {
        enabled,
        revision: config.revision,
        disarm,
    })
}

pub(super) struct Change {
    pub enabled: bool,
    pub revision: u64,
    pub disarm: bool,
}

// A disabled driver loses both pending work and in-flight page receipts.
// Re-enabling it does not revive an old batch's cancellation token.
#[derive(Default)]
pub(super) struct Batch(HashMap<&'static str, AtomicBool>);
impl Batch {
    pub(super) fn authorize(tx: &Records, list: &[Source]) -> Res<Self> {
        let policy = Policy::read(tx)?;
        let mut batch = Self::default();
        for s in list {
            if !s.auto() {
                return Err("请选择可采集且已核对的来源".into());
            }
            let id = policy.authorize(&s.url)?;
            batch.0.entry(id).or_default();
        }
        Ok(batch)
    }

    pub(super) fn token(&self, s: &Source) -> Res<&AtomicBool> {
        let id = public_search::inventory().route(&s.url)?;
        self.0
            .get(id)
            .ok_or_else(|| "来源超出已授权的采集范围".into())
    }

    pub(super) fn cancel(&self, id: &str) {
        if let Some(token) = self.0.get(id) {
            token.store(true, Ordering::Release);
        }
    }

    pub(super) fn stop(&self) {
        for token in self.0.values() {
            token.store(true, Ordering::Release);
        }
    }
}
