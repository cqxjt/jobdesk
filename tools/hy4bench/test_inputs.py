"""Fictional inputs only. Exercise evidence loss, leakage and batch constraints."""
import hashlib
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

if __package__:
    from . import bridge, prepare
else:
    import bridge, prepare


def sample(jd, **fields):
    return dict(company="示例公司", title="技术应用", city="示例市", batch="校招",
                jd=jd, expected="OLD_LABEL", note="PRIVATE_NOTE", source="PRIVATE_SOURCE") | fields


class Inputs(unittest.TestCase):
    def test_qualification_and_duty_are_separate_from_preferences(self):
        jd = ("官网工作年限：不限\n岗位职责：\n独立承担工厂控制软件开发与版本维护。\n"
              "任职要求\n1. 本科，计算机、电子工程相关专业；\n"
              "2. 理解自动化系统，曾参加过大型工厂工艺改进和数字化转型项目并有工业相机"
              "及通信协议调试经验者优先，但必须能独立编写控制模块；\n"
              "3. Python、C++优先。\n4. 此岗位为第三方合同性质。")
        prompt = prepare.prompt_for(sample(jd))
        for line in jd.splitlines():
            self.assertIn(line, prompt)

    def test_full_metadata_and_language_not_just_cet(self):
        batch = "大型企业年度储备干部校园招聘计划" * 3 + "（25/26届）"
        jd = ("任职要求：\n英语四级及以上；须熟悉定性访谈与问卷设计。\n"
              "有运营实习或项目经验，需参与过方案验证。\n"
              "能借助 AI Coding 工具在复杂业务场景中完成从分析到设计和交付的完整过程，"
              "快速搭建 Demo 并验证原型，不要求独立编程。\n加分项\n海外项目经验。")
        prompt = prepare.prompt_for(sample(jd, batch=batch))
        for part in [batch, *jd.splitlines()]:
            self.assertIn(part, prompt)
        self.assertNotIn("\n", prompt)
        for private in ("OLD_LABEL", "PRIVATE_NOTE", "PRIVATE_SOURCE"):
            self.assertNotIn(private, prompt)

    def test_english_words_and_contact_redaction(self):
        prompt = prepare.prompt_for(sample(
            "Who We Look For\nDegree in Computer Science or related fields.\n"
            "Fluency in English; Fluent in Mandarin is preferred.\nNative Thai speaker.\n"
            "联系电话：12345678901\nhello@example.invalid https://example.invalid"))
        for fragment in ("Computer Science", "Fluency in English;", "Mandarin is preferred",
                         "Native Thai speaker"):
            self.assertIn(fragment, prompt)
        for leaked in ("12345678901", "example.invalid", "https:"):
            self.assertNotIn(leaked, prompt)

    def test_prompt_budget_accounts_for_group_markers_and_never_splits_jobs(self):
        items = [{"id": i, "prompt": "岗位" * i} for i in range(1, 9)]
        batches = prepare.pack(items, batch=3, limit=29)
        self.assertEqual([x for b in batches for x in b], items)
        for b in batches:
            self.assertTrue(1 <= len(b) <= 3)
            self.assertLessEqual(sum(len(z["prompt"]) + 4 for z in b), 29)
        with self.assertRaises(ValueError):
            prepare.pack(items, batch=4, limit=19)
        for invalid in (0, 157):
            with self.assertRaises(ValueError):
                prepare.pack(items, batch=invalid)

    def test_rubric_explains_alternatives_and_eligibility_without_case_ids(self):
        cfg = {"summary": "虚构条件", "rules": {"major": "PRIVATE_MAJOR"}}
        with patch.object(bridge, "benchmark_settings", return_value=cfg):
            header = bridge.model_header()
        for word in ("实习或项目", "独立编程", "四级", "优先", "第三方", "职责", "批次", "虚构条件"):
            self.assertIn(word, header)
        self.assertNotIn("PRIVATE_MAJOR", header)

    def test_replay_rejects_changed_instructions(self):
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            payload = b'[[{"id":1,"prompt":"sample"}]]'
            (root / "packets.json").write_bytes(payload)
            (root / "manifest.json").write_text(json.dumps({
                "packets_sha256": hashlib.sha256(payload).hexdigest(),
                "instructions_sha256": "0" * 64}), encoding="utf-8")
            with self.assertRaises(ValueError):
                bridge.Replay(root, None)
