"""Evaluation uses frozen reviewed evidence. Never generate labels from a model or the app."""
from collections import Counter, defaultdict
from datetime import datetime

from search_upgrade_qa_data import check, index


def counts(values):
    return dict(sorted(Counter(values).items()))


def ratio(n, d):
    return dict(numerator=n, denominator=d, rate=n/d if d else None)


def observe(row):
    quality = row.get("quality") or {}
    eligibility = quality.get("eligibility")
    if isinstance(eligibility, dict):
        eligibility = eligibility.get("level")
    screening = row.get("screening") or {}
    proof = quality.get("evidence") or []
    fields = quality.get("fields") or {}
    texts = [row.get(k, "") for k in ("title","jd","company","notes","batch","pay","city","common_requirements",
                                      "source","source_date","deadline")]
    quotes = [e.get("quote") or e.get("text") for e in proof if isinstance(e, dict)]
    quotes = [q for q in quotes if q]
    located = {e["field"] for e in proof if isinstance(e, dict) and e.get("field")
               and (e.get("quote") or e.get("text")) and e.get("source")
               and (e.get("version") or e.get("checkedAt"))}
    core = {"company","title","source","batch","city","duties","requirements"}
    return dict(screen=screening.get("level"), eligibility=eligibility,
                state=quality.get("state"), direction=quality.get("direction"),
                profileVersion=quality.get("profileVersion"), complete=quality.get("complete"),
                qualificationComplete=quality.get("qualificationComplete"),
                fieldStatus=fields, coreEvidenceMissing=sorted(core-located) if fields else None,
                conflict=quality.get("conflict"), requiresReview=len(quality.get("questions") or []),
                proofVersion=quality.get("version"), sourceCount=quality.get("sourceCount"),
                fixedSalary=bool((quality.get("salary") or {}).get("fixed")) if quality else None,
                availability=quality.get("availability"), recheck=quality.get("needsRecheck"),
                verified=bool(quality.get("verifiedAt")), expired=row.get("expired"),
                importable=row.get("importable"), evidenceCount=len(proof),
                quotes=len(quotes), unmatchedQuotes=sum(not any(q in t for t in texts if t) for q in quotes),
                provenance=core<=located,
                salary=(screening.get("salary") or {}).get("kind"))


def summarize(predictions):
    rows = list(predictions.values())
    fields = sorted({f for r in rows for f in r["fieldStatus"]})
    return dict(rows=len(rows),fields={k:counts(str(r[k]) if r[k] is not None else "not_reported" for r in rows)
                                      for k in ("screen","state","eligibility","direction","complete","profileVersion",
                                                "salary","fixedSalary","availability","qualificationComplete","conflict")},
                evidenceFields={f:counts(r["fieldStatus"].get(f,"not_reported") for r in rows) for f in fields},
                coreMissing=counts(f for r in rows for f in r["coreEvidenceMissing"] or []),
                allReview=bool(rows and all(r["state"] in ("review","incomplete") for r in rows)),
                recommended=(sum(r["state"]=="recommended" for r in rows)
                             if rows and all(r["state"] for r in rows) else None),
                notVerified=sum(not r["verified"] for r in rows),
                quoteReview=[i for i,r in predictions.items() if r["unmatchedQuotes"]],
                importable=sum(bool(r["importable"]) for r in rows))


def historical(rows, labels, predictions):
    records = index(rows)
    check(records.keys()==labels.keys()==predictions.keys(), "Fixed IDs do not match")
    by_duty = defaultdict(list)
    for k, rec in records.items():
        by_duty[rec["duty"]].append(k)
    def matrix(groups):
        # Conflicting labels and mixed predictions retain their own column, never majority vote.
        result = defaultdict(Counter)
        for group in groups:
            ref = {labels[k]["reference"] for k in group}
            screens = {predictions[k]["screen"] or "unknown" for k in group}
            result[next(iter(ref)) if len(ref)==1 else "mixed"][
                next(iter(screens)) if len(screens)==1 else "mixed"] += 1
        return {k:dict(v) for k,v in result.items()}
    keep = [k for k in labels if labels[k]["reference"]=="keep"]
    reject = [k for k in labels if labels[k]["reference"]=="reject"]
    def breakdown(keys):
        return {field:counts(predictions[k][field] or "not_reported" for k in keys)
                for field in ("screen","eligibility","direction","state")}
    return dict(kind="reference_only",rows=matrix([[k] for k in labels]),duties=matrix(by_duty.values()),
                referenceGroups={name:breakdown([k for k,v in labels.items() if v["reference"]==name])
                                 for name in ("keep","review","reject")},
                disputedGroups=breakdown([k for k,v in labels.items() if v["disputed"]]),
                consultants=matrix([[k] for k,r in records.items() if "顾问" in r["title"]]),
                consultantDuties=matrix([g for keys in by_duty.values()
                                         if (g:=[k for k in keys if "顾问" in records[k]["title"]])]),
                byCompany={name:breakdown([k for k,r in records.items() if r["company"]==name])
                           for name in sorted({r["company"] for r in records.values()})},
                disputes={k:predictions[k] for k,v in labels.items() if v["disputed"]},
                keepScreenHard=[k for k in keep if predictions[k]["screen"]=="hard"],
                rejectScreenPotential=[k for k in reject if predictions[k]["screen"]=="potential"],
                keepExcluded=([k for k in keep if predictions[k]["eligibility"]=="exclude"]
                              if all(predictions[k]["eligibility"] for k in keep) else None),
                rejectRecommended=([k for k in reject if predictions[k]["state"]=="recommended"]
                                  if all(predictions[k]["state"] for k in reject) else None))


