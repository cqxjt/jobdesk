"""Run with python -m unittest test_report. No workbench or network required."""
import json
import tempfile
import unittest
from pathlib import Path

if __package__:
    from . import report
else:
    import report


def job(n, old="待核", **kw):
    row = dict(id=n, title="产品运营", city="深圳", company="腾讯", batch="校招",
               source=f"https://join.qq.com/post_detail.html?postid={n}",
               jd="本科，理工科优先。", expected=old, old=False, focus=n <= 2)
    row.update(kw)
    return row


def result(n, decision, via="model", **kw):
    return dict(id=n, decision=decision, reason="原文复核", via=via, **kw)


class TestReport(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.catalog = self.root / "catalog.json"
        self.log = self.root / "results.jsonl"

    def prepare(self, catalog, results=None):
        self.catalog.write_text(json.dumps(catalog), "utf-8-sig")
        if results is not None:
            self.log.write_text("\n".join(map(json.dumps, results)), "utf-8")
        return report.load(self.root)

    def test_empty_result_is_incomplete_not_excluded(self):
        data = self.prepare([job(1), job(2, "实习")])
        self.assertEqual(data["stats"]["all"]["prior"]["pending"], 1)
        self.assertEqual(data["stats"]["pending"]["total"], 2)
        self.assertEqual(data["stats"]["model"]["total"], 0)
        self.assertEqual(data["stats"]["all"]["prior"]["lost"], 0)

    def test_packet_excerpt_distinct_from_actual_result(self):
        prompts = [[dict(id=2, prompt="两条公开要求", secret="NO_EXPORT")]]
        (self.root / "packets.json").write_text(json.dumps(prompts), "utf8")
        data = self.prepare([job(1), job(2)], [result(1,"reject","local")])
        self.assertIsNone(data["rows"][0]["packet"])
        self.assertEqual(data["rows"][1]["packet"], dict(index=1, prompt="两条公开要求"))
        self.assertEqual(data["stats"]["model"]["total"], 0)
        self.assertNotIn("NO_EXPORT", report.render(data))
        (self.root / "packets.json").write_text(json.dumps(prompts * 2), "utf8")
        with self.assertRaises(ValueError):
            report.load(self.root)

    def test_sources_and_matrix_partition_every_row(self):
        catalog = [job(i) for i in range(1, 7)] + [
            job(7, "实习"), job(8, "专项复核"), job(9, "规则拦截"), job(10, "详情待补")]
        data = self.prepare(catalog, [
            result(1, "keep"), result(2, "reject", "rule"), result(3, "review"),
            result(4, "intern", "local"), result(5, "missing"),
            result(7, "intern", "local"), result(8, "review"), result(9, "keep", "rule"),
            result(10, "missing")])
        s = data["stats"]
        self.assertEqual([s[v]["total"] for v in ("all", "local", "rule", "model", "pending")],
                         [10, 2, 2, 5, 1])
        self.assertEqual(s["all"]["prior"], dict(keep=1, review=2, lost=2, pending=1))
        self.assertEqual(s["all"]["matrix"]["待核"]["missing"], 1)
        self.assertEqual(s["all"]["matrix"]["待核"]["pending"], 1)
        for stats in s.values():
            self.assertEqual(sum(sum(r.values()) for r in stats["matrix"].values()), stats["total"])
        self.assertEqual([r["id"] for r in data["rows"] if r["focus"]], [1, 2])
        self.assertEqual(sum(r["changed"] for r in data["rows"]), 5)

    def test_latest_decision_wins_without_double_count(self):
        data = self.prepare([job(1)], [result(1, "review", "local"), result(1, "reject")])
        self.assertEqual(data["repeats"], 1)
        self.assertEqual(data["stats"]["local"]["total"], 0)
        self.assertEqual(data["stats"]["model"]["prior"]["lost"], 1)

    def test_company_counts_follow_final_source_and_keep_missing_separate(self):
        catalog = [job(i, company="甲厂" if i <= 6 else "乙厂") for i in range(1, 9)]
        data = self.prepare(catalog, [
            result(1, "reject", "local"), result(1, "keep"), result(2, "review"),
            result(3, "reject", "rule"), result(4, "intern", "local"),
            result(5, "missing", "local"), result(7, "reject")])
        stats = data["stats"]
        company = {r["name"]: r for r in stats["all"]["companies"]}
        self.assertEqual(company["甲厂"]["total"], 6)
        self.assertEqual(company["甲厂"]["counts"], dict.fromkeys(report.LABELS, 1))
        self.assertEqual(company["乙厂"]["counts"]["missing"], 0)
        self.assertEqual(company["乙厂"]["counts"]["pending"], 1)
        for source, s in stats.items():
            self.assertEqual(sum(c["total"] for c in s["companies"]), s["total"], source)
            for c in s["companies"]:
                self.assertEqual(sum(c["counts"].values()), c["total"])
        self.assertEqual([r["total"] for r in stats["model"]["companies"]], [2, 1])
        self.assertEqual([r["name"] for r in stats["local"]["companies"]], ["甲厂"])
        self.assertEqual(stats["local"]["companies"][0]["counts"]["reject"], 0)
        self.assertEqual(stats["rule"]["companies"][0]["counts"]["reject"], 1)
        self.assertEqual([r["total"] for r in stats["pending"]["companies"]], [1, 1])

    def test_manual_review_is_independent_and_allowlisted(self):
        catalog = [job(i, company="示例企业") for i in range(1, 5)]
        results = [result(1, "reject"), result(2, "keep"), result(3, "intern", "local")]
        before = self.prepare(catalog, results)
        manual = [dict(id=1, advice="keep", note="专业优先，未设硬门槛", secret="NO_EXPORT"),
                  dict(id=2, advice="review", note="需核实年龄与批次"),
                  dict(id=4, advice="reject", note="</script><img src=x>")]
        (self.root / "manual.json").write_text(json.dumps(manual), "utf-8-sig")
        data = report.load(self.root)
        self.assertEqual(data["stats"], before["stats"])
        for row, original in zip(data["rows"], before["rows"]):
            self.assertEqual({k: v for k, v in row.items() if k != "manual"},
                             {k: v for k, v in original.items() if k != "manual"})
        self.assertEqual(data["rows"][0]["manual"],
                         dict(advice="keep", note="专业优先，未设硬门槛"))
        self.assertEqual(data["rows"][1]["manual"]["advice"], "review")
        self.assertIsNone(data["rows"][2]["manual"])
        self.assertEqual(data["rows"][3]["decision"], "pending")
        html = report.render(data)
        self.assertNotIn("NO_EXPORT", html)
        self.assertNotIn("</script><img src=x>", html)
        self.assertIn("原文复核", html)

    def test_invalid_manual_review_rejected(self):
        self.prepare([job(1)])
        path = self.root / "manual.json"
        one = dict(id=1, advice="review", note="需查验届别")
        for bad in [None, {}, one, [None], [one, one], [dict(one, id=2)], [dict(one, id=True)],
                    [dict(one, id=1.0)], [dict(one, advice="apply")], [dict(one, advice=[])],
                    [dict(one, note=3)], [dict(one, note="  ")], [dict(id=1, advice="keep")]]:
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                path.write_text(json.dumps(bad), "utf8")
                report.load(self.root)
        path.write_text("[]", "utf8")
        self.assertIsNone(report.load(self.root)["rows"][0]["manual"])

    def test_malformed_or_orphan_result_fails_closed(self):
        for bad in [result(1, "apply"), result(2, "keep"), result(True, "keep"),
                    result(1, "keep", "typo"), result(1, "keep", private="not public") | {"reason": 1}]:
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                self.prepare([job(1)], [bad])
        with self.assertRaises(ValueError):
            self.prepare([job(1), job(1)], [])

    def test_safety_and_untrusted_data(self):
        hostile = '</script><img src=x onerror="alert(1)">'
        src = "https://join.qq.com@evil.example/post_detail.html?postid=12"
        data = self.prepare([job(1, title=hostile, source=src, jd="入职前需缴纳押金。", secret="NO_EXPORT"),
                             job(2, jd="不收取任何押金。")], [result(1, "keep", trace="NO_EXPORT")])
        rows = data["rows"]
        self.assertTrue(rows[0]["risk"])
        self.assertFalse(rows[0]["source"])
        self.assertFalse(rows[1]["risk"])
        self.assertTrue(rows[1]["source"].startswith("https://join.qq.com/"))
        html = report.render(data)
        self.assertNotIn(hostile, html)
        self.assertNotIn("NO_EXPORT", html)
        self.assertNotIn(src, html)
        self.assertIn("Content-Security-Policy", html)
        self.assertIn("connect-src 'none'", html)

    def test_invalid_links_never_clickable(self):
        for href in ["javascript:alert(1)", "http://join.qq.com/", "https://join.qq.com.evil.test/",
                     "https://join.qq.com/redirect?url=wrong", "https://join.qq.com\\@evil.test"]:
            with self.subTest(href=href):
                self.assertFalse(report.safe_link(href))

    def test_official_workday_routes_with_or_without_region(self):
        base = "https://tencent.wd1.myworkdayjobs.com/Tencent_Careers/job/"
        for branch in ("", "China-Shenzhen/"):
            href = base + branch + "Sample_Test_R1234-2"
            self.assertEqual(report.safe_link(href), href)
        self.assertFalse(report.safe_link(base + "../not-a-job"))

    def test_output_cannot_replace_source(self):
        self.prepare([job(1)], [])
        original = self.catalog.read_bytes()
        with self.assertRaises(ValueError):
            report.write_report(self.root, self.catalog)
        self.assertEqual(self.catalog.read_bytes(), original)
        target = self.root / "对照.html"
        report.write_report(self.root, target)
        self.assertIn("离线", target.read_text("utf-8"))


if __name__ == "__main__":
    unittest.main()
