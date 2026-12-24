use super::*;
use serde_json::{json, Value};
use tempfile::tempdir;

// Build a real v1 fixture from synthetic records using this user's ephemeral
// DPAPI key. Never locate or open the installed desk.
fn legacy(path: &Path, corrupt: bool) -> (Value, String) {
    let mut v = Vault::open(path).unwrap();
    let doc = v.add_file("mock.pdf", b"%PDF-synthetic", "sample").unwrap();
    let mut s = v.state.clone();
    s.owner.header = "private_owner_fixture".into();
    s.provider.name = "local-profile".into();
    s.search_profile = "local-id".into();
    s.queue = Default::default();
    s.seen_leads.push("lead".into());
    s.jobs.push(Job {
        id: "job-one".into(),
        company: "secret_company_fixture".into(),
        doc: doc.clone(),
        approval: "signature".into(),
        stage: "面试".into(),
        follow_up: "2026-01-01".into(),
        check: Screen {
            watch: vec!["one".into()],
            ..Default::default()
        },
        ..Default::default()
    });
    s.messages.push(Entry {
        job: "job-one".into(),
        id: uid(),
        title: "timeline".into(),
        ..Default::default()
    });
    s.revision = 27;
    let tx = v.conn.transaction().unwrap();
    tx.execute_batch(
        "DROP TABLE workspace_v2; DROP TABLE core_events_v1;
        DROP TABLE jobs_private_v1; PRAGMA user_version=1;
        CREATE TABLE search_legacy_marker(id INTEGER);INSERT INTO search_legacy_marker VALUES(23);",
    )
    .unwrap();
    put(&tx, &v.key, "desk", &serde_json::to_vec(&s).unwrap()).unwrap();
    put(&tx, &v.key, "secret:mail", b"fixture_key_only").unwrap();
    if corrupt {
        put(&tx, &v.key, &doc, b"wrong_attachment").unwrap();
    }
    tx.commit().unwrap();
    (serde_json::to_value(s).unwrap(), doc)
}
fn schema(c: &Connection) -> i64 {
    c.query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap()
}

