"""Run a blind classification pass using an existing Codex ChatGPT login.

Input is the bound public snapshot, never the historical review or a desktop
database. Each invocation is a separate ephemeral text-only Codex request.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import time
from urllib.parse import urlparse
from urllib.request import getproxies

if __package__:
    from . import bridge
else:
    import bridge


MODELS = ("gpt-6-luna", "gpt-6.3-astra")


def chosen(value):
    if value in (*MODELS, "both"):
        return value
    local = bridge.benchmark_settings().get("screening", {})
    if (value is not None or not isinstance(local, dict)
            or local.get("model") not in MODELS or local.get("effort") != "low"):
        raise ValueError("请明确指定 --model 或在本机配置初筛模型及 low 档")
    return local["model"]


def bundle(packets, factor):
    """Amortize CLI startup, keeping original order and every job intact."""
    if factor not in (1, 2, 3):
        raise ValueError("仅支持合并 1 到 3 批")
    groups = []
    used = count = 0
    for packet in packets:
        size = sum(len(row["prompt"]) + 4 for row in packet)
        if not packet or len(packet) > 48 or size > 9000:
            raise ValueError("请使用按长度分批的新版题包")
        if not groups or count >= factor or used + size > 27000 or len(groups[-1]) + len(packet) > 48:
            groups.append([])
            count = used = 0
        groups[-1].extend(packet)
        used += size
        count += 1
    return groups


def schema(n):
    if not 1 <= n <= 156:
        raise ValueError("题数超出范围")
    keys = [f"{chr(65 + i//6)}{1 + i%6}" for i in range(n)]
    return dict(type="object", required=keys, additionalProperties=False,
                properties={k: dict(type="string", enum=list(bridge.CODES)) for k in keys})


def question(group):
    text = [bridge.model_header(), bridge.LEGEND,
            "仅做文本分类，不调用任何工具。逐行独立判断，每个行号只选一个分类码，按编号返回 JSON，不要解释。"]
    for key, row in zip(schema(len(group))["required"], group, strict=True):
        prompt = row["prompt"]
        if not prompt.strip() or len(prompt.splitlines()) != 1:
            raise ValueError("每岗必须是单行公开数据")
        text.append(f"{key} {bridge.outbound_text(prompt)}")
    return "\n".join(text)


def decode(raw, n):
    def unique(items):
        if len(items) != len(dict(items)):
            raise ValueError("岗位编号重复")
        return dict(items)
    data = json.loads(raw, object_pairs_hook=unique)
    keys = schema(n)["required"]
    if (not isinstance(data, dict) or set(data) != set(keys) or
            any(not isinstance(v, str) or v not in bridge.CODES for v in data.values())):
        raise ValueError("岗位编号或分类码不合法")
    return "".join(data[key] for key in keys)


def command(exe, model):
    if model not in MODELS:
        raise ValueError("禁止自动更换模型")
    args = [exe, "exec", "--ignore-user-config", "--no-subagents", "--skip-git-repo-check",
            "--ephemeral", "--sandbox", "read-only", "--model", model, "--color", "never",
            "-c", 'approval_policy="never"', "-c", 'model_reasoning_effort="low"',
            "-c", 'web_search="disabled"', "-c", "mcp_servers={}"]
    for feature in ("shell_tool", "unified_exec", "hooks", "apps", "plugins", "memories",
                    "multi_agent", "multi_agent_v2"):
        args.extend(["--disable", feature])
    return [*args, "--enable", "skip_host_skill_discovery",
            "--output-schema", "codes.json", "--json", "-"]


def parse_events(events):
    replies = []
    for event in events:
        kind = event.get("type")
        item = event.get("item", {})
        if kind in ("error", "turn.failed"):
            raise ValueError("本批请求未完成，请检查登录、额度和网络")
        if kind not in ("item.started", "item.completed"):
            continue
        if item.get("type") == "error" and item.get("severity") == "warning" and \
                item.get("message", "").startswith("Under-development features enabled: skip_host_skill_discovery"):
            continue
        if item.get("type") not in ("agent_message", "reasoning"):
            raise ValueError("出现额外工具请求或模型异常，停止计分")
        if kind == "item.completed" and item["type"] == "agent_message":
            replies.append(item["text"])
    if not events or events[-1].get("type") != "turn.completed" or len(replies) != 1:
        raise ValueError("缺少唯一完整回复")
    return replies[0], events[-1]["usage"]


def child_environment():
    # Keep the desktop login location and system settings, never API credentials.
    allowed = ("SYSTEMROOT", "WINDIR", "SYSTEMDRIVE", "COMSPEC", "PATH", "PATHEXT",
               "HOME", "HOMEDRIVE", "HOMEPATH", "USERPROFILE", "LOCALAPPDATA", "APPDATA",
               "PROGRAMDATA", "PROGRAMFILES", "PROGRAMFILES(X86)", "TEMP", "TMP", "TMPDIR",
               "LANG", "LC_ALL", "NO_PROXY")
    env = {name: os.environ[name] for name in allowed if name in os.environ}
    for key, value in getproxies().items():
        proxy = urlparse(value)
        if (key in ("https", "http") and proxy.hostname in ("127.0.0.1", "localhost", "::1")
                and not proxy.username and not proxy.password and not proxy.query and not proxy.fragment):
            env.setdefault(key.upper() + "_PROXY", value)
    return env


def invoke(model, text, n):
    exe = shutil.which("codex.exe")
    if not exe:
        raise RuntimeError("缺少 Codex CLI")
    env = child_environment()
    with tempfile.TemporaryDirectory(prefix="Jobdesk-Blind-") as tmp:
        (Path(tmp) / "codes.json").write_bytes(bridge.line(schema(n)))
        options = dict(cwd=tmp, env=env, capture_output=True,
                       creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
        login = subprocess.run([exe, "login", "status"], timeout=15, **options)
        if login.returncode or b"Logged in using ChatGPT" not in login.stdout + login.stderr:
            raise RuntimeError("需要现有 ChatGPT 登录，不使用 API 密钥")
        start = time.monotonic()
        proc = subprocess.run(command(exe, model), input=text.encode(), timeout=180, **options)
        elapsed = time.monotonic() - start
    if proc.returncode:
        raise RuntimeError("本批调用失败，已停止，不自动改用其他模型")
    raw, usage = parse_events([json.loads(line) for line in proc.stdout.splitlines() if line.strip()])
    return raw, usage, round(elapsed, 2)


def batch(out, model, number, group, *, offline=False):
    if model not in MODELS:
        raise ValueError("模型不在对照清单中")
    text = question(group)
    target = out / f"{model}-low-{number:03d}.json"
    tag = dict(model=model, effort="low", batch=number,
               prompt_sha256=hashlib.sha256(text.encode()).hexdigest(),
               ids=[item["id"] for item in group])
    existing = target.exists()
    if existing:
        result = bridge.read(target)
        if not all(result.get(k) == v for k, v in tag.items()):
            raise ValueError("已有回执与本批输入不同，请使用新目录")
    else:
        if offline:
            raise ValueError(f"{model} 第 {number} 批尚未完成")
        raw, usage, elapsed = invoke(model, text, len(group))
        result = dict(**tag, reply=raw, usage=usage, seconds=elapsed, time=bridge.stamp())
    seq = decode(result["reply"], len(group))
    votes = [dict(id=item["id"], code=c, decision=bridge.CODES[c][0], reason=bridge.CODES[c][1])
             for item, c in zip(group, seq, strict=True)]
    if existing:
        if result["results"] != votes:
            raise ValueError("回执与原始编码不一致")
    else:
        result["results"] = votes
        with target.open("xb") as stream:
            stream.write(bridge.line(result))
    return result


def collect(out, model, packets):
    """Validate prompt hashes and recalculate all labels without starting Codex."""
    return [batch(out, model, i, g, offline=True) for i, g in enumerate(packets, 1)]


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("snapshot", type=Path)
    ap.add_argument("out", type=Path)
    ap.add_argument("--model", choices=(*MODELS, "both"),
                    help="默认取本机 screening 配置，both 只用于显式对照")
    ap.add_argument("--verify-only", action="store_true", help="仅核对现有回执，不调用模型")
    ap.add_argument("--bundle", type=int, choices=(1,2,3), help="每次合并的相邻小批次数")
    args = ap.parse_args()
    model = chosen(args.model)
    src, out = args.snapshot, args.out
    bridge.Snapshot(src).coverage()
    meta = bridge.read(src / "manifest.json")
    if meta.get("protocol") != 2 or meta.get("audit") or (src / "permit.json").exists():
        raise ValueError("仅支持新版、暂停的公开初筛快照")
    if src.resolve() == out.resolve() or (out / "manifest.json").exists():
        raise ValueError("GPT 回执需要独立的输出目录")
    if not args.verify_only:
        out.mkdir(parents=True, exist_ok=True)
    factor = args.bundle
    if factor is None:
        factor = 1 if args.model else bridge.benchmark_settings()['screening'].get('bundle', 1)
    packets = bundle(bridge.read(src / "packets.json"), factor)
    for i, group in enumerate(packets, 1):
        order = MODELS if i % 2 else MODELS[::-1]
        for name in order if model == "both" else [model]:
            bridge.verify_instructions(meta)
            result = batch(out, name, i, group, offline=args.verify_only)
            print(i, name, len(result["results"]), result["seconds"], flush=True)


if __name__ == "__main__":
    main()