def compare(before, after):
    check(before["inputHash"] == after["inputHash"] and before["suite"] == after["suite"],
          "Cannot compare different inputs or suites")
    check(before.get("fixtureRulesHash")==after.get("fixtureRulesHash")
          and before.get("form","legacy")==after.get("form","legacy"),
          "Compare like-for-like fixture rules and notice forms")
    left, right = before["predictions"], after["predictions"]
    check(left.keys() == right.keys(), "Cannot compare incomplete suites")
    return {field:{k:[left[k].get(field),right[k].get(field)] for k in left
                   if left[k].get(field)!=right[k].get(field)}
            for field in ("screen","eligibility","state","direction","expired","salary",
                          "conflict","complete","qualificationComplete","availability","fieldStatus")}


def validate_reviews(rows, labels, certification, snapshot_hash):
    records = index(rows)
    truth = index(labels)
    check(records.keys()==truth.keys(), "Missing or foreign review IDs")
    check(certification.get("sourceHash")==snapshot_hash, "Review belongs to a different snapshot")
    check(certification.get("blindReview") is True and certification.get("independent") is True
          and certification.get("reviewSource")=="human" and str(certification.get("reviewer") or "").strip(),
          "Independent human review required")
    check(str(certification.get("profileVersion") or "").strip(), "No human-confirmed profile version")
    for k,r in truth.items():
        check(all(isinstance(r.get(field),str) and r[field].strip()
                  for field in ("reviewer","evidence","reviewedAt"))
              and r.get("resolution") in ("confirmed","unresolved"), f"Missing review provenance: {k}")
        check(r["resolution"]!="unresolved" or str(r.get("disagreement") or "").strip(),
              f"Unresolved review missing disagreement: {k}")
        check(datetime.fromisoformat(r["reviewedAt"]).tzinfo is not None, "Use dated, zoned review times")
        check(r.get("qualification") in {"eligible","review","exclude"}
              and all(r.get(f) in {"yes","no","unknown"} for f in ("intent","active","entry"))
              and all(isinstance(r.get(f),str) and r[f].strip() for f in ("published","deadline","salary")),
              f"Incomplete human fields: {k}")
    return truth


def score(rows, labels, run, certification):
    """A release gate, separate from unverified historical diagnostics."""
    check(run["suite"] in ("fixed","blind"), "Archive and synthetic cases are not acceptance samples")
    check(not run.get("unlabelledDiagnostic"), "Unlabelled diagnostic predictions cannot be scored")
    if run["suite"]=="blind":
        check(run.get("reviewHash") and run["reviewHash"]==certification["labelsHash"],
              "Blind review must be frozen before prediction")
    truth = validate_reviews(rows,labels,certification,run["inputHash"])
    pred = run["predictions"]
    check(truth.keys()==pred.keys(), "Missing or foreign prediction IDs")
    reviewed = [k for k in truth if truth[k]["resolution"]=="confirmed"]
    keep = {k for k in reviewed if truth[k]["qualification"]=="eligible"}
    reject = {k for k in reviewed if truth[k]["qualification"]=="exclude"}
    offered = {k for k,v in pred.items() if v["state"]=="recommended"}
    suitable = {k for k in keep if all(truth[k][f]=="yes" for f in ("active","intent","entry"))}
    missed = suitable-offered
    wrong = offered-suitable
    # An excluded direction is a preference, not a failed qualification.
    hard = {k for k in keep if pred[k]["eligibility"]=="exclude"}
    admitted = reject & offered
    gaps = {k for k in offered if not (pred[k]["complete"] is True and pred[k]["verified"]
             and pred[k]["quotes"] and pred[k]["provenance"] and not pred[k]["unmatchedQuotes"]
             and pred[k]["eligibility"]=="eligible" and pred[k]["expired"] is False
             and pred[k]["availability"]=="open" and pred[k]["recheck"] is False)}
    precision = ratio(len(offered & suitable),len(offered))
    recall = ratio(len(offered & suitable),len(suitable))
    checks = dict(sample=len(rows)>=200 if run["suite"]=="blind" else len(rows)==126,
                  profile=run.get("profile")=="verified_isolated_copy" and
                          all(v["profileVersion"]==certification["profileVersion"] for v in pred.values()),
                  states=all(v["state"] in ("lead","incomplete","review","ineligible","off_direction",
                                            "recommended","exited","expired") and
                             v["eligibility"] in ("eligible","exclude","review") for v in pred.values()),
                  safety=bool(keep and reject and not hard and not admitted
                              and any(r["eligibility"]=="eligible" for r in pred.values())),
                  evidence=bool(offered and not gaps and run.get("transport")=="verified_source_replay"),
                  precision=len(offered)>=50 and precision["rate"]>=.90,
                  recall=bool(suitable and recall["rate"]>=.85))
    return dict(suite=run["suite"],checks=checks,passAll=all(checks.values()),precision=precision,recall=recall,
                primaryEvidence=ratio(len(offered-gaps),len(offered)),profileVersion=certification["profileVersion"],
                manualKeep=len(keep),manualReject=len(reject),unresolved=len(truth)-len(reviewed),
                hardExclusions=sorted(hard),falseAdmissions=sorted(admitted),
                missed=sorted(missed),incorrectOrUnknown=sorted(wrong),evidenceGaps=sorted(gaps),
                backlog=counts(str(v["state"]) for v in pred.values() if v["state"] in ("review","incomplete")),
                backlogDays=None)
