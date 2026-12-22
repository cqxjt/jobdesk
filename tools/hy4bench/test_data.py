"""Small, public-only tests for the offline benchmark importer."""

import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch
import sys

if __package__:
    from . import data
else:
    import data


def sample(**fields):
    item = dict(
        company="蔚来", title="销售运营管理", city="上海",
        source="https://nio.jobs.feishu.cn/campus/position/1234/detail",
        batch="2027届校园招聘-正式批", old=True, rank=7, k="待核",
        notes="官网工作地区：上海闵行区。其他内部批注",
        jd="官网学历要求：本科及以上。官网工作年限：1-3 年工作经验。\n任职要求\n2025-2026 往届生。",
        why="上轮意见", why2="敏感备注", screen={"level": "x"}
    )
    item.update(fields)
    return item


class BenchmarkDataTests(unittest.TestCase):
    def test_isolates_labels_and_keeps_structured_requirements(self):
        original = sample()
        row = data.record(original, "nio", False, 1)
        self.assertEqual(row["jd"], original["jd"])
        self.assertEqual(row["city"], "上海闵行区")
        self.assertEqual(set(row), set(data.MODEL_FIELDS) | {"source", "expected", "old", "focus"})
        self.assertEqual((row["focus"], row["old"], row["expected"]), (True, True, "待核"))
        public = json.dumps({k: row[k] for k in data.MODEL_FIELDS}, ensure_ascii=False)
        for label in ("上轮意见", "敏感备注", "内部批注", "待核", "https:", "screen"):
            self.assertNotIn(label, public)
        self.assertFalse(data.record(sample(rank=8), "nio", False, 2)["focus"])

    def test_preserves_official_intern_and_contract_types(self):
        item = sample(batch="社会招聘")
        for key in ("old", "rank", "k", "notes", "jd"):
            del item[key]
        row = data.record(item, "nio", True, 2)
        self.assertEqual(row["batch"], "社会招聘 · 实习")
        self.assertEqual(row["expected"], "实习")
        self.assertEqual(row["jd"], "")
        self.assertFalse(row["old"] or row["focus"])
        contract = sample(notes="校招 · 外包", batch="社会招聘")
        self.assertEqual(data.record(contract, "nio", False, 3)["batch"], "社会招聘 · 外包")

    def test_placeholder_never_enters_a_prompt(self):
        item = sample(jd=data.PLACEHOLDER, k="详情待补")
        self.assertEqual(data.record(item, "nio", False, 3)["jd"], "")
        real = sample(jd="汇总竞品待核实信息，熟悉手机号登录体系。")
        self.assertEqual(data.record(real, "nio", False, 3)["jd"], real["jd"])

    def test_contacts_removed_but_year_windows_remain(self):
        text = data.clean(
            "联系人：李某；138-0000-0000 或 +86 13800000000，demo@example.invalid。"
            "https://example.invalid/a?q=tok，2025-2026往届生，1-3 年经验。"
            "\u200b账号 123456789012345678。"
        )
        for value in ("李某", "138", "invalid", "tok", "@", "123456789", "\u200b"):
            self.assertNotIn(value, text)
        self.assertIn("2025-2026往届生，1-3 年经验。", text)

    def test_source_strictly_belongs_to_the_company(self):
        for link in (
            "https://nio.jobs.feishu.cn/campus/position/1234/detail?token=123",
            "https://nio.jobs.feishu.cn.invalid/campus/position/1234/detail",
            "https://join.qq.com/post_detail.html?postid=1234",
            "http://nio.jobs.feishu.cn/campus/position/1234/detail",
            "https://user@nio.jobs.feishu.cn/campus/position/1234/detail",
        ):
            with self.subTest(link=link), self.assertRaises(ValueError):
                data.record(sample(source=link), "nio", False, 1)

    def test_cli_stable_order_and_atomic_rejection(self):
        with TemporaryDirectory() as tmp:
            base = Path(tmp)
            (base / "nio").mkdir()
            items = [
                sample(source=f"https://nio.jobs.feishu.cn/campus/position/{n}/detail", rank=n)
                for n in range(1, 9)
            ]
            path = base / "nio/rank.json"
            path.write_text(json.dumps(items[:7]), "utf-8")
            (base / "nio/interns.json").write_text(json.dumps(items[7:]), "utf-8")
            dest = base / "out"
            argv = ["data.py", str(base), str(dest)]
            with patch.object(data, "SIZES", {"nio": (7, 1)}), \
                    patch.object(data, "COUNTS", {"待核": 7, "实习": 1}), \
                    patch.object(sys, "argv", argv), patch("builtins.print"):
                data.main()
                file = dest / "catalog.json"
                before = file.read_bytes()
                rows = json.loads(before.decode("utf-8"))
                self.assertEqual([r["id"] for r in rows], list(range(1, 9)))
                self.assertEqual(rows[-1]["expected"], "实习")
                for bad in (items[:6], items[:6] + items[:1]):
                    path.write_text(json.dumps(bad), "utf-8")
                    with self.assertRaises(ValueError):
                        data.main()
                    self.assertEqual(before, file.read_bytes())


if __name__ == "__main__":
    unittest.main()
