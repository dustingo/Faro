#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

echo "==> Checking Python runtime removal..."
if grep -rn "agent_bridge\.py" crates/core/src apps/gpui/src; then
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

echo "==> Checking core -> desktop UI architecture boundary..."
if grep -rnE '^\s*(use|extern crate)\s+(tauri|gpui)' crates/core/src; then
  echo "FAIL: crates/core/src must not depend on desktop UI crates" >&2
  exit 1
fi

echo "==> Checking GPUI desktop assets & Tauri removal..."
if [ -d "apps/gui" ]; then
  echo "FAIL: legacy apps/gui directory still exists" >&2
  exit 1
fi

for asset in \
  "apps/gpui/assets/icons/icon.icns" \
  "apps/gpui/assets/icons/128x128@2x.png"; do
  if [ ! -f "$asset" ]; then
    echo "FAIL: missing GPUI asset: $asset" >&2
    exit 1
  fi
done

if [ -e "apps/gpui/src/studio" ] || [ -e "apps/gpui/assets/studio" ]; then
  echo "FAIL: retired Watchroom/Studio files still present" >&2
  exit 1
fi

echo "PASS: all guardrails satisfied."
