"""Blind replays must never mix new receipts, old predictions or answer keys."""
import hashlib
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

if __package__:
    from . import bridge, regression, runbook
else:
    import bridge, regression, runbook


class Regression(unittest.TestCase):
    def setUp(self):
        td = TemporaryDirectory()
        self.addCleanup(td.cleanup)
        self.root = Path(td.name)
        self.baseline = self.root / "history"
        self.baseline.mkdir()
        self.run = self.root / "JobdeskBench" / "blind"
        env = patch.dict(bridge.os.environ, LOCALAPPDATA=str(self.root))
        env.start()
        self.addCleanup(env.stop)
        jobs = [dict(id=i, company="例企", title=f"示例岗位{i}", city="虚构市", batch="校招",
                     expected="待核", jd="有项目经验，专业不限。", source="HIDDEN", focus=False)
                for i in range(1, 5)]
        self.put("catalog.json", jobs)
        self.put("manual.json", [dict(id=i, advice="keep", note="SECRET") for i in (1, 2, 4)])
        self.put("packets.json", [[dict(id=i, prompt="OLD_PROMPT") for i in (2, 3, 4)]])
        self.put("manifest.json", {s+"_sha256": hashlib.sha256(
            (self.baseline / (s+".json")).read_bytes()).hexdigest() for s in ("catalog", "packets")})
        (self.baseline / "results.jsonl").write_bytes(b"".join(
            bridge.line(dict(id=i, decision="keep" if i != 2 else "reject",
                             reason="OLD_REASON", via="local" if i == 1 else "model"))
            for i in range(1, 5)))

    def put(self, name, data):
        (self.baseline / name).write_text(json.dumps(data), encoding="utf-8")

    def test_all_and_only_reviewed_model_rows_are_blind(self):
        regression.build(self.baseline, self.run)
        host = bridge.host_for(self.run, None)
        self.assertIsInstance(host, bridge.Snapshot)
        self.assertEqual(host.coverage()["individual"], 2)
        self.assertFalse((self.run / "permit.json").exists())
        with self.assertRaises(FileExistsError):
            regression.build(self.baseline, self.run)
        p = (self.run / "packets.json").read_text("utf-8")
        for banned in ("OLD_", "SECRET", "HIDDEN", "示例岗位1", "示例岗位3", "advice"):
            self.assertNotIn(banned, p)
        for allowed in ("示例岗位2", "示例岗位4"):
            self.assertIn(allowed, p)
        with self.assertRaises(ValueError):
            regression.compare(self.baseline, self.run)
        replay = bridge.Replay(self.run, host)
        runbook.allow(self.run, "Hy4 flash@0.00x")
        replay.call("jobdesk_replay", {})
        ticket = bridge.read(self.run / "opened.json")["ticket"]
        batch = json.loads(p)[0]
        codes = "".join("K" if "岗位2" in r["prompt"] else "T" for r in batch)
        replay.call("jobdesk_vote", {"ticket": ticket, "codes": "A:" + codes})
        runbook.hold(self.run)
        self.assertFalse((self.run.parent / "status.json").exists())
        result = regression.compare(self.baseline, self.run)
        self.assertEqual(result["stats"], dict(total=2, fixed=1, regressed=1,
                                                old_errors=1, new_errors=1))
        self.assertEqual({r["id"]: r["after"] for r in result["rows"]}, {2:"keep",4:"review"})
        self.put("manual.json", [dict(id=2, advice="reject", note="changed")])
        with self.assertRaises(ValueError):
            regression.compare(self.baseline, self.run)

    def test_unbound_regression_never_uses_desktop(self):
        regression.build(self.baseline, self.run)
        (self.run / "snapshot-only.json").unlink()
        with self.assertRaises(ValueError):
            bridge.host_for(self.run, Path("unused"))
        with self.assertRaises(ValueError):
            runbook.allow(self.run, "Hy4 flash@0.00x")
        self.assertFalse((self.run / "permit.json").exists())

    def test_changed_profile_blocks_release_even_on_an_open_connection(self):
        regression.build(self.baseline, self.run)
        with patch.object(bridge, "model_header", return_value="新条件"):
            with self.assertRaises(ValueError):
                runbook.allow(self.run, "Hy4 flash@0.00x")
        self.assertFalse((self.run / "permit.json").exists())

    def test_audit_blinds_all_first_pass_rejects_and_preserves_receipts(self):
        regression.build(self.baseline, self.run)
        audit = self.run.with_name("check")
        with self.assertRaises(ValueError):
            regression.build(self.baseline, audit, audit_of=self.run)
        def vote(folder, codes):
            runbook.allow(folder, "Hy4 flash@0.00x")
            agent = bridge.Replay(folder, bridge.Snapshot(folder))
            prompt = agent.call("jobdesk_replay", {})
            ticket = bridge.read(folder / "opened.json")["ticket"]
            agent.call("jobdesk_vote", {"ticket":ticket,"codes":"A:"+codes})
            runbook.hold(folder)
            return prompt
        vote(self.run, "CK")
        raw = (self.run / "receipt-001.json").read_bytes()
        self.assertEqual(regression.build(self.baseline, audit, audit_of=self.run), [1])
        with self.assertRaises(ValueError):
            regression.compare(self.baseline, audit)
        prompt = vote(audit,"K")
        self.assertIn("证据", prompt)
        for tag in ("OLD_REASON","OLD_PROMPT","SECRET","首轮","上次","原判"):
            self.assertNotIn(tag, prompt)
        result = regression.compare(self.baseline, audit, audit_of=self.run)
        self.assertEqual(result["stats"]["total"],1)
        self.assertEqual(result["rows"][0]["before"],"reject")
        self.assertEqual(result["rows"][0]["after"],"review")
        self.assertEqual(result["rows"][0]["audit_vote"],"keep")
        self.assertEqual((self.run / "receipt-001.json").read_bytes(), raw)

    def test_local_selection_requires_closed_parent_and_bound_sibling(self):
        regression.build(self.baseline, self.run)
        parent = self.run.parent / "legacy"
        parent.mkdir()
        raw = (self.baseline / "packets.json").read_bytes()
        meta = bridge.read(self.baseline / "manifest.json") | dict(
            n=4, local=1, individual=3, batches=1, model="Hy4 flash")
        bridge.write(parent, "manifest.json", bridge.line(meta))
        bridge.write(parent, "packets.json", raw)
        bridge.write(parent, "initial.jsonl", bridge.line(dict(id=1,via="local")))
        bridge.bind_snapshot(parent)
        self.assertEqual(bridge.selected_run(parent), parent)
        with self.assertRaises(ValueError):
            runbook.select_regression(parent, self.run)
        bridge.write(parent, "receipt-001.json", bridge.line(dict(batch=1,results=[
            dict(id=i,batch=1,code="K",decision="keep",via="model",reason=bridge.CODES["K"][1])
            for i in (2,3,4)])))
        runbook.select_regression(parent, self.run)
        self.assertEqual(bridge.selected_run(parent), self.run)
        self.assertFalse((self.run / "permit.json").exists())
        with patch.object(bridge.time, "time", return_value=bridge.time.time()+3700):
            self.assertEqual(bridge.selected_run(parent), parent)
        bridge.write(parent, "permit.json", b"{}")
        with self.assertRaises(ValueError):
            bridge.selected_run(parent)
        (parent / "permit.json").unlink()
        bridge.write(self.run, "packets.json", b"[]")
        with self.assertRaises(ValueError):
            bridge.selected_run(parent)
        runbook.clear_selection(parent)
        self.assertEqual(bridge.selected_run(parent), parent)

    def test_reject_changed_source_and_repeated_results(self):
        data = self.baseline / "results.jsonl"
        data.write_bytes(data.read_bytes() * 2)
        with self.assertRaises(ValueError):
            regression.build(self.baseline, self.run)
        self.put("catalog.json", [])
        with self.assertRaises(ValueError):
            regression.build(self.baseline, self.run)
