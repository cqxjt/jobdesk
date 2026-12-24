"""Offline search QA. See search_upgrade_qa.md. Never changes the installed app."""
import argparse
import json
from pathlib import Path
import tempfile
import time

from search_upgrade_qa_data import (PUBLIC, check, checked_read, cohort, digest, index, now, prepare,
                                    read, sample, sha, write)
from search_upgrade_qa_metrics import compare, historical, observe, score, summarize, validate_reviews


def simulated_rules(default):
    # No credentials, personal history, school name or real owner. The product
    # currently implements undergraduate and pre-sales policy in code.
    # Entirely synthetic fixture, independent of workstation or owner settings.
    return dict(default, year=2030, major="工业设计", college="", cities="",
                directions="用户研究、交互设计、设计运营",
                note="合成测试场景 A。用于对照资格、方向和未披露条件。",
                no_code=True, no_experience=True, floor=0)


def set_profile(call, profile):
    before = call("state")
    if profile == "simulated":
        rules = simulated_rules(before["rules"])
        call("rules",rules=rules)
        configured = call("state")
        check(configured["rules"] == rules, "Failed to set simulated isolation profile")
        for key in ("files","packets","messages","runs","owner"):
            check(configured.get(key)==before.get(key),f"Rule edit modified {key}")
        return configured
    return before


def blind_guard(args, records, fixture):
    check(len(records)>=200 and len({r["source"] for r in records})==len(records)
          and len({r["duty"] for r in records})==len(records), "Insufficient distinct blind jobs")
    if args.unlabelled_diagnostic:
        check(not args.cert and not args.labels, "Keep unlabelled diagnostics separate")
        return
    check(args.cert and args.labels, "Freeze independent human review before scoring")
    cert = read(args.cert)
    check(cert["labelsHash"] == sha(args.labels), "Review changed")
    validate_reviews(records,read(args.labels),cert,sha(fixture))


def payload(row, form="legacy"):
    # Use a separate synthetic notice per ID. Do not transmit scores, labels, notes,
    # historical employer links, private details or adversarial extra fields.
    job = {k: row[k] for k in PUBLIC if k != "company" and row.get(k)}
    job["company"] = "企业"+digest(row["company"])[:12]
    job["source"] = "https://review.invalid/facts/"+digest(row["id"])[:24]
    body = dict(kind="notice", name="离线复核", url=job["source"], items=[job])
    if form == "notice":
        # Only the existing heading and original JD. Explicit selection is for the
        # temporary notice preview, never an application or a real approval.
        body.update(name=job["company"],confirmed=True,
                    notice={"text":"岗位名称："+job["title"]+"\n"+job["jd"]})
    return body


def pages(call, by_link):
    observed = {}
    calls = 0
    while len(observed) < len(by_link):
        page = call("search_results",offset=len(observed))
        calls += 1
        check(page["total"] == len(by_link) and page["items"], "Truncated results or unexpected total")
        for item in page["items"]:
            expected = by_link.get(item["source"])
            check(expected and expected["id"] not in observed, "Duplicate or foreign result")
            key = expected["id"]
            check(item["jd"] == expected["jd"] and item["title"] == expected["title"],
                  f"Text changed in replay at {key}")
            observed[key] = observe(item)
    return observed, calls


