use super::*;
use std::sync::mpsc;

#[test]
fn previous_mail_cannot_write_after_unlock_or_account_update() {
    let dir = tempfile::tempdir().unwrap();
    let host = Host::open(dir.path()).unwrap();
    let tokens = || {
        let g = host.access().unwrap();
        (g.session.clone(), g.mail_request.clone())
    };
    let (s, r) = tokens();
    assert!(host.mail_result(&s, &r).is_ok());
    handle(&host, json!({"op":"mail_settings","mailbox":"","key":""})).unwrap();
    assert!(host.mail_result(&s, &r).is_err());
    handle(&host, json!({"op":"pin","pin":"offline-secret","old":""})).unwrap();
    let (s, r) = tokens();
    handle(&host, json!({"op":"lock"})).unwrap();
    handle(&host, json!({"op":"unlock","pin":"offline-secret"})).unwrap();
    assert!(host.mail_result(&s, &r).is_err());
    assert!(host.same_session(&s).is_err());
    let (s, r) = tokens();
    assert!(host.mail_result(&s, &r).is_ok());
}

#[test]
fn local_preparation_is_cancellable_and_rechecks_before_commit() {
    let dir = tempfile::tempdir().unwrap();
    let host = Host::open(dir.path()).unwrap();
    let (entered, started) = mpsc::channel();
    let (resume, wait) = mpsc::channel();
    let (finished, done) = mpsc::channel();
    let task = launch(&host, &mut host.access().unwrap(), "feeds", move |_| {
        Ok(Box::new(move |s, _| {
            entered.send(()).unwrap();
            wait.recv_timeout(Duration::from_secs(3)).unwrap();
            s.owner.header = "late-result".into();
            finished
                .send(crate::task::check_request().is_err())
                .unwrap();
            Ok(json!({}))
        }))
    })
    .unwrap();
    started.recv_timeout(Duration::from_secs(3)).unwrap();
    let reply = handle(&host, json!({"op":"cancel_task","id":task["task"]["id"]})).unwrap();
    assert_eq!(reply["state"], "cancelled");
    resume.send(()).unwrap();
    assert!(done.recv_timeout(Duration::from_secs(3)).unwrap());
    let g = host.access().unwrap();
    assert_eq!(g.vault.state.revision, 0);
    assert!(g.vault.state.owner.header.is_empty());
}

#[test]
fn optimistic_edit_does_not_overwrite_a_newer_commit() {
    let dir = tempfile::tempdir().unwrap();
    let host = Host::open(dir.path()).unwrap();
    let result = host.prepare_edit(|stale, _| {
        host.edit(|current, _| {
            current.owner.header = "new".into();
            Ok(())
        })?;
        stale.owner.header = "old".into();
        Ok(())
    });
    assert!(result.is_err());
    assert_eq!(host.access().unwrap().vault.state.owner.header, "new");
}