#[test]
fn synthetic_5955_one_edit_rewrites_one_job_and_tracking_rewrites_none() {
    let dir = tempdir().unwrap();
    let mut v = Vault::open(dir.path()).unwrap();
    let start = std::time::Instant::now();
    v.change(|s, _| {
        s.jobs = (0..5955)
            .map(|n| Job {
                id: format!("fixture-{n}"),
                company: format!("企业{n}"),
                title: "岗位样例".into(),
                jd: "仅用于离线测试的合成岗位正文。".repeat(28),
                check: Screen {
                    level: "candidate".into(),
                    ..Default::default()
                },
                ..Default::default()
            })
            .collect();
        Ok(())
    })
    .unwrap();
    let initial = start.elapsed();
    v.conn
        .execute_batch(
            "CREATE TEMP TABLE edits(slot TEXT);
        CREATE TEMP TRIGGER record_edit AFTER UPDATE OF data ON jobs_private_v1
        BEGIN INSERT INTO edits VALUES(NEW.slot); END;
        CREATE TEMP TRIGGER record_insert AFTER INSERT ON jobs_private_v1
        BEGIN INSERT INTO edits VALUES(NEW.slot); END;",
        )
        .unwrap();
    let start = std::time::Instant::now();
    v.change(|s, _| {
        s.jobs[3111].notes = "updated".into();
        Ok(())
    })
    .unwrap();
    let edit = start.elapsed();
    let changed = |v: &Vault| {
        v.conn
            .query_row("SELECT count(*) FROM edits", [], |r| r.get::<_, i64>(0))
            .unwrap()
    };
    assert_eq!(changed(&v), 1);
    assert_eq!(
        v.events(Some(2)).unwrap()["events"][0]["modules"],
        json!(["M02"])
    );
    v.change(|s, _| {
        s.jobs[3111].follow_up = "2027-01-07".into();
        Ok(())
    })
    .unwrap();
    assert_eq!(changed(&v), 1);
    assert_eq!(
        v.events(Some(3)).unwrap()["events"][0]["modules"],
        json!(["M06"])
    );
    drop(v);
    let start = std::time::Instant::now();
    let v = Vault::open(dir.path()).unwrap();
    assert_eq!(v.state.jobs.len(), 5955);
    assert_eq!(v.state.jobs[3111].notes, "updated");
    assert_eq!(v.state.jobs[3111].follow_up, "2027-01-07");
    println!(
        "5955 synthetic, insert {initial:?}, note edit {edit:?}, reopen {:?}",
        start.elapsed()
    );
}
fn snapshots(path: &Path) -> Vec<std::path::PathBuf> {
    std::fs::read_dir(path)
        .unwrap()
        .map(|p| p.unwrap().path())
        .filter(|p| {
            p.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("desk.before-v2-")
        })
        .collect()
}
#[test]
fn old_encrypted_state_splits_once_and_backout_copy_is_readable() {
    let dir = tempdir().unwrap();
    let path = dir.path();
    let (expected, doc) = legacy(path, false);
    let v = Vault::open(path).unwrap();
    assert_eq!(schema(&v.conn), 2);
    assert_eq!(serde_json::to_value(&v.state).unwrap(), expected);
    assert_eq!(&*v.secret("mail").unwrap(), "fixture_key_only");
    assert!(read_item(&v.conn, &v.key, "desk").is_err());
    assert_eq!(v.bytes(&doc).unwrap(), b"%PDF-synthetic");
    assert_eq!(
        v.conn
            .query_row("SELECT id FROM search_legacy_marker", [], |r| r
                .get::<_, i32>(0))
            .unwrap(),
        23
    );
    assert_eq!(v.events(None).unwrap()["events"][0]["kind"], "migrated");
    let old = snapshots(path);
    assert_eq!(old.len(), 1);
    let copy = Connection::open(&old[0]).unwrap();
    assert_eq!(schema(&copy), 1);
    assert_eq!(
        serde_json::from_slice::<Value>(&read_item(&copy, &v.key, "desk").unwrap()).unwrap(),
        expected
    );
    assert_eq!(read_item(&copy, &v.key, &doc).unwrap(), b"%PDF-synthetic");
    for db in [old[0].clone(), path.join("desk.sqlite3")] {
        let bytes = std::fs::read(db).unwrap();
        let t = String::from_utf8_lossy(&bytes);
        for private in [
            "secret_company_fixture",
            "private_owner_fixture",
            "fixture_key_only",
        ] {
            assert!(!t.contains(private));
        }
    }
    drop(v);
    let v = Vault::open(path).unwrap();
    assert_eq!(serde_json::to_value(&v.state).unwrap(), expected);
    assert_eq!(snapshots(path), old);
}
#[test]
fn bad_attachment_never_migrates_and_a_failed_split_does_not_drop_v1() {
    for with_bad_file in [true, false] {
        let dir = tempdir().unwrap();
        let path = dir.path();
        legacy(path, with_bad_file);
        let c = Connection::open(path.join("desk.sqlite3")).unwrap();
        if !with_bad_file {
            c.execute_batch("CREATE TABLE jobs_private_v1(incompatible INTEGER)")
                .unwrap();
        }
        assert!(Vault::open(path).is_err());
        assert_eq!(schema(&c), 1);
        assert_eq!(
            c.query_row("SELECT count(*) FROM items WHERE id='desk'", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            1
        );
        assert!(c.prepare("SELECT * FROM workspace_v2").is_err());
    }
}
fn bytes(v: &Vault, id: &str) -> Vec<u8> {
    v.conn
        .query_row("SELECT data FROM workspace_v2 WHERE owner=?", [id], |r| {
            r.get(0)
        })
        .unwrap()
}
#[test]
fn single_owner_write_preserves_other_ciphertexts_and_events_are_transactional() {
    let dir = tempdir().unwrap();
    let mut v = Vault::open(dir.path()).unwrap();
    let mut stale = Vault::open(dir.path()).unwrap();
    let old = bytes(&v, "M04");
    let materials = |s: &mut Workspace, _: &mut Blobs| {
        s.owner.header = "private_header".into();
        Ok(())
    };
    let untouched = bytes(&v, "M05");
    v.change(materials).unwrap();
    assert_ne!(bytes(&v, "M04"), old);
    assert_eq!(bytes(&v, "M05"), untouched);
    assert!(stale.change(materials).is_err());
    assert!(stale.restore(Workspace::default(), vec![]).is_err());
    let feed = v.events(Some(1)).unwrap();
    assert_eq!(feed["events"][0]["modules"], json!(["M04"]));
    assert_eq!(feed["next"], 2);
    assert!(!feed.to_string().contains("private_header"));
    v.conn.execute_batch("CREATE TRIGGER fail_event BEFORE INSERT ON core_events_v1 BEGIN SELECT RAISE(ABORT,'fixture');END;").unwrap();
    assert!(v
        .change(|s, _| {
            s.owner.header = "uncommitted".into();
            Ok(())
        })
        .is_err());
    assert_eq!(v.state.owner.header, "private_header");
    assert_eq!(v.events(Some(1)).unwrap(), feed);
    drop(v);
    assert_eq!(
        Vault::open(dir.path()).unwrap().state.owner.header,
        "private_header"
    );
}
#[test]
fn tampered_or_replayed_owner_data_is_rejected() {
    let dir = tempdir().unwrap();
    let mut v = Vault::open(dir.path()).unwrap();
    let old = bytes(&v, "M04");
    v.change(|s, _| {
        s.owner.header = "changed".into();
        Ok(())
    })
    .unwrap();
    v.conn
        .execute("UPDATE workspace_v2 SET data=? WHERE owner='M04'", [old])
        .unwrap();
    assert!(v.verify_files().is_err());
    assert!(Vault::open(dir.path()).is_err());
}
#[test]
fn replay_has_a_bounded_cursor_and_never_silently_skips_a_gap() {
    let dir = tempdir().unwrap();
    let mut v = Vault::open(dir.path()).unwrap();
    let tx = v.conn.transaction().unwrap();
    let records = Records {
        db: &tx,
        key: &v.key,
    };
    for _ in 0..1030 {
        events::emit(&records, "sources_changed", &["M01"], None).unwrap();
    }
    tx.commit().unwrap();
    let stale = v.events(Some(1)).unwrap();
    assert_eq!(stale["reset"], true);
    assert_eq!(stale["next"], 1031);
    let recent = v.events(Some(12)).unwrap();
    assert_eq!(recent["events"].as_array().unwrap().len(), 64);
    assert_eq!(recent["more"], true);
    assert_eq!(recent["next"], 76);
    assert_eq!(v.events(Some(76)).unwrap()["events"][0]["seq"], 77);
    assert_eq!(v.events(Some(1032)).unwrap()["reset"], true);
}