def replay(args):
    from architecture_offline import bridge, example
    start = time.monotonic()
    exe = example("qa_bridge","JOBDESK_QA_MCP_DIR","test: blocked external action")
    binary_hash = sha(exe)
    check(binary_hash == args.bridge_sha256.lower(), "QA bridge changed since review")
    suite = args.suite
    fixture = args.inputs/(suite+".json")
    records = checked_read(args.inputs,fixture.name)
    index(records)
    check(records, "Empty evaluation set, no score or pass possible")
    if suite=="blind":
        blind_guard(args, records, fixture)
    else:
        check(not args.unlabelled_diagnostic and not args.cert and not args.labels,
              "Blind flags require the separate blind suite")
    args.out.mkdir(parents=True,exist_ok=False)
    run = dict(suite=suite,started=now(),inputHash=sha(fixture),binarySHA256=binary_hash,
               transport="isolated_notice",profile=args.profile,api=["search_capture","search_results"],
               form=args.form,unlabelledDiagnostic=args.unlabelled_diagnostic)
    if args.cert:
        run["reviewHash"] = sha(args.labels)
    with tempfile.TemporaryDirectory(dir=args.out.resolve(),prefix="bridge-") as tmp:
        with bridge(exe,Path(tmp)) as call:
            before = set_profile(call, args.profile)
            run["fixtureRulesHash"] = digest(json.dumps(before.get("rules"),sort_keys=True))
            check(call("search_results")["total"]==0,"Nonempty fixture")
            by_link = {}
            for r in records:
                body = payload(r,args.form)
                result = call("search_capture", **body)
                check(result["added"]==1 and not result["changed"] and not result["unchanged"],
                      f"Unexpected duplicate or version at {r['id']}")
                by_link[body["url"]] = r
            predictions, calls = pages(call,by_link)
            check(len(predictions)==len(records), "Unscored rows")
            after = call("state")
            for key in ("revision","jobs","files","packets","messages","runs","proposals","rules","owner"):
                check(before.get(key)==after.get(key),f"Private {key} changed")
            status = call("search_status")
            check(not status["running"] and not status["armed"] and status["total"]==len(records),
                  "Unexpected external or schedule state")
            workers = {r["id"]:r for r in call("module_status")["workers"]["lanes"]}
            for k in ("model","browser","search"):
                check(not any(workers[k][x] for x in ("running","waiting","finished")),f"Unexpected {k} call")
    check(sha(exe)==binary_hash and sha(fixture)==run["inputHash"], "Replay inputs changed")
    run.update(predictions=predictions, pages=calls, seconds=round(time.monotonic()-start,3),
               finished=now(),summary=summarize(predictions),privateUnchanged=True)
    # Reference data is opened only after the isolated prediction process terminates.
    if suite=="fixed":
        run["historical"] = historical(records, checked_read(args.inputs,"reference.json"),predictions)
    if args.before:
        run["changes"] = compare(read(args.before),run)
    write(args.out/"run.json",run)
    summary = dict(run["summary"])
    summary["quoteReview"] = len(summary["quoteReview"])
    summary.pop("evidenceFields")
    print(json.dumps(dict(suite=suite,profile=args.profile,seconds=run["seconds"],
                          summary=summary),ensure_ascii=False))


def evaluate(args):
    run, cert = read(args.run), read(args.cert)
    check(sha(args.inputs)==run["inputHash"] and sha(args.labels)==cert["labelsHash"],
          "Snapshot or reviewed labels changed")
    result = score(read(args.inputs),read(args.labels),run,cert)
    write(args.out,result)
    print(json.dumps(result["checks"]))
    if not result["passAll"]:
        raise SystemExit(2)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="cmd",required=True)
    def command(action, required):
        p = sub.add_parser(action.__name__)
        for f in required.split():
            p.add_argument("--"+f, type=Path, required=True)
        p.set_defaults(action=action)
        return p
    p = command(prepare,"archive history comparison exposed pool out")
    p.add_argument("--history-day",required=True)
    command(cohort,"snapshot out")
    p = command(sample,"frozen out")
    p.add_argument("--snapshots",type=Path,nargs="+",required=True)
    p.add_argument("--seed",required=True)
    p.add_argument("--size",type=int,default=200)
    p = command(replay,"inputs out")
    p.add_argument("--suite",choices=["fixed","challenge","archive","cohort","blind"],required=True)
    p.add_argument("--bridge-sha256",required=True)
    p.add_argument("--profile",choices=["bridge_fixture","simulated"],default="bridge_fixture")
    p.add_argument("--form",choices=["legacy","notice"],default="legacy",
                   help="Original items-only payload, or include the selected title and JD as notice text")
    p.add_argument("--cert",type=Path)
    p.add_argument("--labels",type=Path)
    p.add_argument("--unlabelled-diagnostic",action="store_true",
                   help="Only for QA-isolated, unscored blind transport checks. Never for acceptance.")
    p.add_argument("--before",type=Path)
    command(evaluate,"inputs run labels cert out")
    args = parser.parse_args()
    args.action(args)


if __name__=="__main__":
    main()
