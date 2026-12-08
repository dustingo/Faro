use crate::models::{SummaryResult, Vulnerability};

pub struct RuleSummarizer;

impl RuleSummarizer {
    pub fn summarize(
        vuln: &Vulnerability,
        origin: &str,
        fallback_reason: Option<String>,
    ) -> SummaryResult {
        let id_label = vuln
            .cve_id
            .as_deref()
            .unwrap_or(vuln.canonical_key.as_str());
        let sev_zh = match vuln.severity.as_str() {
            "CRITICAL" => "严重 (CRITICAL)",
            "HIGH" => "高危 (HIGH)",
            "MEDIUM" => "中危 (MEDIUM)",
            "LOW" => "低危 (LOW)",
            _ => "未分级 (UNKNOWN)",
        };
        let cvss_part = vuln
            .cvss_score
            .map(|s| format!("，CVSS {s:.1}"))
            .unwrap_or_default();
        let kev_part = if vuln.is_kev {
            "，已确认在野利用 (CISA KEV)"
        } else {
            ""
        };

        let raw_clean = normalize_whitespace(&vuln.raw_summary);
        let excerpt = if raw_clean.is_empty() {
            normalize_whitespace(&vuln.title)
        } else {
            truncate_chars(&raw_clean, 180)
        };

        let summary_zh = format!(
            "{id_label} 评级为{sev_zh}{cvss_part}{kev_part}。{excerpt}"
        );

        let impact = if !vuln.affected_products.is_empty() {
            let preview: Vec<&str> = vuln
                .affected_products
                .iter()
                .take(4)
                .map(|s| s.as_str())
                .collect();
            let suffix = if vuln.affected_products.len() > 4 {
                format!(" 等 {} 项组件/产品", vuln.affected_products.len())
            } else {
                String::new()
            };
            format!("涉及受影响组件/产品：{}{suffix}。", preview.join("、"))
        } else {
            "原始情报未结构化列出受影响版本范围，请核对上游公告确认资产暴露面。".to_string()
        };

        let action_advice = if vuln.is_kev {
            "该漏洞已被列入已知被利用漏洞清单，请立即盘点相关暴露资产并优先应用官方安全补丁或实施临时网络隔离。"
                .to_string()
        } else if vuln.severity == "CRITICAL" || vuln.cvss_score.unwrap_or(0.0) >= 9.0 {
            "属于严重风险漏洞，建议在 24 小时内排查受影响版本并安排紧急修复或缓解措施。"
                .to_string()
        } else {
            "建议核对业务资产清单与受影响组件版本，按厂商安全公告尽快完成版本升级或安全加固。"
                .to_string()
        };

        SummaryResult {
            vuln_key: vuln.canonical_key.clone(),
            summary_zh,
            impact,
            action_advice,
            origin: origin.to_string(),
            model: None,
            prompt_version: None,
            receipt_id: None,
            fallback_reason,
        }
    }
}

fn normalize_whitespace(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let prefix: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    format!("{prefix}…")
}
