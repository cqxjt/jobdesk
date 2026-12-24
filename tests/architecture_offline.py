"""Black-box architecture regression using only temporary synthetic data.

python -B tests/architecture_offline.py          # release/examples/qa_bridge.exe
python -B tests/architecture_offline.py --full   # also search_check + guarded v1 reader
Set CARGO_TARGET_DIR to the build directory when using an out-of-tree build.
No installation, desktop UI, network service, model, or database input is used.
"""
import argparse
import base64
from contextlib import contextmanager
import json
import os
from pathlib import Path
import secrets
import subprocess
import tempfile
import threading
from unittest.mock import patch


ROOT = Path(__file__).resolve().parents[1]
TARGET = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "src-tauri" / "target")).resolve()
EXAMPLES = TARGET / "release" / "examples"
NO_WINDOW = getattr(subprocess, "CREATE_NO_WINDOW", 0)
PDF = base64.b64encode(b"%PDF-1.4\n% jobdesk synthetic attachment\n%%EOF\n")
MARK = "QA_OFFLINE_73A6"


def require(condition, message):
    if not condition:
        raise AssertionError(message)


def environment(folder):
    env = {key: os.environ[key] for key in ("SystemRoot", "WINDIR", "SystemDrive")
           if key in os.environ}
    for key in ("TEMP", "TMP", "TMPDIR", "HOME", "USERPROFILE", "LOCALAPPDATA", "APPDATA"):
        env[key] = str(folder)
    return env


def example(name, *markers):
    path = (EXAMPLES / (name + ".exe")).resolve(strict=True)
    raw = path.read_bytes()
    known = all(any(s.encode(enc) in raw for enc in ("utf-8", "utf-16le")) for s in markers)
    require(path.name == name + ".exe" and known,
            f"Unrecognized {name} example. Rebuild the release example before testing.")
    return path


@contextmanager
def bridge(exe, folder):
    with subprocess.Popen([str(exe)], cwd=folder, env=environment(folder),
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          creationflags=NO_WINDOW) as proc:
        timer = threading.Timer(90, proc.kill)
        timer.start()

        def line(data):
            proc.stdin.write(data + b"\n")
            proc.stdin.flush()
            raw = proc.stdout.readline()
            require(raw, "qa_bridge exited or timed out")
            return raw.rstrip(b"\r\n")

        def call(op, *, reject=False, **fields):
            reply = json.loads(line(json.dumps(dict(op=op, **fields)).encode()))
            if reject:
                require(set(reply) == {"error"} and reply["error"]
                        and MARK not in reply["error"] and "test: blocked" not in reply["error"],
                        f"{op} should be rejected by the application without echoing input")
                return reply["error"]
            require(set(reply) == {"ok"}, f"{op} failed: {reply.get('error', 'bad envelope')}")
            return reply["ok"]

        try:
            require(line(PDF) == b"READY", "qa_bridge did not initialize a fixture")
            state = call("state")
            require(Path(state["folder"]).resolve(strict=True).is_relative_to(folder),
                    "qa_bridge store was not isolated")
            require(any(j["confirmed"] for j in state["jobs"]) and state["files"],
                    "missing synthetic history or documents")
            require(not state["learned"].get("error") and state["learned"]["rows"],
                    "host did not load local analysis for the synthetic jobs")
            yield call
            proc.stdin.close()
            require(proc.wait(timeout=10) == 0, "qa_bridge did not shut down cleanly")
        finally:
            timer.cancel()
            if proc.poll() is None:
                proc.kill()


def inventory(status):
    rows = status["extensions"]
    by_id = {x["id"]: x for x in rows}
    require(len(by_id) == len(rows), "duplicate source extension")
    for slug, mode in (("structured", "builtin"), ("moka", "builtin"), ("boss", "manual"), ("zhaopin", "manual"),
                       ("career-agent", "reserved")):
        require(by_id["jobdesk.source." + slug]["mode"] == mode, f"unexpected mode for {slug}")
    for row in rows:
        perm = row["permissions"]
        require(row["apiVersion"] == 1 and row["mode"] in ("builtin", "manual", "reserved")
                and all(perm[k] is False for k in ("personalProfile", "database", "application", "model")),
                f"unexpected permissions on {row['id']}")
        if row["mode"] == "builtin":
            require((row["runtime"], row["capabilities"], perm["network"]) ==
                    ("native-page", ["jobs.page.read"], "public-same-origin")
                    and 1 <= row["timeoutSeconds"] <= 95, "builtin reader grant changed")
        else:
            require((row["runtime"], row["capabilities"], perm["network"], row["timeoutSeconds"])
                    == ("none", [], "none", 0), "inactive extension gained an execution grant")


