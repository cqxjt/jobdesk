use super::*;
use crate::vault::{decode_backup, Vault};
use serde_json::json;

fn request(name: &str, key: &str) -> Value {
    json!({"op":"provider","key":key,"make_default":false,
        "provider":{"kind":"compatible","id":"","base":"https://example.org/v1",
        "name":name,"model":"demo-model","web_search":true,"last":"untrusted","status":"untrusted"}})
}
fn apply(v: &mut Vault, req: Value) -> Res<String> {
    v.change(|s, b| update(s, b, &req))
}
fn key(v: &Vault, id: &str) -> String {
    let p = pick(&v.state, id).unwrap();
    v.secret(&secret_name(&p)).unwrap().to_string()
}

#[test]
fn old_workspace_retains_key_and_can_choose_codex_without_rewriting_it() {
    let td = tempfile::tempdir().unwrap();
    let mut vault = Vault::open(td.path()).unwrap();
    vault.change(|s,b|{
        s.provider=serde_json::from_value(json!({"kind":"compatible","model":"old","base":"https://example.org/v1","status":"previous"})).unwrap();
        b.push(("secret:provider".into(),b"only-for-legacy".to_vec()));
        Ok(())
    }).unwrap();
    drop(vault);
    let mut v = Vault::open(td.path()).unwrap();
    let saved = list(&v.state);
    assert_eq!(saved.len(), 2);
    assert_eq!(saved[0].id, CODEX);
    assert!(saved[0].web_search);
    assert_eq!(saved[1].id, LEGACY);
    assert!(!saved[1].web_search);
    assert_eq!(key(&v, ""), "only-for-legacy");
    assert_eq!(preferred(&v.state), CODEX);
    assert!(apply(&mut v, json!({"op":"search_provider","profile":"legacy"})).is_err());
    let old_request = json!({"op":"provider","key":"","provider":{"kind":"compatible","base":"https://example.org/v1","model":"new"}});
    assert_eq!(apply(&mut v, old_request).unwrap(), LEGACY);
    assert_eq!(v.state.provider.model, "new");
    assert_eq!(key(&v, ""), "only-for-legacy");
    apply(&mut v, json!({"op":"provider_default","profile":"codex"})).unwrap();
    assert_eq!(key(&v, LEGACY), "only-for-legacy");
    let new = apply(&mut v, request("other", "")).unwrap();
    assert_eq!(key(&v, &new), "");
    apply(&mut v, json!({"op":"remove_provider","profile":"legacy"})).unwrap();
    assert!(v.secret("provider").unwrap().is_empty());
    assert!(pick(&v.state, LEGACY).is_err());
}

#[test]
fn profiles_isolate_keys_even_at_same_endpoint_and_reset_on_base_change() {
    let td = tempfile::tempdir().unwrap();
    let mut v = Vault::open(td.path()).unwrap();
    let a = apply(&mut v, request("first", "only-A")).unwrap();
    let b = apply(&mut v, request("second", "only-B")).unwrap();
    assert_ne!(a, b);
    assert_eq!(pick(&v.state, "").unwrap().id, CODEX);
    assert!(pick(&v.state, &a).unwrap().status.is_empty());
    apply(&mut v, json!({"op":"provider_default","profile":a})).unwrap();
    apply(&mut v, json!({"op":"search_provider","profile":b})).unwrap();
    v.change(|s, _| set_status(s, &b, "ok")).unwrap();
    drop(v);
    let mut v = Vault::open(td.path()).unwrap();
    assert_eq!(preferred(&v.state), b);
    assert_eq!(pick(&v.state, "").unwrap().id, a);
    assert_eq!(key(&v, ""), "only-A");
    assert_eq!(key(&v, &b), "only-B");
    let snapshot = serde_json::to_string(&v.state).unwrap();
    assert!(!snapshot.contains("only-A") && !snapshot.contains("only-B"));
    assert_eq!(pick(&v.state, &b).unwrap().status, "ok");
    assert!(pick(&v.state, &a).unwrap().last.is_empty());
    assert!(apply(&mut v, json!({"op":"remove_provider","profile":a})).is_err());
    let mut edit = request("first", "");
    edit["provider"]["id"] = json!(a);
    edit["provider"]["base"] = json!("https://other.example.org/v1");
    apply(&mut v, edit).unwrap();
    assert_eq!(key(&v, &a), "");
    assert_eq!(key(&v, &b), "only-B");
    let mut edit = request("second", "");
    edit["provider"]["id"] = json!(b);
    edit["provider"]["web_search"] = json!(false);
    apply(&mut v, edit).unwrap();
    assert_eq!(key(&v, &b), "only-B");
    assert_eq!(preferred(&v.state), CODEX);
    assert!(v.state.search_profile.is_empty());
    let secret = secret_name(&pick(&v.state, &b).unwrap());
    apply(&mut v, json!({"op":"remove_provider","profile":b})).unwrap();
    assert!(v.secret(&secret).unwrap().is_empty());
    assert!(pick(&v.state, &b).is_err());
    assert_eq!(pick(&v.state, "").unwrap().id, a);
}

