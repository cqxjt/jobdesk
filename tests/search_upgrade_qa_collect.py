"""Opt-in QA snapshot of explicitly reviewed public listings only. No desktop or browser."""
import argparse
from collections import Counter
import csv
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import time
from unittest.mock import patch
from urllib.parse import urlsplit

import search_worker
from architecture_offline import environment
from search_upgrade_qa_data import check, clean, digest, evidence, index, link, now, read, sha, write

ALLOW = "仅隔离低频公开只读，遇登录验证限制或跳转停止"
RESTRICTED = re.compile("登录|验证|受限|限制|跳转|访问频繁|禁止|权限|HTTP (?:401|403|405|429)")
ROOT = Path(__file__).resolve().parents[1]


def cohort(file, expected):
    check(sha(file) == expected.lower(), "Cohort changed since review")
    with file.open(encoding="utf-8-sig", newline="") as src:
        rows = list(csv.DictReader(src))
    check(len(rows) == 30 and sorted(Counter(x["tier"] for x in rows).values()) == [10]*3,
          "Expected the three reviewed strata of ten")
    for field in ("slot", "companyId", "url"):
        index(rows, field)
    boards = read(ROOT/"src-tauri/src/companies.json")
    pack = read(ROOT/"extensions/sources/career-agent/reference/offline-candidates.json")
    approved = {(s["name"], s["url"]) for s in boards + pack["candidates"]}
    approved.update(search_worker.BOARDS.values())
    for r in rows:
        check(re.fullmatch(r"[GLS]\d{2}", r["slot"]), "Invalid slot")
        r["allowed"] = (r["authorization"] == ALLOW
                        and not RESTRICTED.search(r["previousObservation"])
                        and (r["name"], r["url"]) in approved
                        and r["driver"] in ("北森招聘","腾讯社招","结构化页面"))
        link(r["url"])
    return rows


def public_error(exc):
    # Persist categories only. Never echo diagnostic bodies, contacts, or tokens.
    error = str(exc)
    match = re.search(r"HTTP (\d{3})", error)
    if match:
        return match.group()
    for key, label in (("跳转","redirect"), ("验证","challenge"), ("登录","login"),
                       ("动态加载","no_structured_data"), ("超时","timeout"),
                       ("无法连接","connection"), ("网络","network"), ("受限","restricted")):
        if key in error:
            return label
    return type(exc).__name__


def fetch(exe, root, row, page_number=1):
    # One worker invocation, no continuation or retry, no inherited profile/proxy keys.
    with tempfile.TemporaryDirectory(dir=root) as tmp, patch.dict(os.environ, environment(tmp), clear=True):
        reply = search_worker.request(exe, tmp, name=row["name"], url=row["url"], page=page_number, next="")
    if "error" in reply:
        raise RuntimeError(reply["error"])
    data = reply["data"]
    page = data["page"]
    check(type(data["authoritative"]) is bool and 1 <= page_number <= 2, "Bad listing")
    if data["authoritative"]:
        search_worker.check_page(data, row["url"], page_number)
    else:
        check(page_number == 1 and page["offset"] == 0 and len(page["jobs"]) == page["total"],
              "Inconsistent visible subset")
    items = []
    for n, job in enumerate(page["jobs"], 1):
        host = urlsplit(job["source"]).hostname
        check(host == urlsplit(row["url"]).hostname or
              (host == "tencent.wd1.myworkdayjobs.com" and row["driver"] == "腾讯社招"),
              "Unexpected detail host")
        item = evidence(f"{row['slot']}-{page['offset']+n:03}", job)
        item.update(sourceName=row["name"], companyId=row["companyId"], tier=row["tier"],
                    channel=row["driver"], slot=row["slot"], day=now()[:10],
                    detailPending=bool(re.search("待核|不完整", job.get("notes",""))))
        items.append(item)
    return dict(status="observed" if items else "empty" if data["authoritative"] else "unverified",
                count=len(items), declared=page["total"], listing=data["authoritative"],
                missing=page["missing"], scope=clean(page["scope"]), items=items)


def collect(args):
    rows = cohort(args.cohort, args.sha256)
    print("Eligible first pages",sum(r["allowed"] for r in rows),"of",len(rows),flush=True)
    if not args.live:
        return
    check(args.out is not None and args.worker_sha256, "Need a fresh folder and reviewed worker hash")
    exe = search_worker.executable()
    binary = sha(exe)
    check(binary == args.worker_sha256.lower(), "Worker changed since review")
    args.out.mkdir(parents=True, exist_ok=False)
    write(args.out/"plan.json", dict(start=now(),workerSHA256=binary,cohortSHA256=args.sha256,
                                    pages=rows,delaySeconds=3))
    pages, jobs = [], []
    started = time.monotonic()
    last = 0
    for r in rows:
        result = {k:r[k] for k in ("name","slot","companyId","authorization","url","driver","tier")}
        if not r["allowed"]:
            result.update(status="not_requested", reason=r["previousObservation"], count=0)
        else:
            time.sleep(max(0, last+3-time.monotonic()))
            begin = time.monotonic()
            result["started"] = now()
            check(sha(exe) == binary, "Worker replaced while collecting, stop")
            try:
                data = fetch(exe,args.out,r)
                jobs.extend(data["items"])
                result.update(data)
            except (RuntimeError, ValueError, AssertionError, KeyError, TypeError,
                    subprocess.SubprocessError, OSError) as exc:
                result.update(status="failed", reason=public_error(exc), count=0)
            last = time.monotonic()
            result.update(elapsed=round(last-begin,3),finished=now())
        write(args.out/(r["slot"]+".json"), result)
        result.pop("items",None)
        pages.append(result)
        print(r["slot"],result["status"],result["count"],result.get("reason",""),flush=True)
    summary = dict(end=now(),elapsed=round(time.monotonic()-started,2),
                   statuses=dict(Counter(p["status"] for p in pages)),
                   raw=len(jobs),unique=len({link(r["source"]) for r in jobs}),pages=pages)
    write(args.out/"rows.json",jobs)
    summary["rowsSHA256"] = sha(args.out/"rows.json")
    write(args.out/"summary.json",summary)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cohort",type=Path,required=True)
    parser.add_argument("--sha256",required=True, help="SHA256 of reviewed 30-row public directory")
    parser.add_argument("--worker-sha256")
    parser.add_argument("--out",type=Path)
    parser.add_argument("--live",action="store_true", help="Query allowed public first pages once")
    collect(parser.parse_args())
