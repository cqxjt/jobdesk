"""Isolate Job.refresh from notice interpretation. This API returns no recommendation."""
import argparse
from collections import Counter
import json
from pathlib import Path
import subprocess
import tempfile
import time

from architecture_offline import NO_WINDOW, environment, example
from search_upgrade_qa import payload, simulated_rules
from search_upgrade_qa_data import check, checked_read, digest, index, now, read, sha, write


def fixture(profile):
    base = dict(blocked="保险公司;人寿保险;财产保险;保险集团;保险经纪;保险代理;人保寿险",
                cities="厦门、南京", college="", directions="AI 应用、海外、汽车",
                english_support=True, floor=0, major="测试管理", no_code=True,
                no_experience=True, note="", overseas=True, year=2026)
    return simulated_rules(base) if profile=="simulated" else base


def batch(exe, root, rules, records):
    index(records)
    data = [rules]+[payload(r)["items"][0] for r in records]
    lines = "".join(json.dumps(row,ensure_ascii=False)+"\n" for row in data)
    with tempfile.TemporaryDirectory(dir=root.resolve()) as tmp:
        run = subprocess.run([str(exe)],cwd=tmp,env=environment(tmp),input=lines.encode(),
                             capture_output=True,creationflags=NO_WINDOW,timeout=90)
    check(run.returncode==0 and not run.stderr, "Screen failed. Private output suppressed.")
    responses = [json.loads(s) for s in run.stdout.splitlines()]
    check(len(responses)==len(records), "Truncated output")
    for w in responses:
        check(w["level"] in {"candidate","exclude","expired"} and isinstance(w["hard"],list)
              and (w["level"]=="expired" or bool(w["hard"])==(w["level"]=="exclude")),
              "Unexpected screen format")
    return {r["id"]:w for r,w in zip(records,responses,strict=True)}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--inputs",type=Path,required=True)
    parser.add_argument("--out",type=Path,required=True)
    parser.add_argument("--bridge-run",type=Path,required=True)
    parser.add_argument("--screen-sha256",required=True)
    parser.add_argument("--before",type=Path)
    args = parser.parse_args()
    started = time.monotonic()
    exe = example("screen_catalog","provide public screening rules","invalid public position")
    binary = sha(exe)
    check(binary==args.screen_sha256.lower(),"Check screen_catalog version")
    ref = read(args.bridge_run)
    profile = ref["profile"]
    suite = ref["suite"]
    rules = fixture(profile)
    check(profile in ("simulated","bridge_fixture") and
          digest(json.dumps(rules,sort_keys=True))==ref["fixtureRulesHash"], "Different rule sets")
    check(suite in ("fixed","challenge","blind","cohort","archive"),"Unexpected fixture")
    if suite=="blind":
        check(ref.get("unlabelledDiagnostic") is True,"Only unscored diagnostics here")
    name = suite+".json"
    check(sha(args.inputs/name)==ref["inputHash"], "Wrong input snapshot")
    records = checked_read(args.inputs,name)
    args.out.mkdir(parents=True,exist_ok=False)
    report = dict(started=now(),suite=suite,profile=profile,fixtureRulesHash=ref["fixtureRulesHash"],
                  screenSHA256=binary,bridgeRunSHA256=sha(args.bridge_run),inputHash=ref["inputHash"],
                  diagnosticOnly=True)
    outputs = batch(exe,args.out,rules,records)
    check(sha(exe)==binary and outputs.keys()==ref["predictions"].keys(), "Engine or IDs changed")
    # Expiry is an independent state and can mask level=exclude.
    direct = {i for i,r in outputs.items() if r["hard"]}
    integrated = {i for i,r in ref["predictions"].items() if r["eligibility"]=="exclude"}
    report.update(predictions=outputs,hardOnlyDirect=sorted(direct-integrated),
                  hardOnlyBridge=sorted(integrated-direct),levels=dict(Counter(w["level"] for w in outputs.values())))
    if args.before:
        old=read(args.before)
        check(all(old[k]==report[k] for k in ("suite","profile","fixtureRulesHash","inputHash"))
              and old["predictions"].keys()==outputs.keys(),"Cannot compare different data")
        report["changed"]=[k for k,v in outputs.items() if old["predictions"][k]!=v]
    report["seconds"] = round(time.monotonic()-started,3)
    write(args.out/"screen.json",report)
    print(suite,profile,report["seconds"],report["levels"],
          "direct-only",len(direct-integrated),"bridge-only",len(integrated-direct))


if __name__ == "__main__":
    main()
