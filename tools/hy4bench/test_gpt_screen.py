"""No network or model calls in these protocol tests."""
import unittest
from unittest.mock import patch
from pathlib import Path
from tempfile import TemporaryDirectory

if __package__:
    from . import bridge, gpt_screen as screen
else:
    import bridge, gpt_screen as screen


class Classifier(unittest.TestCase):
    def test_child_environment_omits_model_and_bridge_credentials(self):
        fake = {"PATH": "test", "SystemRoot": "example", "OPENAI_API_KEY": "dummy",
                "DSH_API_KEY": "dummy", "CODEX_API_KEY": "dummy", "jobdesk_worker_workspace": "dummy",
                "another_secret": "dummy", "GPT_TOKEN": "dummy"}
        with patch.dict(screen.os.environ, fake, clear=True), patch.object(screen, "getproxies", return_value={}):
            self.assertEqual({k.upper() for k in screen.child_environment()}, {"PATH", "SYSTEMROOT"})

    def test_question_masks_contacts_and_credentials_after_loading_packets(self):
        self.assertEqual(bridge.outbound_text("jobdesk-testing-project"), "jobdesk-testing-project")
        self.assertNotIn("fictional-value", bridge.outbound_text("DSH_API_KEY=fictional-value"))
        profile = {"summary": "产品运营，邮箱：test@example.invalid，微信：ExampleWeChat"}
        old_job = "运营助理，Authorization: Bearer ExampleBearer，sk-" + "FictionalKey" * 3
        with patch.object(bridge, "benchmark_settings", return_value=profile):
            prompt = screen.question([{"prompt": old_job}])
        self.assertIn("产品运营", prompt)
        self.assertIn("运营助理", prompt)
        for marker in ("example.invalid", "ExampleWeChat", "ExampleBearer", "FictionalKey"):
            self.assertNotIn(marker, prompt)

    def test_merge_preserves_order_and_limits(self):
        groups = [[dict(id=i, prompt="公开摘录")] for i in range(8)]
        self.assertEqual([len(g) for g in screen.bundle(groups, 3)], [3,3,2])
        self.assertEqual(screen.bundle(groups, 1), groups)
        self.assertEqual([r['id'] for g in screen.bundle(groups, 3) for r in g],list(range(8)))
        with self.assertRaises(ValueError):
            screen.bundle(groups, 0)
        large = [dict(id=i, prompt="测试")for i in range(30)]
        self.assertEqual([len(g) for g in screen.bundle([large]*3,3)], [30,30,30])

    def test_screening_choice_is_local_low_only_and_never_falls_back(self):
        with patch.object(bridge,"benchmark_settings",return_value={"screening":{"model":"gpt-6.3-astra","effort":"low"}}):
            self.assertEqual(screen.chosen(None), "gpt-6.3-astra")
            self.assertEqual(screen.chosen("both"), "both")
        for choice in ({}, {"model":"gpt-6.3-astra","effort":"high"}, {"model":"auto","effort":"low"}):
            with patch.object(bridge,"benchmark_settings",return_value={"screening": choice}):
                with self.assertRaises(ValueError):
                    screen.chosen(None)

    def test_delivery_is_blind_and_ordered(self):
        group = [dict(id=n+30, prompt=f"示例岗位 {n}", advice="SECRET") for n in range(11)]
        question = screen.question(group)
        self.assertIn("A6 示例岗位 5\nB1 示例岗位 6", question)
        self.assertNotIn("SECRET", question)
        self.assertNotIn("30", question)
        self.assertEqual(screen.schema(11)["required"][-1],"B5")
        self.assertEqual(screen.decode('{"A2":"P","A1":"K"}', 2), "KP")
        for bad in ('{"A1":"K"}','{"A1":"K","A1":"P","A2":"G"}',
                    '{"A1":"K","A2":"X"}','{"A1":"K","B2":"P"}'):
            with self.assertRaises(ValueError):
                screen.decode(bad, 2)

    def test_command_and_events_cannot_invoke_tools_or_switch_models(self):
        params = screen.command("codex.exe", "gpt-6-luna")
        for arg in ("--no-subagents","--ignore-user-config","read-only","--ephemeral",
                    "shell_tool","apps","hooks","plugins","memories",'web_search="disabled"',
                    'model_reasoning_effort="low"'):
            self.assertIn(arg, params)
        with self.assertRaises(ValueError):
            screen.command("codex.exe", "auto")
        ok = [{"type":"item.completed","item":{"type":"agent_message","text":"A:K"}},
              {"type":"turn.completed","usage":{"input_tokens":10,"cached_input_tokens":2,"output_tokens":5}}]
        self.assertEqual(screen.parse_events(ok)[0],"A:K")
        for e in ({"type":"item.started","item":{"type":"command_execution"}},
                  {"type":"item.completed","item":{"type":"mcp_tool_call"}},
                  {"type":"item.completed","item":{"type":"error","message":"model changed"}},
                  {"type":"error","message":"quota"}):
            with self.assertRaises(ValueError):
                screen.parse_events([e,*ok])

    def test_no_overwriting_completed_batches_or_accepting_changed_questions(self):
        with TemporaryDirectory() as tmp:
            d = Path(tmp)
            items = [dict(id=4, prompt="本科毕业"),dict(id=3, prompt="欢迎应届生")]
            with patch.object(screen,"invoke",return_value=('{"A1":"K","A2":"T"}',{"input_tokens":20,"output_tokens":3},1.25)) as call:
                r = screen.batch(d,"gpt-6-luna",1,items)
                self.assertEqual([x["id"] for x in r["results"]],[4,3])
                self.assertEqual(r,screen.batch(d,"gpt-6-luna",1,items))
                with self.assertRaises(ValueError):
                    screen.batch(d,"gpt-6-luna",1,items[::-1])
                call.assert_called_once()

    def test_collect_is_offline_and_rejects_missing_or_modified_results(self):
        with TemporaryDirectory() as tmp:
            d = Path(tmp)
            group = [dict(id=9, prompt="本科毕业")]
            with patch.object(screen,"invoke",side_effect=AssertionError("no model")):
                with self.assertRaises(ValueError):
                    screen.collect(d, "gpt-6-luna", [group])
            with patch.object(screen,"invoke",return_value=('{"A1":"K"}',{},1.5)):
                record = screen.batch(d,"gpt-6-luna",1,group)
            self.assertEqual(screen.collect(d, "gpt-6-luna", [group]), [record])
            record["results"][0]["decision"]="reject"
            next(d.glob("*.json")).write_bytes(bridge.line(record))
            with self.assertRaises(ValueError):
                screen.collect(d, "gpt-6-luna", [group])
