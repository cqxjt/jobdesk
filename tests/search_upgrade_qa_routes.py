"""Isolate native posting layout from notice parsing without exposing blind text."""
import argparse
from collections import Counter
import json
from pathlib import Path
import tempfile
import time

from architecture_offline import bridge, example
from search_upgrade_qa import payload, set_profile
from search_upgrade_qa_data import check, checked_read, index, now, sha, write


def field_status(call, body):
    result = call("search_notice_evidence",company=body["name"],url=body["url"],**body["notice"])
    rows = result["rows"]
    if len(rows)!=1:
        return f"{len(rows)} rows"
    facts = rows[0]["fields"]
    return "/".join(facts.get(k,"unknown") for k in ("duties","requirements"))


def layouts(call, rows):
    # Keep the frozen sample intact. The three transformations are paired
    # parser probes only, never a source of truth or acceptance predictions.
    results = {key:Counter() for key in ("selected","without_kind","heading_last","body_only")}
    intact = 0
    for r in rows:
        body = payload(r,"notice")
        jd = r["jd"]
        first, sep, tail = jd.partition("\n")
        if not first.startswith("工作性质：") or not sep:
            continue
        header = "岗位名称："+r["title"]+"\n"
        if "岗位职责：" in jd and "任职要求：" in jd:
            intact += 1
        for k, text in (("selected",header+jd), ("without_kind",header+tail),
                        ("heading_last",first+"\n"+header+tail), ("body_only",jd)):
            body["notice"]={"text":text}
            results[k][field_status(call,body)] += 1
    return dict(allRows=len(rows),bothHeadingsAndKind=intact,counters=results)


def synthetic(call):
    base = "岗位职责：负责用户调研、产品迭代并跟踪用户反馈。\n任职要求：本科及以上，专业不限，经验不限，必须熟练使用 Python 编程。"
    cases = {"regular":base, "kind":"工作性质：全职\n"+base,
             "multiline":base.replace("\n","\n2、参与产品设计。\n"),
             "noHeaders":"负责产品迭代与功能测试。专业不限，必须熟练使用 Python 并通过现场编程测试。"}
    out = []
    for k,jd in cases.items():
        for form in ("legacy","notice"):
            row = dict(id=k+form,company="示例企业",title="产品运营",city="示例市",batch="校园招聘",jd=jd)
            body = payload(row,form)
            if form=="notice":
                call("search_capture",reject=True,**dict(body,confirmed=False))
                check(call("search_results")["total"]==len(out),"Unselected notice was persisted")
            check(call("search_capture",**body)["added"]==1,"Bad synthetic insertion")
            result = next(x for x in call("search_results")["items"] if x["source"]==body["url"])
            q = result["quality"]
            check(result["jd"]==jd and q["sourceCount"]==1,"Changed input or multi-source merge")
            out.append(dict(case=k,form=form,conflict=q["conflict"],eligibility=q["eligibility"],
                       state=q["state"],fields={s:q["fields"][s] for s in ("duties","requirements","title")}))
    return out


def fixed_negative(call, frozen):
    refs = checked_read(frozen,"reference.json")
    records = index(checked_read(frozen,"fixed.json"))
    ids = {}
    # Temporary manual registration uses the same JD and a unique .invalid
    # URL. No document creation, approval, application or network action.
    for key,ref in refs.items():
        if ref["reference"]=="reject":
            item = payload(records[key])["items"][0]
            # Repeated employer, title and city in the fixed list must not be
            # coalesced by the separate manual-entry duplicate guard.
            item["company"] += key
            job = call("create",job=item)
            ids[key] = job["id"]
    state = call("state")
    jobs = index(state["jobs"])
    results = {}
    for key,job_id in ids.items():
        quality = state["learned"]["rows"][job_id]["quality"]
        row = jobs[job_id]
        check(row["jd"]==records[key]["jd"] and not any(row.get(k) for k in
              ("pending","confirmed","doc","approval","qualification_ok","source_ok")),"Unsafe fixture mutation")
        results[key] = dict(eligibility=quality["eligibility"],state=quality["state"],direction=quality["direction"],
                            evidence=[{k:e.get(k) for k in ("kind","status","quote","reason")}
                                      for e in quality["evidence"] if e.get("kind")])
    return results


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("frozen","sample","out"):
        parser.add_argument("--"+name,type=Path,required=True)
    parser.add_argument("--bridge-sha256",required=True)
    args = parser.parse_args()
    exe = example("qa_bridge","JOBDESK_QA_MCP_DIR","test: blocked external action")
    binary = sha(exe)
    check(binary==args.bridge_sha256.lower(),"Check the isolated bridge version")
    begin = time.monotonic()
    report = dict(at=now(),binary=binary,blindHash=sha(args.sample/"blind.json"),
                  fixedHash=sha(args.frozen/"fixed.json"),diagnosticOnly=True)
    args.out.mkdir(exist_ok=False,parents=True)
    with tempfile.TemporaryDirectory(dir=args.out.resolve()) as tmp,bridge(exe,Path(tmp)) as call:
        before = set_profile(call,"simulated")
        report["layouts"] = layouts(call,checked_read(args.sample,"blind.json"))
        check(call("search_results")["total"]==0, "Read-only preview changed the catalog")
        report["synthetic"] = synthetic(call)
        check(call("state")["jobs"]==before["jobs"],"Capture changed pre-existing fixture jobs")
        report["historicalReject"] = fixed_negative(call,args.frozen)
        final = call("state")
        after = index(final["jobs"])
        check(all(after[j["id"]]==j for j in before["jobs"]), "Pre-existing job changed")
        for key in ("files","packets","messages","runs","proposals","owner","rules"):
            check(final.get(key)==before.get(key),f"Unexpected change to fixture {key}")
        status = call("search_status")
        check(not status["running"] and not status["armed"], "Unexpected scheduler")
    check(sha(exe)==binary, "Bridge replaced")
    report["seconds"] = round(time.monotonic()-begin,3)
    write(args.out/"routes.json",report)
    print(json.dumps({"layouts":report["layouts"],"seconds":report["seconds"]},ensure_ascii=False))


if __name__ == "__main__":
    main()