def search(call):
    before = call("state")
    status = call("search_status")
    inventory(status)
    cursor = call("module_status")["feed"]["latest"]
    require(not status["running"] and not status["armed"] and status["total"] == 0
            and not status["logs"] and not status["strategies"], "unexpected initial search state")
    entry = dict(name=MARK, url="https://qa-board.invalid/list")
    bad = dict(name="invalid", url="https://qa-board.invalid/jobs?token=" + MARK)
    call("search_add", items=[entry, bad], reject=True)
    require(call("search_status")["sources"] == status["sources"], "partial batch was committed")
    require(call("module_status", after=cursor)["feed"]["latest"] == cursor,
            "failed source transaction or read emitted an event")
    result = call("search_add", items=[entry, dict(entry, url=entry["url"] + "/")])
    change = changes(call, cursor, "M01")
    require(change["revision"] is None, "source registration touched private revision")
    rows = call("search_status")["sources"]
    require(result["added"] == 1 and len(rows) == len(status["sources"]) + 1,
            "source normalization failed")
    src = next(s for s in rows if s["name"] == MARK)
    require(not src["verified"] and not src["enabled"] and src["state"] == "idle",
            "registration must not authorize collection")
    sid = src["id"]
    call("search_config", ids=[sid], enabled=True, hours=6, reject=True)
    names = {e["name"] for e in status["extensions"] if e["mode"] == "manual"}
    manual = [s["id"] for s in rows if s["name"] in names and not s["extensionEnabled"]]
    require(len(manual) >= 2, "manual sources missing or eligible for automation")
    for key in manual:
        call("search_config", ids=[sid, key], enabled=False, hours=6, reject=True)
    require(call("search_status")["sources"] == rows, "failed configuration changed a source")
    strategy = dict(name=MARK, query="+应用 运营", source=sid, filter="changed")
    call("search_save_strategy", **strategy)
    call("search_save_strategy", **dict(strategy, query="交付"))
    saved = call("search_status")["strategies"]
    require(len(saved) == 1 and saved[0]["query"] == "交付" and saved[0]["source"] == sid,
            "strategy replacement was not isolated")
    call("search_save_strategy", **dict(strategy, source="absent"), reject=True)
    require(call("search_status")["strategies"] == saved, "invalid replacement lost a strategy")
    call("search_remove_strategy", id=saved[0]["id"])
    require(not call("search_status")["strategies"], "strategy removal failed")
    results = call("search_results", query="", source="", filter="", offset=0)
    require(results["total"] == 0 and not results["items"], "private jobs leaked into discovery")
    job = before["jobs"][0]
    call("search_import", ids=[job["id"]], versions={job["id"]: job["version"]},
         consent=True, reject=True)
    after = call("state")
    for field in ("jobs", "files", "messages", "packets", "runs", "revision", "search_profile"):
        require(before[field] == after[field], f"search changed private {field}")
    profile = before["search_profile"]
    require(call("search_provider", profile=profile)["id"] == profile,
            "legacy search_provider routed to the collector")
    print("PASS extension permissions, source transaction, strategies, catalog isolation, legacy route")


def switch_extension(call):
    prior = call("search_status")
    for item in prior["extensions"]:
        if item["mode"] != "builtin":
            call("search_extension_set", id=item["id"], revision=0, enabled=True, reject=True)
    src = next(s for s in prior["sources"] if s["name"] == MARK)
    key = src["extensionId"]
    require(key == "jobdesk.source.structured" and src["extensionEnabled"], "bad synthetic route")
    rev = next(e["revision"] for e in prior["extensions"] if e["id"] == key)
    off = call("search_extension_set", id=key, enabled=False, revision=rev)
    require(off["revision"] == rev + 1 and not off["enabled"], "extension disable failed")
    call("search_extension_set", id=key, enabled=True, revision=rev, reject=True)
    call("search_config", ids=[src["id"]], hours=6, enabled=False, reject=True)
    disabled = call("search_status")
    expected = [dict(s, extensionEnabled=False) if s["extensionId"] == key else s
                for s in prior["sources"]]
    require(disabled["sources"] == expected and any(s["extensionEnabled"] for s in expected),
            "extension disable did not isolate the selected route")
    restored = call("search_extension_restore", id=key, revision=off["revision"])
    require(restored["revision"] == rev + 2 and restored["enabled"], "restore failed")
    call("search_extension_restore", id=key, revision=restored["revision"], reject=True)
    final = call("search_status")
    require(final["sources"] == prior["sources"] and not final["armed"] and not final["running"],
            "extension restore changed sources or authorized a task")
    print("PASS extension disable, stale revision, selective isolation and one-time restore")


