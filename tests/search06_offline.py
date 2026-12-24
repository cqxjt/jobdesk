"""Jobdesk 0.6 search acceptance against the ephemeral qa_bridge only.

Run with python -B tests/search06_offline.py after building the release
qa_bridge example. CARGO_TARGET_DIR is honored by architecture_offline.
There is no live mode, user database, external model or desktop dependency.
"""
from pathlib import Path
import secrets
import tempfile

if __package__:
    from .architecture_offline import MARK, bridge, example, require
else:
    from architecture_offline import MARK, bridge, example, require


SOURCE = dict(name="合成来源甲", url="https://board-qa.invalid/jobs")
NOTICE = dict(kind="notice", name="合成公告丙", url="https://notice-qa.invalid/list")
JOBS = [
    dict(company="合成资料实验室", city="示例市", title=title,
         jd="接受应届生，专业不限。记录使用反馈并跟进产品交付。联系 qa@example.invalid",
         source=NOTICE["url"])
    for title in ("产品交付助理", "产品体验专员")
]


def checkpoint(call):
    status = call("module_status")
    return status["revision"], status["feed"]["latest"]


def denied(call, op, **payload):
    """A failed write must not commit even the valid prefix of a batch."""
    before = checkpoint(call)
    call(op, reject=True, **payload)
    require(checkpoint(call) == before, f"{op} committed a revision or event on failure")


def search_status(call):
    status = call("search_status")
    require(not status["running"] and not status["armed"],
            "offline operation started a scan or armed a timer")
    return status


def results(call, **filters):
    opts = dict(query="", source="", filter="", offset=0)
    page = call("search_results", **dict(opts, **filters))
    require(page["total"] == len(page["items"]), "unexpected total for a two-job fixture")
    return page["items"]


def selection(*rows):
    return dict(ids=[r["id"] for r in rows], versions={r["id"]: r["version"] for r in rows},
                consent=True)


def decision(row, action):
    return dict(id=row["id"], version=row["version"], action=action)


def packs(call):
    before = search_status(call)["sources"]
    listing = call("search_packs", action="list")
    require(listing["items"] and all(i["state"] == "candidate" and not i["verified"]
                                     for i in listing["items"]), "trusted a bundled candidate")
    pack = dict(schemaVersion=1, id="qa-offline", name="合成目录", version="1.0.0",
                sources=[dict(SOURCE, tags=["产品", "交付"])])
    for bad in (dict(pack, script=MARK), dict(pack, sources=[SOURCE, SOURCE]),
                dict(pack, sources=[dict(SOURCE, url=SOURCE["url"] + "?token=" + MARK)])):
        denied(call, "search_packs", action="install", pack=bad)
    preview = call("search_packs", action="preview", pack=pack)
    require(not preview["pack"]["installed"] and len(preview["items"]) == 1,
            "pack preview changed installation state")
    sid = preview["items"][0]["id"]

    def target(snapshot):
        meta = next(p for p in snapshot["packs"] if p["id"] == pack["id"])
        return dict(id=meta["id"], revision=meta["revision"])

    installed = target(call("search_packs", action="install", pack=pack))
    disabled = target(call("search_packs", action="disable", **installed))
    for ref in (installed, disabled):
        denied(call, "search_packs", action="select", ids=[sid], **ref)
    enabled = target(call("search_packs", action="enable", **disabled))
    updated = target(call("search_packs", action="update", **enabled,
                          pack=dict(pack, version="1.1.0", sources=[dict(SOURCE, name="新版")])))
    denied(call, "search_packs", action="select", ids=[sid], **enabled)
    restored = target(call("search_packs", action="rollback", **updated))
    denied(call, "search_packs", action="rollback", **restored)
    denied(call, "search_packs", action="select", ids=[sid, sid], **restored)
    items = call("search_packs", action="select", ids=[sid], **restored)["items"]
    require(len(items) == 1 and items[0]["name"] == SOURCE["name"]
            and items[0]["url"] == SOURCE["url"] and set(items[0]) <= {"name", "url", "category", "tags"},
            "rollback did not restore plain registration fields")
    require(search_status(call)["sources"] == before, "pack operation auto-registered a source")
    print("PASS pack validation, preview, disable, stale selection and rollback")
    return items, restored, sid


