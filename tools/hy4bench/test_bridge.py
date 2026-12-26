"""Hermetic MCP replay tests. No accounts, executables or desktop connections."""

from collections import Counter
import hashlib
import io
import json
from pathlib import Path
from tempfile import TemporaryDirectory
from types import SimpleNamespace
import unittest
from unittest.mock import patch

if __package__:
    from . import bridge, prepare
else:
    import bridge
    import prepare


class FakeDesktop:
    def __init__(self):
        self.state = {"sources": 3, "checked": 5955, "closed": True}
        self.closed = False

    def coverage(self):
        return self.state.copy()

    def start(self):
        pass

    def close(self):
        self.closed = True


class Sandbox(unittest.TestCase):
    def setUp(self):
        folder = TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        # Fail even if a new implementation accidentally attempts a child process.
        guard = patch.object(bridge.subprocess, "Popen", side_effect=AssertionError("offline only"))
        guard.start()
        self.addCleanup(guard.stop)

    def read(self, name):
        return json.loads((self.root / name).read_text("utf8"))

    def lines(self, name):
        return [json.loads(r) for r in (self.root / name).read_bytes().splitlines()]

    def put(self, name, value):
        (self.root / name).write_bytes(bridge.line(value))


class CodeTests(unittest.TestCase):
    def test_private_settings_are_optional_and_only_summary_goes_to_model(self):
        with TemporaryDirectory() as tmp, patch.dict(bridge.os.environ, LOCALAPPDATA=tmp):
            folder = Path(tmp) / "JobdeskBench"
            folder.mkdir()
            self.assertIn("示例", bridge.model_header())
            cfg = {"rules": {"major": "本机测试字段"}, "summary": "测试用概况"}
            (folder / "profile.local.json").write_text(json.dumps(cfg), "utf-8")
            self.assertEqual(prepare.local_rules(), cfg["rules"])
            self.assertIn("测试用概况", bridge.model_header())
            self.assertNotIn("本机测试字段", bridge.model_header())

    def test_all_codes_six_per_group_and_short_tail(self):
        self.assertEqual(bridge.parse_codes("a：kctged；b=pjlm", 10), "KCTGEDPJLM")
        self.assertEqual(bridge.parse_codes("A:KCTGED\nB:PGJLET", 12), "KCTGEDPGJLET")
        self.assertEqual(bridge.parse_codes("A:M", 1), "M")

    def test_malformed_code_groups_do_not_shift_mapping(self):
        for bad in (
            [], None, "KCTGEDJ", "", "A:KCTGE B:JJ", "A:KCTGED B:JJ",
            "A:KCTGED A:J", "B:KCTGED A:J", "A:KCTGED C:J",
            "A:KCTGED B:X", "A:KCTGED B:J example", "A:KCTGED B:J" + " " * 1000,
        ):
            with self.subTest(data=str(bad)[:32]), self.assertRaises(ValueError):
                bridge.parse_codes(bad, 7)