def changes(call, cursor, owner):
    feed = call("module_status", after=cursor)["feed"]
    require(feed["v"] == 1 and not feed["reset"] and not feed["more"]
            and feed["next"] == feed["latest"] == cursor + 1 and len(feed["events"]) == 1,
            f"expected one committed event for {owner}")
    event = feed["events"][0]
    require(set(event) == {"kind", "seq", "revision", "modules"}
            and event["seq"] == cursor + 1 and owner in event["modules"]
            and MARK not in json.dumps(event), "event payload or ownership mismatch")
    return event


def runtime(call, initial_documents):
    status = call("module_status")
    require(status["storage"] == 2 and status["revision"] == call("state")["revision"],
            "workspace projection and storage disagree")
    cursor = status["feed"]["latest"]
    call("module_status", after=-1, reject=True)
    reset = call("module_status", after=cursor + 1)["feed"]
    require(reset["reset"] and reset["next"] == cursor and not reset["events"],
            "future cursor must request a fresh snapshot")
    lanes = {r["id"]: r for r in status["workers"]["lanes"]}
    require(all(not r["running"] and not r["waiting"] for r in lanes.values())
            and lanes["analysis"]["finished"] > 0
            and lanes["document"]["finished"] > initial_documents
            and lanes["browser"]["finished"] > 0
            and not any(lanes[k]["finished"] for k in ("model", "search")),
            "worker permit leaked or an external lane ran")
    print("PASS commit events, cursor reset, schema projection and worker release")


def private_workflow(call):
    # The example writes the fixture, drops its vault and opens it again before READY.
    original = call("state")
    files = {f["id"]: f for f in original["files"]}
    done = next(j for j in original["jobs"] if j["confirmed"] and files[j["sent_doc"]]["kind"] == "pdf")
    require(any(p["id"] == done["sent_packet"] and p["job"] == done["id"]
                for p in original["packets"]), "submitted snapshot detached on reopen")
    receipt = next(m for m in original["messages"] if m["kind"] == "receipt" and m["job"] == done["id"])
    require(call("preview", id=done["sent_doc"])["data"] == PDF.decode(), "original bytes changed")
    call("edit", job=dict(done, title=MARK), reject=True)
    call("bind", id=done["id"], doc=next(k for k in files if k != done["doc"]), reject=True)
    call("message", id=receipt["id"], field="bind", job="", reject=True)
    lead = dict(company="合成样例", title="运营测试", jd="专业不限，整理需求和用户反馈。",
                source="https://qa-board.invalid/job/1")
    call("lead_preview", text=json.dumps([dict(lead, approval=MARK)]), reject=True)
    sig = call("lead_preview", text=json.dumps([lead]))["sig"]
    call("lead_import", text=json.dumps([dict(lead, title=MARK)]), sig=sig, reject=True)
    require(call("state")["revision"] == original["revision"], "a rejected write advanced revision")

    cursor = call("module_status")["feed"]["latest"]
    jid = call("create", job=lead)["id"]
    require(changes(call, cursor, "M02")["revision"] == original["revision"] + 1,
            "job creation event did not match its revision")
    job = next(j for j in call("state")["jobs"] if j["id"] == jid)
    call("stage", id=jid, stage="面试中", note="合成样例", due="", reject=True)
    draft = call("tailor_analyze", id=jid)
    call("edit", job=dict(job, jd="专业不限，跟进产品交付和回访。"))
    text = "合成样例\n核对产品需求、记录反馈并跟进交付结果。 " + MARK
    save = dict(id=jid, checked=True, text=text, style=draft["styles"][0], basis=draft["basis"])
    cursor = call("module_status")["feed"]["latest"]
    call("tailor_save", **save, reject=True)
    require(call("state")["files"] == original["files"], "stale draft left an attachment")
    save["basis"] = call("tailor_analyze", id=jid)["basis"]
    doc = call("tailor_save", **save)["doc"]
    require(changes(call, cursor, "M04")["revision"] == call("state")["revision"],
            "material binding and event did not commit together")
    require(MARK in call("preview", id=doc)["text"], "DOCX preview lost selected content")
    after = call("state")
    updated = next(j for j in after["jobs"] if j["id"] == jid)
    require(updated["doc"] == doc and not any(updated[k] for k in
            ("approval", "approved", "pending", "confirmed", "stage", "source_ok", "qualification_ok")),
            "draft granted authority or changed tracking")
    require(after["packets"] == original["packets"] and after["messages"] == original["messages"]
            and next(j for j in after["jobs"] if j["id"] == done["id"]) == done,
            "private edits changed historical evidence")
    cursor = call("module_status")["feed"]["latest"]
    call("stage", id=done["id"], stage="面试中", expected=done["stage"], note="合成进度记录", due="")
    call("stage", id=done["id"], stage="筛选中", expected=done["stage"], note="旧窗口记录",
         due="", reject=True)
    event = changes(call, cursor, "M06")
    tracked = call("state")
    updated = next(j for j in tracked["jobs"] if j["id"] == done["id"])
    require(updated["stage"] == "面试中" and updated["confirmed"] == done["confirmed"]
            and tracked["packets"] == original["packets"] and receipt in tracked["messages"]
            and event["revision"] == tracked["revision"] and "M05" not in event["modules"],
            "tracking changed the submission or its evidence")
    require(call("verify")["count"] == len(files) + 1, "attachment verification failed")
    print("PASS reopened job links, immutable history, stale draft rejection and DOCX round trip")
    return doc


