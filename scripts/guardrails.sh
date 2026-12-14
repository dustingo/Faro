#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

echo "==> Checking Python runtime removal..."
if grep -rn "agent_bridge\.py" crates/core/src apps/gui/src-tauri/src; then
  echo "FAIL: leftover agent_bridge.py reference found" >&2
  exit 1
fi
if [ -f "config/agent_bridge.py" ]; then
  echo "FAIL: config/agent_bridge.py still exists" >&2
  exit 1
fi

echo "==> Checking native Agent permission passthrough..."
agent_cli_src=$(sed -n '1,/^#\[cfg(test)\]/p' crates/core/src/agent_cli.rs)
if printf '%s\n' "$agent_cli_src" | grep -nE -- \
  '--restricted|--safe-mode|--strict-mcp-config|--no-tools|--no-extensions|--no-mcp|--no-skills|--ask-for-approval|--ignore-user-config|--ignore-rules|sandbox[^[:space:]]*[[:space:]]+read-only|approval-mode[^[:space:]]*plan|features\.(shell|multi_agent|hooks|plugins)[^[:space:]]*=[[:space:]]*false|extensions=none|faro-disabled|admin-policy|claude_tool_allowlist|BASE_AGENT_TOOLS|claude_tools'; then
  echo "FAIL: Faro-injected Agent permission restriction found" >&2
  exit 1
fi

echo "==> Checking core -> tauri architecture boundary..."
if grep -rnE '^\s*(use|extern crate)\s+tauri' crates/core/src; then
  echo "FAIL: crates/core/src must not depend on tauri" >&2
  exit 1
fi

echo "==> Checking GUI module line budgets..."
main_lines=$(wc -l < apps/gui/src/main.ts | tr -d ' ')
if [ "$main_lines" -gt 600 ]; then
  echo "FAIL: apps/gui/src/main.ts ($main_lines lines) exceeded 600-line ceiling" >&2
  exit 1
fi

for f in apps/gui/src/*.ts; do
  base="$(basename "$f")"
  if [ "$base" = "api.ts" ]; then
    continue
  fi
  n=$(wc -l < "$f" | tr -d ' ')
  if [ "$n" -gt 650 ]; then
    echo "FAIL: $f ($n lines) exceeded 650-line module limit" >&2
    exit 1
  fi
done

echo "PASS: all guardrails satisfied (main.ts=${main_lines} lines)."
