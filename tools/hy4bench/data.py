"""Build the isolated 2026-12-22 public benchmark. Labels stay local.

Use python data.py <snapshot directory> <destination directory>.
Never pass whole output records to a model. Only the public fields named by
MODEL_FIELDS belong to the blind input. Source links are for local audit.
"""

import argparse
from collections import Counter
import json
import os
from pathlib import Path
import re
import tempfile


MODEL_FIELDS = ("id", "company", "title", "city", "batch", "jd")
# The order is part of the benchmark. Reject missing or incomplete snapshots.
SIZES = {"tx": (2174, 624), "nio": (1309, 745), "agi": (879, 224)}
COMPANIES = {"tx": "腾讯", "nio": "蔚来", "agi": "智元机器人"}
COUNTS = {"规则拦截": 3810, "待核": 108, "专项复核": 181, "详情待补": 263, "实习": 1593}
SOURCES = {
    "tx": re.compile(
        r"https://(?:join\.qq\.com/post_detail\.html\?postid=-?[0-9]{1,22}"
        r"|careers\.tencent\.com/jobdesc\.html\?postId=-?[0-9]{1,22}"
        r"|tencent\.wd1\.myworkdayjobs\.com/Tencent_Careers/job/"
        r"(?:[A-Za-z0-9_-]+/)?[A-Za-z0-9_-]*_R[0-9]+(?:-[0-9]+)?)"
    ),
    "nio": re.compile(r"https://nio\.jobs\.feishu\.cn/(?:campus|index|intern)/position/[0-9]+/detail"),
    "agi": re.compile(r"https://agirobot\.jobs\.feishu\.cn/(?:campus|social|intern)recruitment/position/[0-9]+/detail"),
}
PLACEHOLDER = "官网招聘列表显示本职位，职责与资格暂未公开。须重新核实，不宜直接申请。"
CONTROL = re.compile(r"[\x00-\x08\x0b-\x1f\x7f\u200b-\u200f\u202a-\u202e\u2066-\u2069\ufeff]")
LINK = re.compile(r"(?:https?://|www\.)[^\s<>，。；、！？（）【】]+", re.I)
EMAIL = re.compile(r"[\w.+%-]+[＠@][a-zA-Z0-9._-]+")
IDENTIFIER = re.compile(
    r"(?<!\d)(?:\+?\d{1,3}[-. ]*)?(?:\(\d{2,4}\)[ -]*)?(?:\d[ .-]?){8,}\d[Xx]?(?!\d)"
    r"|\d{7,}[Xx]?"
    r"|[A-Za-z0-9_-]{45,}"
)
CONTACT = re.compile(
    r"(?:联系人|联系方式|邮箱|联系电话|手机号码?|微信号|QQ号|家庭住址|身份证号|学号|电子邮件)"
    r"\s*[：:]\s*[^，。；、\n]+", re.I
)


def clean(value):
    if not isinstance(value, str):
        raise ValueError("public field must be text")
    text = CONTROL.sub("", value.replace("\r\n", "\n").replace("\r", "\n"))
    text = LINK.sub("[链接已略]", text)
    text = EMAIL.sub("[邮箱已略]", text)
    text = CONTACT.sub("[联系信息已略]", text)
    return IDENTIFIER.sub("[标识已略]", text).strip()


def record(row, company, intern, number):
    """Project explicitly named public fields. Never export arbitrary notes."""
    if row["company"] != COMPANIES[company] or not SOURCES[company].fullmatch(row["source"]):
        raise ValueError(f"unrecognized source or company at row {number}")
    title, city, batch = (clean(row[key]) for key in ("title", "city", "batch"))
    if not title or not batch:
        raise ValueError(f"incomplete public fields at row {number}")
    jd = clean(row.get("jd", ""))
    if jd == PLACEHOLDER:
        jd = ""
    # These metadata fields originate in the public posting, not in the
    # screening decision. Some portal titles omit the employment type.
    if intern and "实习" not in batch:
        batch += " · 实习"
    if company == "nio":
        notes = row.get("notes", "")
        district = re.search(r"官网工作地区：([^。；\n]+)", notes)
        if district:
            city = clean(district[1]) or city
        if " · 外包" in notes and "外包" not in batch:
            batch += " · 外包"
    expected = "实习" if intern else row["k"]
    if expected not in COUNTS or intern != (expected == "实习"):
        raise ValueError(f"invalid baseline label at row {number}")
    return {
        "id": number, "company": row["company"], "title": title, "city": city,
        "source": row["source"], "batch": batch, "jd": jd, "expected": expected,
        "old": bool(row.get("old", False)), "focus": not intern and row["rank"] <= 7,
    }


def build(snapshot):
    rows, seen = [], set()
    for company, sizes in SIZES.items():
        for filename, size in zip(("rank.json", "interns.json"), sizes):
            path = snapshot / company / filename
            items = json.loads(path.read_text(encoding="utf-8-sig"))
            if not isinstance(items, list) or len(items) != size:
                raise ValueError(f"wrong snapshot size for {company}/{filename}, expected {size}")
            for item in items:
                row = record(item, company, filename == "interns.json", len(rows) + 1)
                if row["source"] in seen:
                    raise ValueError(f"duplicate official URL at row {row['id']}")
                seen.add(row["source"])
                rows.append(row)
    if Counter(r["expected"] for r in rows) != COUNTS or sum(r["focus"] for r in rows) != 7:
        raise ValueError("benchmark baseline mismatch")
    return rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("snapshot", type=Path)
    parser.add_argument("destination", type=Path)
    args = parser.parse_args()
    rows = build(args.snapshot)
    args.destination.mkdir(parents=True, exist_ok=True)
    out = args.destination / "catalog.json"
    temp = tempfile.NamedTemporaryFile(dir=args.destination, mode="w", encoding="utf-8", delete=False)
    try:
        with temp:
            json.dump(rows, temp, ensure_ascii=False, separators=(",", ":"), allow_nan=False)
        os.replace(temp.name, out)
    finally:
        Path(temp.name).unlink(missing_ok=True)
    print(json.dumps({
        "count": len(rows),
        "by_company": dict(Counter(r["company"] for r in rows)),
        "by_label": dict(Counter(r["expected"] for r in rows)),
        "empty_jd": sum(not r["jd"] for r in rows),
        "old": sum(r["old"] for r in rows),
        "focus": sum(r["focus"] for r in rows),
    }, ensure_ascii=False))


if __name__ == "__main__":
    main()