def lifecycle(call):
    items, pack, sid = packs(call)
    sibling = dict(name="合成 来源甲", url="https://sibling-qa.invalid/jobs")
    require(call("search_add", items=items + [sibling])["added"] == 2, "registration failed")
    denied(call, "search_packs", action="select", ids=[sid], **pack)
    call("search_packs", action="remove", **pack)
    denied(call, "search_packs", action="list", id=pack["id"])

    def visible():
        return {s["id"]: s for s in search_status(call)["sources"]}

    rows = visible()
    other = next(k for k, s in rows.items() if s["url"] == sibling["url"])
    require(sid in rows and not rows[sid]["enabled"] and not rows[sid]["verified"],
            "pack removal lost or authorized a registered source")
    config = dict(ids=[sid, other], hours=6, enabled=False)
    call("search_config", **config)
    denied(call, "search_lifecycle", id=sid, phase="unknown")
    denied(call, "search_lifecycle", id=sid, phase="delete")
    alias = dict(SOURCE, url="https://alternate-qa.invalid/jobs")
    for phase in ("blocked", "archive"):
        call("search_lifecycle", id=sid, phase=phase)
        require({sid, other}.isdisjoint(visible()), f"{phase} left an active sibling")
        groups = call("search_companies")["items"]
        require(any(g["phase"] == phase and {s["id"] for s in g["sources"]} == {sid, other}
                    for g in groups), f"{phase} removed the group needed for restore")
        denied(call, "search_config", **config)
        denied(call, "search_add", items=[alias])
        denied(call, "search_add", items=[dict(name="合成推广别名",url=sibling["url"]+"?utm_medium=test")])
        denied(call, "search_capture", kind="notice", name="合成别名", url=sibling["url"],
               items=[dict(JOBS[0], source=sibling["url"])])
        if phase == "blocked":
            preview = call("search_packs", action="preview",
                           pack=dict(schemaVersion=1, id="qa-alias", name="合成别名包",
                                     version="1.0.0", sources=[alias]))
            require(preview["items"][0]["blocked"], "blocked source offered by a new pack")
            fresh = dict(name="合成企业乙", url="https://second-qa.invalid/jobs")
            batch = call("search_add", items=[alias, fresh])
            require(batch["added"] == batch["skipped"] == 1, "mixed source batch bypassed block")
        call("search_lifecycle", id=other, phase="active")
        active = visible()
        require(all(k in active and not active[k]["enabled"] and not active[k]["next_at"]
                    for k in (sid, other)), "restore lost identity or rearmed a schedule")
        require(all(r["url"] != alias["url"] for r in active.values()), "blocked alias persisted")
        call("search_config", **config)
    call("search_lifecycle", id=other, phase="delete", confirm=True)
    require(other in call("search_companies")["removed"] and sid in visible(),
            "source deletion lost a sibling or the exclusion marker")
    denied(call, "search_add", items=[dict(sibling, name="合成别名")])
    call("search_lifecycle", id=other, phase="active")
    require(other not in visible(), "releasing a deletion marker re-registered a source")
    call("search_add", items=[sibling])
    require(other in visible() and not visible()[other]["enabled"], "source not safely re-registered")
    print("PASS source block, archive, alias exclusion, deletion and manual restore")
    return sid


def capture_and_decide(call):
    # A pasted notice is local evidence. A browser observation needs a valid preview.
    logs = search_status(call)["logs"]
    denied(call, "search_capture", **dict(NOTICE, kind="browser", items=JOBS))
    for invalid in (dict(JOBS[1], source=SOURCE["url"]), dict(JOBS[1], external_id=MARK),
                    dict(JOBS[1], approval=MARK), dict(JOBS[0], jd="同一条记录存在冲突")):
        denied(call, "search_capture", **NOTICE, items=[JOBS[0], invalid])
    require(not results(call) and search_status(call)["logs"] == logs, "failed capture left evidence")
    first = call("search_capture", **NOTICE, items=JOBS)
    rows = {j["title"]: j for j in results(call)}
    require(first["added"] == len(rows) == 2, "two jobs on one notice collapsed")
    row, other = (rows[j["title"]] for j in JOBS)
    require(all(r["importable"] and r["version"] == 1 and "example.invalid" not in r["jd"]
                for r in rows.values()), "incorrect initial version, eligibility or sanitization")
    require([r["id"] for r in results(call, query="+产品 助理")] == [row["id"]],
            "required term and optional keywords failed")
    require(search_status(call)["logs"][0]["state"] == "partial", "notice implied full coverage")
    leads = call("search_employers")["items"]
    require(len(leads) == 1 and leads[0]["name"] == row["company"] and leads[0]["count"] == 2,
            "employer aggregation lost one of the jobs")

    call("search_lifecycle", name=row["company"], phase="excluded")
    require(not results(call) and not call("search_employers")["items"],
            "excluded employer visible in search or leads")
    denied(call, "search_capture", **NOTICE, items=JOBS)
    denied(call, "search_import", **selection(row))
    call("search_lifecycle", name=row["company"], phase="active")
    require(len(results(call)) == 2, "manual employer restore lost observations")

    denied(call, "search_decision", **decision(row, "approve"))
    for action, label in (("dismiss", "dismissed"), ("reject", "rejected")):
        call("search_decision", **decision(row, action))
        link = NOTICE["url"] + ("?utm_source=qa" if action == "reject" else "")
        repeat = call("search_capture", **dict(NOTICE, url=link),
                      items=[dict(j, source=link) for j in JOBS])
        require(repeat["unchanged"] == 2 and [r["id"] for r in results(call)] == [other["id"]],
                f"recapture bypassed {action} or hid an unrelated job")
        exited = results(call, filter=label)
        require(len(exited) == 1 and exited[0]["id"] == row["id"]
                and exited[0]["decision"] == action and not exited[0]["importable"],
                f"wrong {label} listing or eligibility")
        denied(call, "search_import", **selection(row))
        denied(call, "search_import", **selection(other, row))
        call("search_decision", **decision(row, "restore"))
        denied(call, "search_decision", **decision(row, "restore"))
        require(not results(call, filter="exited") and len(results(call)) == 2,
                f"failed to restore {action}")

    # A material revision needs review again. Old selections remain invalid.
    call("search_decision", **decision(row, "reject"))
    revised = dict(JOBS[0], jd="跟进产品交付，新增用户回访职责。专业不限。")
    require(call("search_capture", **NOTICE, items=[revised])["changed"] == 1,
            "changed notice did not create a new version")
    updated = results(call, filter="changed")
    require(len(updated) == 1 and updated[0]["id"] == row["id"] and updated[0]["version"] == 2
            and updated[0]["importable"] and not updated[0]["decision"]
            and not results(call, filter="exited"), "old decision applied to the new version")
    denied(call, "search_decision", **decision(row, "restore"))
    denied(call, "search_import", **selection(row))
    history = call("search_history", id=row["id"])["items"]
    require([j["jd"] for j in history] == [revised["jd"], row["jd"]]
            and not search_status(call)["missing"], "repeat capture corrupted version history")
    expired = dict(JOBS[1], deadline="2001-01-01 00:00:00")
    call("search_capture", **NOTICE, items=[expired])
    past = results(call, filter="expired")
    require(len(past) == 1 and past[0]["expired"] and not past[0]["importable"],
            "expired job marked eligible")
    denied(call, "search_import", **selection(updated[0], past[0]))
    call("search_decision", **decision(updated[0], "dismiss"))
    call("search_decision", **decision(updated[0], "restore"))
    print("PASS local capture, hidden jobs, stale and mixed imports, expiry and history")
    return updated[0]


