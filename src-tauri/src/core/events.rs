//! Durable transactional change feed. Only module names and counters cross
//! this boundary. Readers resume by sequence and re-snapshot after truncation.
use crate::{domain::Res, vault::Records};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

const KEEP: i64 = 1024;
const PAGE: i64 = 64;

fn sql(_: rusqlite::Error) -> String {
    "模块变更记录无法读写".into()
}

pub(crate) fn init(tx: &Records<'_>) -> Res<()> {
    tx.db
        .execute_batch(
            "CREATE TABLE core_events_v1(
        seq INTEGER PRIMARY KEY AUTOINCREMENT, data BLOB NOT NULL
    );",
        )
        .map_err(sql)
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Change {
    kind: String,
    modules: Vec<String>,
    revision: Option<u64>,
}

pub(crate) fn emit(
    tx: &Records<'_>,
    kind: &str,
    modules: &[&str],
    revision: Option<u64>,
) -> Res<()> {
    if modules.is_empty() {
        return Ok(());
    }
    let payload = Change {
        kind: kind.into(),
        modules: modules.iter().map(|s| s.to_string()).collect(),
        revision,
    };
    let seq: i64 = tx
        .db
        .query_row(
            "INSERT INTO core_events_v1(data) VALUES(zeroblob(0)) RETURNING seq",
            [],
            |r| r.get(0),
        )
        .map_err(sql)?;
    let sealed = tx.seal(&format!("events/v1/{seq}"), &payload)?;
    tx.db
        .execute(
            "UPDATE core_events_v1 SET data=? WHERE seq=?",
            params![sealed, seq],
        )
        .map_err(sql)?;
    if seq > KEEP {
        tx.db
            .execute("DELETE FROM core_events_v1 WHERE seq<=?", [seq - KEEP])
            .map_err(sql)?;
    }
    Ok(())
}

pub(crate) fn read(tx: &Records<'_>, after: Option<i64>) -> Res<Value> {
    let (first, last): (i64, i64) = tx
        .db
        .query_row(
            "SELECT coalesce(min(seq),0),coalesce(max(seq),0) FROM core_events_v1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(sql)?;
    let cursor = after.unwrap_or_else(|| (last - 12).max(0));
    if cursor < 0 {
        return Err("变更位置无效".into());
    }
    let reset = cursor < first - 1 || cursor > last;
    let mut next = if reset { last } else { cursor };
    let mut stmt = tx
        .db
        .prepare("SELECT seq,data FROM core_events_v1 WHERE seq>? ORDER BY seq LIMIT ?")
        .map_err(sql)?;
    let mut rows = stmt.query(params![next, PAGE]).map_err(sql)?;
    let mut items = Vec::new();
    while let Some(row) = rows.next().map_err(sql)? {
        let seq: i64 = row.get(0).map_err(sql)?;
        if seq != next + 1 {
            return Err("变更记录不连续，请刷新工作台".into());
        }
        let bytes: Vec<u8> = row.get(1).map_err(sql)?;
        let change: Change = tx.read(&format!("events/v1/{seq}"), &bytes)?;
        items.push(json!({"seq":seq,"kind":change.kind,"modules":change.modules,"revision":change.revision}));
        next = seq;
    }
    Ok(json!({"v":1,"reset":reset,"next":next,"latest":last,"more":next<last,"events":items}))
}
