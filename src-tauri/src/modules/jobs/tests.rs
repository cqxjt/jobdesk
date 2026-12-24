use super::*;
use crate::vault::Vault;

fn job(id: &str) -> Job {
    Job {
        id: id.into(),
        company: "合成样本企业".into(),
        title: format!("测试岗位 {id}"),
        version: 1,
        ..Job::default()
    }
}

fn desk() -> (tempfile::TempDir, Vault) {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::open(dir.path()).unwrap();
    (dir, vault)
}

fn ciphertext(tx: &Records<'_>, pos: i64) -> Vec<u8> {
    tx.db
        .query_row(
            "SELECT data FROM jobs_private_v1 WHERE pos=?1",
            [pos],
            |r| r.get(0),
        )
        .unwrap()
}

#[test]
fn incremental_edits_moves_and_empty_round_trip() {
    let (dir, mut vault) = desk();
    vault
        .records(|tx| {
            let empty = save(tx, &[])?;
            assert!(load(tx, &empty)?.is_empty());
            let mut jobs = vec![job("synthetic-id-one"), job("synthetic-id-two")];
            let first = save(tx, &jobs)?;
            let original = ciphertext(tx, 0);
            let changes = tx.db.total_changes();
            assert_eq!(save(tx, &jobs)?, first);
            assert_eq!(tx.db.total_changes(), changes);

            // Edits can occur without a bump to Job.version.
            jobs[1].notes = "合成样本备注".into();
            let edited = save(tx, &jobs)?;
            assert_ne!(edited, first);
            assert_eq!(tx.db.total_changes(), changes + 1);
            assert_eq!(ciphertext(tx, 0), original);
            assert!(load(tx, &first).is_err());

            jobs.swap(0, 1);
            let reordered = save(tx, &jobs)?;
            assert_ne!(edited, reordered);
            assert_eq!(ciphertext(tx, 1), original);
            assert!(load(tx, &edited).is_err());
            assert_eq!(load(tx, &reordered)?[0].notes, "合成样本备注");
            jobs.remove(0);
            jobs.push(job("synthetic-id-three"));
            let replaced = save(tx, &jobs)?;
            assert_eq!(ciphertext(tx, 0), original);
            assert_eq!(
                serde_json::to_vec(&load(tx, &replaced)?).unwrap(),
                serde_json::to_vec(&jobs).unwrap()
            );
            Ok(())
        })
        .unwrap();
    let bytes = std::fs::read(dir.path().join("desk.sqlite3")).unwrap();
    let text = String::from_utf8_lossy(&bytes);
    for field in ["合成样本企业", "synthetic-id-one", "测试岗位"] {
        assert!(!text.contains(field));
    }
    vault
        .records(|tx| {
            let empty = save(tx, &[])?;
            assert!(load(tx, &empty)?.is_empty());
            Ok(())
        })
        .unwrap();
}

#[test]
fn rejects_substitution_replay_reordering_gaps_and_missing_rows() {
    let (_dir, mut vault) = desk();
    vault
        .records(|tx| {
            let mut jobs = vec![job("one"), job("two")];
            let old_digest = save(tx, &jobs)?;
            let old_stamp: String = tx
                .db
                .query_row("SELECT stamp FROM jobs_private_v1 WHERE pos=0", [], |r| {
                    r.get(0)
                })
                .unwrap();
            let stale = ciphertext(tx, 0);
            jobs[0].notes = "已更新".into();
            let digest = save(tx, &jobs)?;
            let current = ciphertext(tx, 0);
            for wrong in [stale.clone(), ciphertext(tx, 1), vec![0; 28]] {
                tx.db
                    .execute("UPDATE jobs_private_v1 SET data=?1 WHERE pos=0", [wrong])
                    .unwrap();
                assert!(load(tx, &digest).is_err());
            }
            tx.db
                .execute("UPDATE jobs_private_v1 SET data=?1 WHERE pos=0", [current])
                .unwrap();
            assert_eq!(load(tx, &digest)?[0].notes, "已更新");
            // A complete old row passes AEAD. Only the sealed index distinguishes it.
            tx.db
                .execute(
                    "UPDATE jobs_private_v1 SET stamp=?1,data=?2 WHERE pos=0",
                    params![old_stamp, stale],
                )
                .unwrap();
            assert!(load(tx, &digest).is_err());
            assert!(load(tx, &old_digest)?[0].notes.is_empty());
            assert_eq!(save(tx, &jobs)?, digest);
            for mutation in [
                "UPDATE jobs_private_v1 SET pos=1-pos",
                "UPDATE jobs_private_v1 SET pos=0",
                "UPDATE jobs_private_v1 SET pos=3 WHERE pos=1",
                "DELETE FROM jobs_private_v1 WHERE pos=1",
                "DELETE FROM jobs_private_v1",
                "DROP TABLE jobs_private_v1",
            ] {
                tx.db.execute(mutation, []).unwrap();
                assert!(load(tx, &digest).is_err(), "{mutation}");
                assert_eq!(save(tx, &jobs)?, digest);
                assert_eq!(load(tx, &digest)?.len(), 2);
            }
            Ok(())
        })
        .unwrap();
}

#[test]
fn duplicate_ids_and_caller_rollback_preserve_previous_snapshot() {
    let (_dir, mut vault) = desk();
    let digest = vault.records(|tx| save(tx, &[job("prior")])).unwrap();
    assert!(vault.records(|tx| save(tx, &[job("a"), job("a")])).is_err());
    assert!(vault.records(|tx| save(tx, &[job("")])).is_err());
    let aborted: Res<()> = vault.records(|tx| {
        save(tx, &[job("replacement")])?;
        Err("模拟总索引写入失败".into())
    });
    assert!(aborted.is_err());
    let restored = vault.records(|tx| load(tx, &digest)).unwrap();
    assert_eq!(restored.len(), 1);
    assert_eq!(restored[0].id, "prior");
}
