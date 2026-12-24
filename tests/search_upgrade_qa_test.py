"""Pure QA harness checks. All inputs below are synthetic arithmetic examples."""
from pathlib import Path
import tempfile
from types import SimpleNamespace
import unittest

from search_upgrade_qa import blind_guard, pages, payload
from search_upgrade_qa_data import (checked_read, draw, evidence, exposure_sets, link,
                                    partition, sha, write)
from search_upgrade_qa_metrics import compare, ratio, score


def synthetic(i):
    return dict(id=str(i),source=f"https://t{i}.example.org/j/{i}",title="岗位",
                company=f"主体{i}",companyId=str(i),channel="fixture",batch="synthetic",
                day="2001-01-01",source_date="2000-12-25",jd=f"工作内容和资格条件{i}")


class Inputs(unittest.TestCase):
    def test_draw_stable_and_no_padding(self):
        rows=[synthetic(i) for i in range(220)]
        first=draw(rows,200,"a")
        self.assertEqual(first,draw(rows[::-1],200,"a"))
        self.assertEqual(len({x["id"] for x in first}),200)
        self.assertEqual(len(draw(rows[:7],200,"a")),7)
        self.assertEqual(draw([],200,"a"),[])
        with self.assertRaises(ValueError):
            draw(rows,199,"a")

    def test_leakage_and_near_duplicates(self):
        old=synthetic(7)
        old["day"]="2000-12-31"
        first=synthetic(1)
        first["jd"]="".join(chr(0x4e00+i) for i in range(140))
        rows=[first,dict(synthetic(2),company=old["company"]),dict(synthetic(3),jd=old["jd"]),
              dict(synthetic(4),jd=first["jd"]+"文"),dict(synthetic(5),source=first["source"]),
              dict(synthetic(6),day=old["day"])]
        selected,blocked=partition(rows,exposure_sets([old]))
        self.assertEqual(selected,[first])
        self.assertEqual({f for r in blocked for f in r["reasons"]},
                         {"seen_employer","seen_template","near_template","duplicate_url",
                          "unknown_or_seen_capture_day"})

    def test_no_truth_or_contacts_in_payload(self):
        raw=dict(synthetic(1),note="do not leak",target="keep",quality={"state":"recommended"},
                 jd="只看原文。样本 test@example.org 13800000000")
        item=evidence("01",raw)
        body=payload(dict(item,expected="keep",quality=raw["quality"]),"notice")
        for word in ("keep","recommended","13800000000","@","example.org","主体1"):
            self.assertNotIn(word,str(body))
        self.assertTrue(body["url"].startswith("https://review.invalid/"))
        with self.assertRaises(ValueError):
            link("https://example.org/?ticket=private")

    def test_frozen_change_detected(self):
        with tempfile.TemporaryDirectory() as tmp:
            folder=Path(tmp)
            write(folder/"rows.json",[1])
            write(folder/"manifest.json",{"artifacts":{"rows.json":sha(folder/"rows.json")}})
            self.assertEqual(checked_read(folder,"rows.json"),[1])
            (folder/"rows.json").write_text("[]",encoding="utf-8")
            with self.assertRaises(ValueError):
                checked_read(folder,"rows.json")

    def test_missing_page_duplicate_and_text_drift(self):
        row=synthetic(1)
        m={row["source"]:row}
        for page in (dict(total=1,items=[]),dict(total=0,items=[row]),
                     dict(total=1,items=[row,row]),dict(total=1,items=[dict(row,jd="changed")])):
            with self.assertRaises(ValueError):
                pages(lambda *a,**kw:page,m)

    def test_unlabelled_guard(self):
        data=[dict(synthetic(i),duty=str(i)) for i in range(200)]
        args=SimpleNamespace(cert=None,labels=None,unlabelled_diagnostic=False)
        with self.assertRaises(ValueError):
            blind_guard(args,data,None)
        args.unlabelled_diagnostic=True
        blind_guard(args,data,None)
        with self.assertRaises(ValueError):
            blind_guard(args,data[:-1],None)
        with self.assertRaises(ValueError):
            blind_guard(args,data[:-1]+[data[0]],None)


class Arithmetic(unittest.TestCase):
    """No annotations are loaded or exported. IDs are counters only."""

    def setUp(self):
        self.rows=[dict(id=i) for i in range(126)]
        self.labels=[dict(id=i,reviewer="fixture",evidence="fixture",resolution="confirmed",
                          reviewedAt="2001-01-01T00:00:00+00:00",
                          qualification="eligible" if i<55 else "exclude",
                          intent="yes",active="yes",entry="yes",salary="unknown",
                          published="unknown",deadline="unknown") for i in range(126)]
        self.pred={i:dict(state="recommended" if i<50 else "review",profileVersion="fixture",
                          direction="match",eligibility="eligible" if i<50 else "review",
                          complete=True,verified=True,quotes=1,provenance=True,
                          unmatchedQuotes=0,expired=False,availability="open",recheck=False)
                   for i in range(126)}
        self.cert=dict(reviewSource="human",blindReview=True,independent=True,reviewer="fixture",
                       sourceHash="fixture",profileVersion="fixture")
        self.run=dict(predictions=self.pred,suite="fixed",inputHash="fixture",
                      profile="verified_isolated_copy",transport="verified_source_replay")

    def result(self):
        return score(self.rows,self.labels,self.run,self.cert)

    def test_minimum_support_and_unknown_denominator(self):
        self.assertTrue(self.result()["passAll"])
        self.labels[0].update(resolution="unresolved",disagreement="test")
        self.assertEqual(self.result()["precision"],ratio(49,50))
        self.pred[1]["state"]="review"
        self.assertFalse(self.result()["checks"]["precision"])

    def test_no_all_review_pass(self):
        for p in self.pred.values():
            p.update(eligibility="review",state="review")
        result=self.result()
        self.assertFalse(result["checks"]["safety"])
        self.assertFalse(result["passAll"])
        self.assertIsNone(result["precision"]["rate"])
        self.assertEqual(result["recall"],ratio(0,55))

    def test_hard_errors_are_independent_of_direction(self):
        self.pred[52].update(eligibility="exclude",state="ineligible")
        self.pred[53].update(direction="excluded",state="ineligible")
        self.pred[60]["state"]="recommended"
        result=self.result()
        self.assertEqual(result["hardExclusions"],[52])
        self.assertEqual(result["falseAdmissions"],[60])
        self.assertFalse(result["checks"]["safety"])

    def test_false_certification_rejected(self):
        self.run.update(profile="simulated",transport="isolated_notice")
        self.assertFalse(self.result()["checks"]["evidence"])
        self.assertFalse(self.result()["checks"]["profile"])
        self.run["unlabelledDiagnostic"]=True
        with self.assertRaises(ValueError):
            self.result()
        self.run["unlabelledDiagnostic"]=False
        self.cert["reviewSource"]="application"
        with self.assertRaises(ValueError):
            self.result()

    def test_mixed_form_or_rules_not_comparable(self):
        for field in ("form","fixtureRulesHash","inputHash","suite"):
            with self.assertRaises(ValueError):
                compare(self.run,dict(self.run,**{field:"other"}))


if __name__=="__main__":
    unittest.main()