class ReplayTests(Sandbox):
    def test_private_summary_and_packet_fields_are_hidden_at_delivery(self):
        folder = self.root / 'JobdeskBench'
        folder.mkdir()
        cfg = {"rules": {"major": "PrivateRulesExample"},
               "summary": ("2027 届，物流管理，微信号：DemoChat88，住址：示例小区三号，"
                           "API_KEY = fictional-test-only，audit@example.invalid，"
                           "https://example.invalid/private-demo，姓名：示例甲")}
        (folder / 'profile.local.json').write_text(json.dumps(cfg), encoding='utf-8')
        with patch.dict(bridge.os.environ, LOCALAPPDATA=str(self.root)):
            replay = bridge.Replay(self.root, self.host)
            replay.packets[0][0]['prompt'] = "采购助理，Bearer fictional-pass-88，QQ：DemoContact"
            msg = replay.call("jobdesk_replay", {})
            for text in (msg, bridge.model_header(True)):
                for marker in ("PrivateRulesExample", "DemoChat88", "示例小区三号", "fictional-test-only",
                               "example.invalid", "示例甲", "fictional-pass-88", "DemoContact"):
                    self.assertNotIn(marker, text)
                self.assertIn("2027 届", text)
                self.assertIn("物流管理", text)
            self.assertIn("采购助理", msg)
            self.assertEqual(bridge.benchmark_settings(), cfg)

    def setUp(self):
        super().setUp()
        self.host = FakeDesktop()
        self.clock = patch.object(bridge.time, "time", return_value=10000.0)
        self.clock.start()
        self.addCleanup(self.clock.stop)
        packets = [[{"id": n, "prompt": f"演示岗位{n} 本科 专业不限",
                     "expected": "LABEL-MUST-NOT-LEAK"} for n in group]
                   for group in (range(1, 8), [8, 9])]
        self.put("packets.json", packets)
        digest = hashlib.sha256((self.root / "packets.json").read_bytes()).hexdigest()
        self.put("manifest.json", {"packets_sha256": digest, "model": "Hy4 flash",
                                  "individual": 9, "batches": 2, "local": 1, "n": 10})
        self.put("initial.jsonl", {"id": 10, "decision": "intern", "via": "local"})
        self.runbook = bridge.Replay(self.root, self.host)
        self.permit()

    def permit(self, **update):
        initial = dict(model="Hy4 flash", multiplier="0.00x", expires=10500, through=2, key="trial")
        self.put("permit.json", initial | update)

    def open_packet(self):
        message = self.runbook.call("jobdesk_replay", {})
        self.assertNotIn("LABEL-MUST-NOT-LEAK", message)
        opened = self.read("opened.json")
        self.assertIn(opened["ticket"], message)
        return opened["ticket"]

    def vote(self, ticket, codes="A:KCTGED B:J", **extra):
        return self.runbook.call("jobdesk_vote", dict(ticket=ticket, codes=codes, **extra))

    def test_snapshot_only_no_desktop_or_publication_of_keys(self):
        bridge.bind_snapshot(self.root)
        data = bridge.read(self.root/'snapshot-only.json')
        self.assertNotIn('LABEL-MUST-NOT-LEAK',str(data))
        host = bridge.host_for(self.root,Path("unused.exe"))
        self.assertIsInstance(host,bridge.Snapshot)
        host.start()
        self.assertEqual(host.coverage(),{'mode':'snapshot','total':10,'local':1,'individual':9})
        offline=bridge.Replay(self.root,host)
        stats=json.loads(offline.call("jobdesk_coverage",{}))
        self.assertNotIn('desktop',stats)
        self.assertEqual(stats['snapshot']['total'],10)
        self.assertIn('岗位',offline.call('jobdesk_replay', {}))
        self.put('initial.jsonl',dict(id=9,via='local'))
        with self.assertRaises(ValueError):
            offline.call('jobdesk_replay',{})
        with self.assertRaises(ValueError):
            bridge.bind_snapshot(self.root)

    def test_only_public_coverage_and_replay_protocol(self):
        self.assertEqual({t["name"] for t in bridge.TOOLS},
                         {"jobdesk_replay", "jobdesk_vote", "jobdesk_coverage"})
        for name, args in (
            ("jobdesk_import_jobs", {}), ("jobdesk_preferences", {}),
            ("jobdesk_report_task", {}), ("jobdesk_coverage", {"detail": True}),
            ("jobdesk_replay", {"job": "123"}), ("jobdesk_vote", []),
        ):
            with self.subTest(tool=name), self.assertRaises(ValueError):
                self.runbook.call(name, args)
        self.assertFalse((self.root / "opened.json").exists())
        packet = self.open_packet()
        self.assertEqual(self.open_packet(), packet)
        for ticket, codes, other in (("bad", "A:KCTGED B:J", {}), (packet, "A:K", {}),
                                     (packet, "A:KCTGED B:J", {"approve": True})):
            with self.assertRaises(ValueError):
                self.vote(ticket, codes, **other)
        self.assertEqual(self.runbook.done(), [])

    def test_no_permit_or_wrong_model_price_expiration_and_batch(self):
        (self.root / "permit.json").unlink()
        with self.assertRaises(ValueError):
            self.open_packet()
        for update in (
            {"model": "Hy4"}, {"multiplier": "0.29x"}, {"expires": 9999},
            {"expires": 10000}, {"expires": 11801}, {"expires": float("nan")},
            {"expires": float("inf")}, {"expires": "10500"}, {"through": 0},
            {"through": 3}, {"through": float("nan")}, {"through": True}, {"through": 1.5},
        ):
            with self.subTest(update=update):
                self.permit(**update)
                with self.assertRaises(ValueError):
                    self.open_packet()
        self.assertFalse((self.root / "opened.json").exists())

    def test_revocation_while_open_and_batch_stop(self):
        token = self.open_packet()
        for update in ({"multiplier": "1.00x"}, {"model": "auto"}, {"key": "rotated"},
                       {"through": 0}, {"expires": 9999}):
            self.permit(**update)
            with self.assertRaises(ValueError):
                self.vote(token)
        self.assertEqual(self.runbook.done(), [])
        self.permit(through=1)
        self.vote(token)
        with self.assertRaises(ValueError):
            self.open_packet()
        self.assertEqual(self.runbook.done(), [1])
        self.assertEqual(self.read("opened.json")["batch"], 1)

    def test_replay_refuses_changed_payload_and_unfinished_desktop(self):
        for change in ({"closed": False}, {"checked": 5954}):
            self.host.state = FakeDesktop().state | change
            with self.assertRaises(ValueError):
                self.open_packet()
        self.put("packets.json", [])
        with self.assertRaises(ValueError):
            bridge.Replay(self.root, self.host)

    def test_vote_idempotence_restart_and_prevent_rewrites(self):
        ticket = self.open_packet()
        self.vote(ticket)
        receipt = self.root / "receipt-001.json"
        first = receipt.read_bytes()
        self.vote(ticket)
        with self.assertRaises(ValueError):
            self.vote(ticket, "A:KKKKKK B:K")
        self.assertEqual(first, receipt.read_bytes())
        self.assertEqual([x["event"] for x in self.lines("activity.jsonl")].count("accepted"), 1)
        self.runbook = bridge.Replay(self.root, self.host)
        second = self.open_packet()
        self.assertNotEqual(second, ticket)
        with self.assertRaises(ValueError):
            self.vote(ticket)
        self.vote(second, "A:LM")
        self.assertEqual(first, receipt.read_bytes())
        self.assertEqual(self.runbook.done(), [1, 2])
        rows = self.lines("results.jsonl")
        self.assertEqual(Counter(x["id"] for x in rows), Counter(range(1, 11)))
        self.assertEqual([x["decision"] for x in rows[1:]],
                         ["keep", "reject", "review", "review", "reject", "reject", "review", "reject", "missing"])
        self.assertEqual(json.loads(self.runbook.call("jobdesk_coverage", {}))["replay_done"], 2)
        self.assertIn("已完成", self.runbook.call("jobdesk_replay", {}))

    def test_reconcile_does_not_publish_duplicate_results(self):
        self.vote(self.open_packet())
        old = (self.root / "results.jsonl").read_bytes()
        self.put("receipt-002.json", {"results": [{"id": 1, "decision": "reject"}]})
        with self.assertRaises(ValueError):
            bridge.reconcile(self.root)
        self.assertEqual(old, (self.root / "results.jsonl").read_bytes())

    def test_stdio_handshake_with_fake_desktop(self):
        commands = [
            {"id": 1, "method": "initialize", "params": {"protocolVersion": bridge.VERSIONS[0]}},
            {"method": "notifications/initialized"},
            {"id": 2, "method": "tools/list"},
            {"id": 3, "method": "tools/call", "params": {"name": "jobdesk_coverage"}},
            {"id": 4, "method": "tools/call", "params": {"name": "jobdesk_import_jobs"}},
        ]
        stdin = io.BytesIO(b"".join(bridge.line(x | {"jsonrpc": "2.0"}) for x in commands))
        stdout = io.BytesIO()
        fake_sys = SimpleNamespace(stdin=SimpleNamespace(buffer=stdin), stdout=SimpleNamespace(buffer=stdout))
        with patch.object(bridge, "Desktop", return_value=self.host), patch.object(bridge, "sys", fake_sys):
            bridge.serve(self.root, "must-not-launch")
        replies = [json.loads(x)["result"] for x in stdout.getvalue().splitlines()]
        self.assertEqual(len(replies), 4)
        self.assertEqual(replies[1]["tools"], bridge.TOOLS)
        self.assertFalse(replies[2]["isError"])
        self.assertTrue(replies[3]["isError"])
        self.assertTrue(self.host.closed)


