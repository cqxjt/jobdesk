//! M02 formal jobs. The public catalog remains at crate::catalog.
//! The caller owns the transaction and stores the returned digest in its sealed index.

use crate::{
    domain::{hash, Job, Res},
    vault::Records,
};
use rusqlite::params;
use std::collections::{HashMap, HashSet};
use zeroize::Zeroizing;

pub(crate) mod eligibility;
pub(crate) mod quality;

#[cfg(all(test, windows))]
mod tests;

const INTEGRITY: &str = "正式岗位库与加密索引不一致，请从已验证的备份恢复";
const PREFIX: &[u8] = b"jobdesk:jobs:private:v1\0";

fn sql(_: rusqlite::Error) -> String {
    "正式岗位库读写失败，已停止操作".into()
}

fn changed_one(result: rusqlite::Result<usize>) -> Res<()> {
    if result.map_err(sql)? != 1 {
        return Err(INTEGRITY.into());
    }
    Ok(())
}

// The AAD binds identity and content. Position is authenticated separately by
// the ordered digest, so a move does not require re-encrypting an unchanged job.
fn aad(slot: &str, stamp: &str) -> String {
    format!("jobs:private:v1:{slot}:{stamp}")
}

pub(crate) fn save(tx: &Records<'_>, jobs: &[Job]) -> Res<String> {
    let mut ids = HashSet::with_capacity(jobs.len());
    for job in jobs {
        if job.id.trim().is_empty() || !ids.insert(job.id.as_str()) {
            return Err("正式岗位编号为空或重复，已停止保存".into());
        }
    }

    tx.db
        .execute_batch(
            "CREATE TABLE IF NOT EXISTS jobs_private_v1(
                slot TEXT PRIMARY KEY NOT NULL, pos INTEGER NOT NULL CHECK(pos >= 0),
                stamp TEXT NOT NULL, data BLOB NOT NULL);
             CREATE INDEX IF NOT EXISTS jobs_private_order_v1 ON jobs_private_v1(pos);",
        )
        .map_err(sql)?;

    // One metadata scan. Removing matches leaves only obsolete rows to delete.
    let mut old = HashMap::new();
    {
        let mut stmt = tx
            .db
            .prepare("SELECT slot,pos,stamp FROM jobs_private_v1")
            .map_err(sql)?;
        let mut rows = stmt.query([]).map_err(sql)?;
        while let Some(row) = rows.next().map_err(sql)? {
            let slot: String = row.get(0).map_err(sql)?;
            let pos: i64 = row.get(1).map_err(sql)?;
            let stamp: String = row.get(2).map_err(sql)?;
            if old.insert(slot, (pos, stamp)).is_some() {
                return Err(INTEGRITY.into());
            }
        }
    }

    let mut put = tx
        .db
        .prepare(
            "INSERT INTO jobs_private_v1(slot,pos,stamp,data) VALUES(?1,?2,?3,?4)
             ON CONFLICT(slot) DO UPDATE SET pos=excluded.pos,stamp=excluded.stamp,data=excluded.data",
        )
        .map_err(sql)?;
    let mut reposition = tx
        .db
        .prepare("UPDATE jobs_private_v1 SET pos=?2 WHERE slot=?1")
        .map_err(sql)?;
    let mut delete = tx
        .db
        .prepare("DELETE FROM jobs_private_v1 WHERE slot=?1")
        .map_err(sql)?;
    let mut manifest = PREFIX.to_vec();
    for (pos, job) in jobs.iter().enumerate() {
        let slot = hash(job.id.as_bytes());
        // Seal the exact JSON string being hashed. Future serde defaults must
        // not change the bytes used to verify an older persisted Job.
        let json = Zeroizing::new(serde_json::to_string(job).map_err(|_| "正式岗位编码失败")?);
        let stamp = hash(json.as_bytes());
        // Each SHA-256 hex stamp has fixed width and covers the ID as well.
        manifest.extend_from_slice(stamp.as_bytes());
        let pos = pos as i64;
        match old.remove(&slot) {
            Some((prior, previous)) if previous == stamp => {
                if prior != pos {
                    changed_one(reposition.execute(params![slot, pos]))?;
                }
            }
            _ => {
                let data = tx.seal(&aad(&slot, &stamp), &*json)?;
                changed_one(put.execute(params![slot, pos, stamp, data]))?;
            }
        }
    }
    for slot in old.keys() {
        changed_one(delete.execute([slot]))?;
    }
    Ok(hash(&manifest))
}

pub(crate) fn load(tx: &Records<'_>, expected: &str) -> Res<Vec<Job>> {
    // Never create a missing table on read, even for an empty snapshot.
    let mut stmt = tx
        .db
        .prepare("SELECT slot,pos,stamp,data FROM jobs_private_v1 ORDER BY pos")
        .map_err(sql)?;
    let mut rows = stmt.query([]).map_err(sql)?;
    let mut jobs = Vec::new();
    let mut seen = HashSet::new();
    let mut manifest = PREFIX.to_vec();
    while let Some(row) = rows.next().map_err(sql)? {
        let slot: String = row.get(0).map_err(sql)?;
        let pos: i64 = row.get(1).map_err(sql)?;
        let stamp: String = row.get(2).map_err(sql)?;
        if pos != jobs.len() as i64 || slot.len() != 64 || stamp.len() != 64 {
            return Err(INTEGRITY.into());
        }
        let data: Vec<u8> = row.get(3).map_err(sql)?;
        let json = Zeroizing::new(
            tx.read::<String>(&aad(&slot, &stamp), &data)
                .map_err(|_| INTEGRITY)?,
        );
        if hash(json.as_bytes()) != stamp {
            return Err(INTEGRITY.into());
        }
        let job: Job = serde_json::from_str(&json).map_err(|_| "正式岗位版本无法读取")?;
        if job.id.trim().is_empty() || hash(job.id.as_bytes()) != slot || !seen.insert(slot) {
            return Err(INTEGRITY.into());
        }
        manifest.extend_from_slice(stamp.as_bytes());
        jobs.push(job);
    }
    if hash(&manifest) != expected {
        return Err(INTEGRITY.into());
    }
    Ok(jobs)
}
