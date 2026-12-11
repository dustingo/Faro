//! Tool metadata for explicitly configured Agent bridges.

use crate::models::ToolRecord;
use crate::tools::read_skill_manifest;
use serde_json::json;

/// 调研型 Agent 的最小能力集：读文件、检索、联网抓取、把结果写进 run 目录。
/// 这几项不依赖任何 Tool 绑定 —— 没有它们，「去查一件事」这个任务根本没法完成。
const BASE_AGENT_TOOLS: &[&str] = &["Read", "Grep", "Glob", "Write", "WebSearch", "WebFetch"];

/// 把 Faro 的 Tool 映射成 Claude 运行时认识的工具名。
///
/// 这里曾经直接拿 `tools.id` 当 allowed_tools 传下去 —— 运行时不认识这些 ID，
/// 于是连 Bash/WebFetch 都没被授权，agent 起来之后所有网络访问都被权限系统拦掉。
/// 工具的 **kind** 才决定它落到运行时哪个工具上。
pub fn claude_tool_allowlist(tools: &[ToolRecord]) -> (Vec<String>, Vec<String>) {
    let mut allowed: Vec<String> = BASE_AGENT_TOOLS.iter().map(|s| s.to_string()).collect();
    let mut warnings: Vec<String> = Vec::new();
    let mut has_bash = false;
    let mut has_skill = false;
    let mut mcp_count = 0usize;

    for t in tools {
        match t.kind.trim().to_ascii_lowercase().as_str() {
            "cli" => has_bash = true,
            "skill" => has_skill = true,
            "mcp" => mcp_count += 1,
            _ => {}
        }
    }

    if has_bash {
        allowed.push("Bash".to_string());
    }
    if has_skill {
        // SKILL.md 由运行时自己发现；这里只是允许它调用 Skill 工具。
        allowed.push("Skill".to_string());
    }
    if mcp_count > 0 {
        warnings.push(format!(
            "绑定了 {mcp_count} 个 MCP 工具，但 MCP server 需要在 Agent 运行时侧注册，本 Bot 未接入"
        ));
    }
    (allowed, warnings)
}

/// Build the tool manifest handed to the agent. MCP/Skill entries are described
/// rather than executed here — the agent runtime owns MCP session handling.
pub(crate) fn build_tool_manifest(
    tools: &[ToolRecord],
    allowed_ids: &[String],
) -> Vec<serde_json::Value> {
    tools
        .iter()
        .filter(|t| allowed_ids.is_empty() || allowed_ids.iter().any(|id| id == &t.id))
        .filter(|t| t.enabled && t.allow_exec)
        .map(|t| {
            let description = if t.kind.trim().eq_ignore_ascii_case("skill") {
                match read_skill_manifest(std::path::Path::new(t.command.trim())) {
                    Ok((_name, desc)) if !desc.is_empty() => desc,
                    _ => t.description.clone(),
                }
            } else {
                t.description.clone()
            };
            json!({
                "id": t.id,
                "name": t.name,
                "kind": t.kind,
                "command": t.command,
                "args": t.args_template,
                "description": description,
            })
        })
        .collect()
}