#[test]
fn clearing_key_is_per_profile_and_removing_preferred_does_not_change_default() {
    let td = tempfile::tempdir().unwrap();
    let mut v = Vault::open(td.path()).unwrap();
    let mut new = request("default", "default-secret");
    new["make_default"] = json!(true);
    let default = apply(&mut v, new).unwrap();
    let selected = apply(&mut v, request("search", "search-secret")).unwrap();
    apply(&mut v, json!({"op":"search_provider","profile":selected})).unwrap();
    let mut edit = request("search", "");
    edit["provider"]["id"] = json!(selected);
    edit["clear"] = json!(true);
    apply(&mut v, edit).unwrap();
    assert!(key(&v, &selected).is_empty());
    assert_eq!(key(&v, ""), "default-secret");
    assert_eq!(preferred(&v.state), selected);
    apply(&mut v, json!({"op":"remove_provider","profile":selected})).unwrap();
    assert_eq!(preferred(&v.state), CODEX);
    assert!(v.state.search_profile.is_empty());
    assert_eq!(pick(&v.state, "").unwrap().id, default);
    assert_eq!(key(&v, ""), "default-secret");
}

#[test]
fn invalid_ids_key_injection_and_excess_profiles_rejected_without_side_effects() {
    let mut s = Workspace::default();
    let mut writes = Vec::new();
    for req in [
        json!({"op":"remove_provider","profile":"codex"}),
        json!({"op":"provider_default","profile":"pin"}),
        json!({"op":"search_provider","profile":""}),
        json!({"op":"provider","key":"invalid","provider":{"kind":"codex"}}),
        json!({"op":"provider","provider":{"kind":"codex","id":"arbitrary"}}),
        request("demo", "new\nheader"),
        request("demo", "\roops"),
        request("demo", "bad\0key"),
        request("demo", "a b"),
    ] {
        assert!(update(&mut s, &mut writes, &req).is_err());
    }
    for id in ["codex", "forged", "secret:mail", "legacy"] {
        let mut req = request("demo", "fixture");
        req["provider"]["id"] = json!(id);
        assert!(update(&mut s, &mut writes, &req).is_err());
    }
    assert!(writes.is_empty() && s.audit.is_empty() && s.profiles.is_empty());
    for i in 1..LIMIT {
        update(&mut s, &mut writes, &request(&format!("profile-{i}"), "")).unwrap();
    }
    assert_eq!(list(&s).len(), LIMIT);
    assert!(update(&mut s, &mut writes, &request("extra", "")).is_err());
    assert!(writes.is_empty());
}

#[test]
fn portable_backup_restore_clears_all_profiles_keys_and_search_choice() {
    let td = tempfile::tempdir().unwrap();
    let mut v = Vault::open(td.path()).unwrap();
    let id = apply(&mut v, request("private-account-one", "fixture-secret")).unwrap();
    let id2 = apply(&mut v, request("private-account-two", "fixture-secret-two")).unwrap();
    let services = [
        secret_name(&pick(&v.state, &id).unwrap()),
        secret_name(&pick(&v.state, &id2).unwrap()),
    ];
    apply(&mut v, json!({"op":"search_provider","profile":id})).unwrap();
    apply(&mut v, json!({"op":"provider_default","profile":id2})).unwrap();
    let pass = "test-only-passphrase";
    let export = v.backup(pass).unwrap();
    let (mut s, files) = decode_backup(&export, pass).unwrap();
    assert!(s.profiles.is_empty() && s.search_profile.is_empty());
    let text = serde_json::to_string(&s).unwrap();
    assert!(
        !text.contains("private-account")
            && !text.contains("fixture-secret")
            && !text.contains("example.org")
    );
    s.provider = v.state.provider.clone();
    s.profiles = v.state.profiles.clone();
    s.search_profile = id;
    v.restore(s, files).unwrap();
    drop(v);
    let v = Vault::open(td.path()).unwrap();
    assert_eq!(list(&v.state).len(), 1);
    assert_eq!(pick(&v.state, "").unwrap().id, CODEX);
    assert!(v.state.profiles.is_empty() && v.state.search_profile.is_empty());
    for service in services {
        assert!(v.secret(&service).unwrap().is_empty());
    }
}