def observation(call):
    # Only the offline receipt validator runs. No site, URL or browser is needed.
    cursor = call("module_status")["feed"]["latest"]
    scope = dict(extensionId="jobdesk.source.boss", query="合成岗位", city="", page=1, limit=1)
    call("observation_begin", scope=scope, consent=False, reject=True)

    def begin():
        ticket = call("observation_begin", scope=scope, consent=True)
        require(ticket["op"] == "jobs.search.visible" and ticket["requestId"]
                and all(ticket[k] == v for k, v in scope.items()), "preview scope changed")
        return {k: ticket[k] for k in ("v", "extensionId", "requestId", "page")}

    empty = dict(op="jobs.observed", items=[], more=False, authoritative=False)
    for change in (dict(page=2), dict(authoritative=True), dict(cookie=MARK)):
        good = dict(begin(), **empty)
        call("observation_preview", reply=dict(good, **change), reject=True)
        call("observation_preview", reply=good, reject=True)
    for payload in (empty, dict(op="jobs.stopped", reason="login-required")):
        reply = dict(begin(), **payload)
        view = call("observation_preview", reply=reply)
        require(view["preview"] == reply and view["imported"] == 0 and view["authoritative"] is False,
                "preview confused interruption, local observations or complete coverage")
        call("observation_preview", reply=reply, reject=True)
        scope["extensionId"] = "jobdesk.source.zhaopin"
    revoked = dict(begin(), **empty)
    call("observation_cancel")
    call("observation_preview", reply=revoked, reject=True)
    require(call("module_status")["feed"]["latest"] == cursor and call("search_status")["total"] == 0,
            "preview changed persisted state")
    print("PASS partial observations, interrupted preview, scope, single use and cancellation")
    return dict(begin(), **empty)


def locking(call, doc, pending):
    pin = secrets.token_hex(12)
    call("pin", old="", pin=pin)
    prior = call("state")
    call("lock")
    require(call("state") == {"locked": True}, "locked state leaked data")
    for op, fields in (("module_status", {}), ("search_status", {}), ("preview", {"id": doc}),
                       ("search_add", {"items": [dict(name=MARK, url="https://locked.invalid/")]})):
        require("锁定" in call(op, reject=True, **fields), f"{op} bypassed the lock")
    call("unlock", pin=pin)
    call("observation_preview", reply=pending, reject=True)
    status = call("search_status")
    require(call("state")["revision"] == prior["revision"] and not status["armed"]
            and not status["running"] and MARK in call("preview", id=doc)["text"],
            "unlock lost data or restarted work")
    print("PASS lock blocks reads and writes, unlock preserves data without scheduling")