def lock_check(call, row, sid):
    pin = secrets.token_hex(12)
    call("pin", old="", pin=pin)
    before = checkpoint(call)
    call("lock")
    require(call("state") == {"locked": True}, "lock exposed the previous snapshot")
    for op, payload in (
        ("search_packs", {"action": "list"}),
        ("search_companies", {}),
        ("search_employers", {}),
        ("search_lifecycle", dict(id=sid, phase="blocked")),
        ("search_capture", dict(NOTICE, items=JOBS)),
        ("search_results", {}),
        ("search_decision", decision(row, "reject")),
        ("search_import", selection(row)),
    ):
        require("锁定" in call(op, reject=True, **payload), f"{op} bypassed the lock")
    call("unlock", pin=pin)
    require(checkpoint(call) == before, "locked command mutated the store")
    search_status(call)
    print("PASS locked search reads, mutations and import")


def private_boundary(call, original, row):
    call_state = call("state")
    for field in ("revision", "jobs", "files", "packets", "messages", "runs", "proposals"):
        require(call_state[field] == original[field], f"discovery modified private {field}")

    request = selection(row)
    denied(call, "search_import", **dict(request, consent=False))
    denied(call, "search_import", **dict(request, versions={row["id"]: row["version"] + 1}))
    denied(call, "search_import", **selection(row, row))
    require(call("search_import", **request)["added"] == 1, "restored job could not be imported")
    again = call("search_import", **request)
    require(again["added"] == 0 and again["duplicate"] == 1, "duplicate formal job created")
    current = call("state")
    old_ids = {j["id"] for j in original["jobs"]}
    new = [j for j in current["jobs"] if j["id"] not in old_ids]
    require(len(new) == 1 and new[0]["source"] == row["source"]
            and new[0]["title"] == row["title"] and new[0]["jd"] == row["jd"],
            "wrong job or version imported")
    require(not any(new[0][k] for k in ("approved", "approval", "pending", "confirmed", "stage",
                                       "source_ok", "qualification_ok", "doc", "sent_packet")),
            "a public observation authorized a private action")
    for field in ("files", "packets", "messages", "runs", "proposals"):
        require(current[field] == original[field], f"import unexpectedly changed {field}")
    print("PASS explicit, version-bound, duplicate-safe import without private side effects")


def run(call):
    original = call("state")
    require(search_status(call)["total"] == 0 and not results(call), "fixture catalog not empty")
    sid = lifecycle(call)
    row = capture_and_decide(call)
    private_boundary(call, original, row)
    lock_check(call, row, sid)
    lanes = {r["id"]: r for r in call("module_status")["workers"]["lanes"]}
    for name in ("model", "search", "browser"):
        require(not any(lanes[name][key] for key in ("running", "waiting", "finished")),
                f"unexpected {name} worker activity")
    print("PASS no model, browser or online collection tasks")


def main():
    exe = example("qa_bridge", "JOBDESK_QA_MCP_DIR", "test: blocked external action")
    with tempfile.TemporaryDirectory(prefix="jobdesk-search06-") as tmp:
        with bridge(exe, Path(tmp).resolve()) as call:
            run(call)


if __name__ == "__main__":
    main()
