#!/usr/bin/env python3
"""
Agent bridge for faro's `agent_task` Bot.

Runs in a child process so a hung or crashing agent can never take down the
workbench. Protocol is deliberately trivial:

  stdin  <- one JSON object  {"instruction", "tools", "cwd", "max_turns", "allowed_tool_ids"}
  stdout -> JSON lines       {"type": "text", "text": ...} | {"type": "error", "message": ...}
  exit   ->  0 on success, non-zero on failure

The Claude Agent SDK is used in-process when available (no CLI fork, structured
events). If the SDK is missing we fall back to `claude -p`, which is heavier but
keeps the Bot working on machines without the Python SDK installed.
"""
from __future__ import annotations

import json
import os
import shutil
import subprocess
import sys


def emit(obj: dict) -> None:
    sys.stdout.write(json.dumps(obj, ensure_ascii=False) + "\n")
    sys.stdout.flush()


def fail(message: str, code: int = 1) -> None:
    emit({"type": "error", "message": message})
    sys.exit(code)


def build_prompt(req: dict) -> str:
    instruction = (req.get("instruction") or "").strip()
    tools = req.get("tools") or []
    lines = [instruction]
    if tools:
        lines.append("")
        lines.append("可用工具（只能调用以下这些）：")
        for t in tools:
            desc = (t.get("description") or "").strip()
            suffix = f" — {desc}" if desc else ""
            lines.append(f"- {t.get('name')} [{t.get('kind')}]{suffix}")
    lines.append("")
    lines.append("请直接输出最终结果，使用结构清晰的中文 Markdown。")
    return "\n".join(lines)


def run_with_sdk(req: dict) -> int:
    """In-process SDK path. Preferred: no CLI cold-start, structured events."""
    try:
        from claude_agent_sdk import ClaudeAgentOptions, query  # type: ignore
    except ImportError:
        return 2  # signal "SDK unavailable"

    prompt = build_prompt(req)
    options = ClaudeAgentOptions(
        cwd=req.get("cwd") or None,
        max_turns=int(req.get("max_turns") or 8),
        allowed_tools=req.get("allowed_tool_ids") or None,
    )

    async def _run() -> None:
        async for message in query(prompt=prompt, options=options):
            text = getattr(message, "text", None)
            if text:
                emit({"type": "text", "text": text})
            elif isinstance(message, str):
                emit({"type": "text", "text": message})

    import asyncio

    asyncio.run(_run())
    return 0


def run_with_cli(req: dict) -> int:
    """Fallback: fork the `claude` CLI. Heavier, but no Python SDK required."""
    binary = shutil.which("claude")
    if not binary:
        fail("未找到 claude-agent-sdk，也未找到 `claude` 可执行文件", 3)

    prompt = build_prompt(req)
    cmd = [binary, "-p", prompt]
    max_turns = int(req.get("max_turns") or 8)
    if max_turns > 0:
        cmd += ["--max-turns", str(max_turns)]
    cwd = req.get("cwd") or None

    try:
        proc = subprocess.run(
            cmd,
            cwd=cwd,
            capture_output=True,
            text=True,
            timeout=max(30, int(req.get("timeout_seconds") or 300) - 10),
        )
    except subprocess.TimeoutExpired:
        fail("agent CLI 执行超时")
    except Exception as exc:  # noqa: BLE001 - surface anything to the caller
        fail(f"agent CLI 启动失败: {exc}")

    if proc.returncode != 0:
        detail = (proc.stderr or "").strip()[:500]
        fail(f"agent CLI 退出码 {proc.returncode}: {detail}")

    out = (proc.stdout or "").strip()
    if out:
        emit({"type": "text", "text": out})
    return 0


def main() -> None:
    raw = sys.stdin.read()
    if not raw.strip():
        fail("stdin 为空，未收到任务描述")
    try:
        req = json.loads(raw)
    except json.JSONDecodeError as exc:
        fail(f"stdin 不是合法 JSON: {exc}")

    if not (req.get("instruction") or "").strip():
        fail("任务指令为空")

    # Make sure the SDK doesn't inherit an interactive TTY assumption.
    os.environ.setdefault("CI", "1")

    code = run_with_sdk(req)
    if code == 2:
        code = run_with_cli(req)
    sys.exit(code)


if __name__ == "__main__":
    main()