def local_workers(exe, folder):
    def run(flag, data):
        result = subprocess.run([str(exe), flag], input=data, cwd=folder, env=environment(folder),
                                capture_output=True, creationflags=NO_WINDOW, timeout=15, check=True)
        require(MARK.encode() not in result.stdout + result.stderr, f"{flag} leaked rejected fields")
        return result.stdout

    def analyze(task):
        data = json.dumps(dict(v=1, task=task)).encode()
        reply = json.loads(run("--analysis-v1", data))
        require(reply["v"] == 1, "analysis protocol changed")
        return reply["result"]

    job = dict(company="样例", title="运营", jd="整理产品意见", source="https://qa.invalid/1",
               approval=MARK, confirmed=MARK, source_ok=True, recipient=MARK)
    rows = analyze({"parse": {"answer": json.dumps([job])}})["Ok"]["candidates"]
    require(len(rows) == 1 and rows[0]["source"] == job["source"]
            and not {"approval", "confirmed", "source_ok", "recipient"}.intersection(rows[0]),
            "analysis accepted private or approval fields")
    require("Err" in analyze({"parse": {"answer": "[]", "key": MARK}}),
            "analysis accepted an extra credential field")
    weights = [30, 20, 20, 10, 10, 10]
    row = dict(points=[2, None, 0, 1, 2, 2], weights=weights, bonus=0, shift=0)
    score = analyze({"score": {"base": weights, "rows": [row]}})["Ok"]["scores"][0]
    require((score["low"], score["high"]) == (55, 75), "unknown score lost its range")
    invalid = MARK.encode()
    frame = b"JD01\x02" + len(invalid).to_bytes(4, "little") + invalid
    reply = run("--document-v1", frame)
    require(reply[:5] == b"JD01\xff" and len(reply) - 9 == int.from_bytes(reply[5:9], "little"),
            "corrupt document did not produce a framed error")
    require(not any(folder.rglob("desk.sqlite3*")), "standalone worker opened a vault")
    print("PASS analysis field filtering and document worker error isolation")


def search_processes(folder):
    from search_worker import executable, request

    # Reuse the existing binary guard and response checks. Even if the field
    # validator regresses, the empty URL cannot be resolved or sent anywhere.
    env = environment(folder)
    with patch.dict(os.environ, dict(env, CARGO_TARGET_DIR=str(TARGET)), clear=True):
        worker = executable()
        image = worker.read_bytes()
        for flag in (b"--analysis-v1", b"--document-v1", b"--browser-observation-v1"):
            require(flag in image, "missing worker entry point in release executable")
        local_workers(worker, folder)
        scope = dict(v=1, op="jobs.search.visible", requestId="offline-1",
                     extensionId="jobdesk.source.zhaopin", query="运营", city="", page=1, limit=2)
        stopped = dict(v=1, op="jobs.stopped", requestId=scope["requestId"], page=1,
                       extensionId=scope["extensionId"], reason="verification-required")
        preview = subprocess.run([str(worker), "--browser-observation-v1"], cwd=folder, env=env,
                                 input=json.dumps([scope, stopped]).encode(), capture_output=True,
                                 timeout=15, creationflags=NO_WINDOW, check=True)
        require(json.loads(preview.stdout) == stopped and not list(folder.rglob("desk.sqlite3*")),
                "release worker started the desktop, opened a database or changed the stop reason")
        print("PASS release executable entry points, isolated app directory and browser stop reason")
        for fields, expected in [({"v": 2}, "字段"), ({"page": 0}, "字段"),
                                 ({"owner": MARK}, "无效"), ({"name": "字" * 7000}, "过大")]:
            error = request(worker, str(folder), url="", **fields).get("error", "")
            require(expected in error and MARK not in error, "page worker rejection failed")
    # With no arguments search_check starts its own fixture child per page.
    harness = example("search_check", "取消测试", "受阻测试")
    result = subprocess.run([str(harness)], cwd=folder, env=env, stdin=subprocess.DEVNULL,
                            capture_output=True, timeout=100, creationflags=NO_WINDOW, check=True)
    require("故障隔离、手动暂停与晚到结果检查通过" in result.stdout.decode(),
            "search_check did not finish its offline branch")
    print("PASS page worker validation, interrupted fixture scan, restart and cancellation")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--full", action="store_true", help="also require both offline search binaries")
    args = parser.parse_args()
    exe = example("qa_bridge", "JOBDESK_QA_MCP_DIR", "test: blocked external action")
    with tempfile.TemporaryDirectory(prefix="jobdesk-architecture-") as tmp:
        folder = Path(tmp).resolve()
        local_workers(exe, folder)
        with bridge(exe, folder) as call:
            lanes = call("module_status")["workers"]["lanes"]
            initial_documents = next(r["finished"] for r in lanes if r["id"] == "document")
            search(call)
            switch_extension(call)
            doc = private_workflow(call)
            pending = observation(call)
            locking(call, doc, pending)
            runtime(call, initial_documents)
        if args.full:
            search_processes(folder)
        else:
            print("SKIP standalone search processes (use --full)")


if __name__ == "__main__":
    main()