class PreparationTests(Sandbox):
    def test_short_text_keeps_structured_qualifications_and_preference(self):
        result = prepare.extract({
            "jd": "官网学历要求：本科及以上。官网工作年限：1-3 年工作经验。\n任职要求\n"
                  "计算机、电子信息、机械工程、自动化、机器人、精密仪器、物流工程、车辆工程、"
                  "供应链及市场营销等相关专业优先。"
        })
        for evidence in ("本科及以上", "1-3", "优先"):
            self.assertIn(evidence, result)

    def test_preserves_eligibility_and_ai_tools(self):
        entry = dict(company="测试", title="产品", city="上海", batch="2027届营销校园招聘（25/26届）",
                     jd="任职要求\n本科，技术专业优先；熟练使用Codex等AI Coding工具快速搭建Demo；有AI产品经验者优先")
        prompt = prepare.prompt_for(entry)
        self.assertIn(entry["batch"], prompt)
        self.assertIn("Codex", prompt)
        self.assertIn("Demo", prompt)

    def test_rule_scope(self):
        sample = dict(company="合成企业", title="顾问", batch="校招")
        for jd, outcome in (
            ("入职前支付押金，专业不限", "review"),
            ("熟悉产品，必须持有C1驾驶证", "reject"),
            ("本科生，2027届全日制本科生", "reject"),
            ("2027届应届毕业生或毕业一年以内。不限工作经验。", None),
            ("专业不限，3年以上工作经验", "reject"),
            ("本科毕业，3年工作经验优先", None),
            ("2026届，计算机专业优先，无需编程。", None),
            ("任职要求\n--", "missing"),
        ):
            with self.subTest(jd=jd):
                result = prepare.gate(sample | {"jd": jd}, {"hard": []})
                self.assertEqual(result[0] if result else None, outcome)

    def test_selective_blind_replay_keeps_every_id_once(self):
        rows = [
            dict(id=i, company="模拟企业", title="运营", city="重庆", batch="校招" if i <= 9 else "实习",
                 jd="普通本科，专业不限。营销经验优先。", old=False, focus=True,
                 source="https://example.invalid/private-source", expected="SPOILER", why="PRIVATE-NOTE")
            for i in range(1, 5956)
        ]
        self.put("catalog.json", rows)

        def stub_rule_engine(projected, exe):
            self.assertEqual(len(projected), 5955)
            for row in projected:
                self.assertEqual(set(row), {"id", "title", "batch", "company", "city", "jd"})
            return [{"hard": []}] * len(projected)

        with patch.object(prepare, "read_rules", side_effect=stub_rule_engine), patch("builtins.print"):
            prepare.main(self.root, "not-a-real-engine", 6)
            before = (self.root / "packets.json").read_bytes()
            with self.assertRaises(RuntimeError):
                prepare.main(self.root, "not-a-real-engine", 6)
        self.assertEqual(before, (self.root / "packets.json").read_bytes())
        for hidden in ("SPOILER", "PRIVATE-NOTE", "private-source", "expected", "focus", "old"):
            self.assertNotIn(hidden, before.decode("utf8"))
        packets = self.read("packets.json")
        self.assertEqual([len(b) for b in packets], [6, 3])
        model_ids = [x["id"] for packet in packets for x in packet]
        local_ids = [x["id"] for x in self.lines("initial.jsonl")]
        self.assertEqual(Counter(model_ids + local_ids), Counter(range(1, 5956)))
        self.assertEqual(self.read("manifest.json")["individual"], 9)

    def test_partial_run_receipt_safeguard_even_with_lost_packets(self):
        self.put("catalog.json", [
            dict(id=i, company="模拟企业", title="运营", city="重庆", batch="实习", jd="")
            for i in range(1, 5956)
        ])
        self.put("receipt-001.json", {"results": [{"id": 7, "decision": "keep"}]})
        with patch.object(prepare, "read_rules", return_value=[{"hard": []}] * 5955), \
                patch("builtins.print"), self.assertRaises(RuntimeError):
            prepare.main(self.root, "not-a-real-engine", 6)
        self.assertFalse((self.root / "packets.json").exists())
        self.assertEqual(self.read("receipt-001.json")["results"][0]["decision"], "keep")

    def test_incomplete_rule_output_is_rejected(self):
        with patch.object(prepare.subprocess, "run", return_value=SimpleNamespace(stdout=b"")):
            with self.assertRaises(ValueError):
                prepare.read_rules([{"id": 1}], "not-a-real-engine")


if __name__ == "__main__":
    unittest.main()
