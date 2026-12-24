"""Black-box checks for the standalone, one-page jobdesk reader.

python -B tests/search_worker.py
python -B tests/search_worker.py --live --source unitree --source nio
By default no URL reaches DNS. Live mode checks one page per selected board.
"""
import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile
from urllib.parse import urlsplit


ROOT = Path(__file__).resolve().parents[1]
FLAG = "--search-page-v1"
BOARDS = {
    "unitree": ("宇树科技", "https://unitree.zhiye.com/"),
    "sokon": ("赛力斯", "https://sokon.zhiye.com/"),
    "cccc": ("中国交建", "https://ccccltd.zhiye.com/"),
    "nio": ("蔚来", "https://nio.jobs.feishu.cn/campus"),
    "agirobot": ("智元机器人", "https://agirobot.jobs.feishu.cn/campusrecruitment/"),
    "campus": ("腾讯", "https://join.qq.com/"),
    "social": ("腾讯", "https://careers.tencent.com/"),
}
DEFAULT_BOARDS = ("unitree", "nio", "campus", "social")


def executable():
    fallback = ROOT.parent / "tmp" / "jobdesk-build" / "v1"
    target = Path(os.environ.get("CARGO_TARGET_DIR", fallback))
    path = (target / "release" / "jobdesk.exe").resolve(strict=True)
    # Old releases ignore unknown flags and open the desktop. Never probe those
    # by running them, even if the desktop is already active.
    binary = path.read_bytes()
    if (not any(FLAG.encode(enc) in binary for enc in ("utf-8", "utf-16le"))
            or "无效的采集请求".encode() not in binary):
        raise SystemExit("拒绝启动，未在发布程序内识别到独立采集命令，请先构建新版。")
    return path


def request(exe, folder, **fields):
    req = dict(v=1, name="样例公司", url="https://example.invalid/", page=1, next="")
    req.update(fields)
    env = dict(os.environ, LOCALAPPDATA=folder, APPDATA=folder, USERPROFILE=folder, HOME=folder)
    result = subprocess.run(
        [str(exe), FLAG], cwd=folder, env=env, timeout=80,
        creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
        input=json.dumps(req, ensure_ascii=False).encode("utf-8"),
        stdout=subprocess.PIPE, stderr=subprocess.PIPE, check=True,
    )
    if len(result.stdout.splitlines()) != 1:
        raise AssertionError("一次请求必须只返回一条 JSON 回执")
    reply = json.loads(result.stdout)
    if reply.get("v") != 1 or set(reply) not in ({"v", "data"}, {"v", "error"}):
        raise AssertionError("回执协议不匹配")
    if any(Path(folder).rglob("desk.sqlite3*")):
        raise AssertionError("独立采集不应打开桌面库")
    return reply


def offline(exe, folder):
    cases = [
        ({"v": 2}, "字段"),
        ({"page": 0}, "字段"),
        ({"page": -1}, "无效"),
        ({"name": " "}, "字段"),
        ({"name": "例" * 97}, "字段"),
        ({"url": "https://127.0.0.1/"}, "HTTPS"),
        ({"url": "https://[::1]/"}, "HTTPS"),
        ({"url": "https://192.168.1.9/"}, "HTTPS"),
        ({"url": "https://example.local/"}, "HTTPS"),
        ({"url": "file:///C:/test"}, "HTTPS"),
        ({"url": "https://example.invalid/?token=sample"}, "HTTPS"),
        ({"next": "https://other.invalid/2"}, "跨域"),
        ({"next": "https://10.0.0.1/"}, "HTTPS"),
    ]
    for index, (fields, expected) in enumerate(cases, 1):
        reply = request(exe, folder, **fields)
        if expected not in reply.get("error", ""):
            raise AssertionError(f"离线用例 {index} 未在预期步骤拒绝请求")
    print(f"PASS 离线 {len(cases)} 项，协议、字段、私网、凭据和跨域续页")


def check_page(data, url, number):
    page = data["page"]
    jobs = page["jobs"]
    total, offset, missing = page["total"], page["offset"], page["missing"]
    if (data["authoritative"] is not True or not page["scope"].strip()
            or offset != (number - 1) * 10 or offset > total
            or (offset and offset == total) or len(jobs) != min(10, total - offset)
            or not 0 <= missing <= len(jobs)):
        raise AssertionError("页码、覆盖量或缺件计数有误")
    hosts = {urlsplit(url).hostname}
    if url in (BOARDS["campus"][1], BOARDS["social"][1]):
        hosts.add("tencent.wd1.myworkdayjobs.com")
    for job in jobs:
        if not all(job[key].strip() for key in ("company", "title", "jd")):
            raise AssertionError("缺少岗位必要字段")
        source = urlsplit(job["source"])
        if source.scheme != "https" or source.hostname not in hosts or source.username is not None:
            raise AssertionError("岗位来源与入口不符")
    covered = f"{offset + 1}–{offset + len(jobs)}" if jobs else "空清单"
    return f"本页 {len(jobs)} 条，范围 {covered}，官网总数 {total}，缺详情 {missing} 条"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--live", action="store_true", help="读取已选官网的公开清单")
    parser.add_argument("--source", choices=BOARDS, action="append", help="可多次指定")
    parser.add_argument("--page", type=int, default=1)
    args = parser.parse_args()
    if not args.live and (args.source or args.page != 1):
        parser.error("--source 和 --page 需要显式指定 --live")
    if not 1 <= args.page <= 1000:
        parser.error("请指定有效的单页页码")
    exe = executable()
    with tempfile.TemporaryDirectory(prefix="jobdesk-page-") as folder:
        offline(exe, folder)
        if not args.live:
            return
        failures = []
        for key in dict.fromkeys(args.source or DEFAULT_BOARDS):
            name, url = BOARDS[key]
            try:
                reply = request(exe, folder, name=name, url=url, page=args.page)
                if "error" in reply:
                    raise RuntimeError(reply["error"][:180])
                print(f"PASS {key} {name} 第 {args.page} 页，{check_page(reply['data'], url, args.page)}")
            except (RuntimeError, AssertionError, KeyError, ValueError, subprocess.SubprocessError) as e:
                failures.append(key)
                print(f"未覆盖 {key} {name}，{e}")
        if failures:
            raise SystemExit("有来源未完成验证，不能记作零岗位")


if __name__ == "__main__":
    main()
