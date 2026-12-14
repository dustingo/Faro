//! Tool metadata for explicitly configured Agent bridges.

use crate::models::ToolRecord;
use crate::tools::read_skill_manifest;
use serde_json::json;

/// Build the optional Faro tool manifest handed to a custom bridge. Native CLI
/// execution itself is never derived from this list or restricted by it.
pub(crate) fn build_tool_manifest(tools: &[ToolRecord]) -> Vec<serde_json::Value> {
    tools
        .iter()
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
