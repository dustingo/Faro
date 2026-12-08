use crate::models::{DailyDigest, DigestEntry, SourceRunStat, Vulnerability};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};

pub fn build_digest(
    digest_date: String,
    window_start: String,
    window_end: String,
    items: Vec<DigestEntry>,
    secondary_items: Vec<Vulnerability>,
    source_stats: Vec<SourceRunStat>,
    all_sources_failed: bool,
) -> DailyDigest {
    build_digest_titled(
        None,
        digest_date,
        window_start,
        window_end,
        items,
        secondary_items,
        source_stats,
        all_sources_failed,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn build_digest_titled(
    title_prefix: Option<&str>,
    digest_date: String,
    window_start: String,
    window_end: String,
    items: Vec<DigestEntry>,
    secondary_items: Vec<Vulnerability>,
    mut source_stats: Vec<SourceRunStat>,
    all_sources_failed: bool,
) -> DailyDigest {
    // Compute window, exclusive, and corroborated counts across both focus and secondary items.
    let mut window_counts: HashMap<String, usize> = HashMap::new();
    let mut exclusive_counts: HashMap<String, usize> = HashMap::new();
    let mut corroborated_counts: HashMap<String, usize> = HashMap::new();

    for v in items.iter().map(|e| &e.vuln).chain(secondary_items.iter()) {
        let mut distinct_sources: HashSet<&str> = HashSet::new();
        for s in &v.sightings {
            distinct_sources.insert(s.source_id.as_str());
        }
        if distinct_sources.is_empty() {
            distinct_sources.insert(v.primary_source_id.as_str());
        }
        let is_multi = distinct_sources.len() > 1;
        for sid in distinct_sources {
            *window_counts.entry(sid.to_string()).or_default() += 1;
            if is_multi {
                *corroborated_counts.entry(sid.to_string()).or_default() += 1;
            } else {
                *exclusive_counts.entry(sid.to_string()).or_default() += 1;
            }
        }
    }

    for stat in &mut source_stats {
        stat.window_count = *window_counts.get(&stat.source_id).unwrap_or(&0);
        stat.exclusive_count = *exclusive_counts.get(&stat.source_id).unwrap_or(&0);
        stat.corroborated_count = *corroborated_counts.get(&stat.source_id).unwrap_or(&0);
    }

    let markdown = render_markdown_titled(
        title_prefix,
        &digest_date,
        &window_start,
        &window_end,
        &items,
        &secondary_items,
        &source_stats,
        all_sources_failed,
    );

    let mut hasher = Sha256::new();
    hasher.update(markdown.as_bytes());
    let content_hash = hex::encode(hasher.finalize());

    DailyDigest {
        digest_date,
        window_start,
        window_end,
        items,
        secondary_items,
        source_stats,
        markdown,
        all_sources_failed,
        content_hash,
    }
}

pub fn render_markdown(
    digest_date: &str,
    window_start: &str,
    window_end: &str,
    items: &[DigestEntry],
    secondary_items: &[Vulnerability],
    source_stats: &[SourceRunStat],
    all_sources_failed: bool,
) -> String {
    render_markdown_titled(
        None,
        digest_date,
        window_start,
        window_end,
        items,
        secondary_items,
        source_stats,
        all_sources_failed,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn render_markdown_titled(
    title_prefix: Option<&str>,
    digest_date: &str,
    window_start: &str,
    window_end: &str,
    items: &[DigestEntry],
    secondary_items: &[Vulnerability],
    source_stats: &[SourceRunStat],
    all_sources_failed: bool,
) -> String {
    let heading = title_prefix
        .filter(|s| !s.trim().is_empty())
        .map(|s| format!("{s} — 高危漏洞报告"))
        .unwrap_or_else(|| "Vuln Radar 高危漏洞日报".to_string());
    let mut out = String::new();
    out.push_str(&format!("# {heading} ({digest_date})\n\n"));
    out.push_str(&format!(
        "- 时间窗口 (北京时间 UTC+8): `{window_start}` 至 `{window_end}` (过去 24 小时)\n"
    ));
    out.push_str(&format!(
        "- 本期重点高危: **{}** 条 | 次要/低置信高危: **{}** 条\n\n",
        items.len(),
        secondary_items.len()
    ));

    if all_sources_failed {
        out.push_str("> **告警**：本次所有已启用信源均抓取失败，以下结果不代表“今日无高危漏洞”，请检查网络连通性或信源状态。\n\n");
    }

    out.push_str("## 信源运行与覆盖对比\n\n");
    if source_stats.is_empty() {
        out.push_str("_暂无信源运行记录。_\n\n");
    } else {
        out.push_str("| 信源 | 类型 | 层级 | 状态 | 耗时(ms) | 抓取数 | 高危数 | 窗口命中 | 独占 | 交叉印证 |\n");
        out.push_str("| --- | --- | --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |\n");
        for s in source_stats {
            let status_label = match s.status.as_str() {
                "ok" => "正常",
                "failed" => "失败",
                _ => "跳过",
            };
            out.push_str(&format!(
                "| {} | `{}` | {} | {} | {} | {} | {} | {} | {} | {} |\n",
                escape_table_cell(&s.source_name),
                s.kind,
                s.tier,
                status_label,
                s.latency_ms,
                s.found_count,
                s.high_risk_count,
                s.window_count,
                s.exclusive_count,
                s.corroborated_count
            ));
        }
        out.push('\n');
    }

    out.push_str("## 重点高危漏洞摘要\n\n");
    if items.is_empty() {
        if all_sources_failed {
            out.push_str("_所有信源均抓取失败，无法确认窗口内新增高危漏洞。_\n\n");
        } else {
            out.push_str("_过去 24 小时内未发现满足重点高危条件的新增漏洞。_\n\n");
        }
    } else {
        for (idx, entry) in items.iter().enumerate() {
            let v = &entry.vuln;
            let id_label = v.cve_id.as_deref().unwrap_or(v.canonical_key.as_str());
            let cvss_str = v
                .cvss_score
                .map(|c| format!("CVSS {c:.1}"))
                .unwrap_or_else(|| "CVSS N/A".to_string());
            let kev_tag = if v.is_kev { " | KEV 在野利用" } else { "" };
            let source_names: Vec<&str> = if v.sightings.is_empty() {
                vec![v.primary_source_id.as_str()]
            } else {
                v.sightings.iter().map(|s| s.source_name.as_str()).collect()
            };

            out.push_str(&format!(
                "### {}. {} — {}\n\n",
                idx + 1,
                id_label,
                v.title
            ));
            out.push_str(&format!(
                "- **等级/评分**: `{}` | {}{} | **披露时间**: `{}`\n",
                v.severity,
                cvss_str,
                kev_tag,
                v.disclosed_at.as_deref().unwrap_or(&v.discovered_at)
            ));
            out.push_str(&format!(
                "- **来源印证 ({} 条)**: {}\n",
                source_names.len(),
                source_names.join("、")
            ));
            out.push_str(&format!("- **摘要**: {}\n", entry.summary.summary_zh));
            out.push_str(&format!("- **影响范围**: {}\n", entry.summary.impact));
            out.push_str(&format!(
                "- **处置建议**: {}\n",
                entry.summary.action_advice
            ));
            out.push_str(&format!(
                "- **摘要来源**: `{}` | **参考链接**: {}\n\n",
                entry.summary.origin, v.primary_url
            ));
        }
    }

    if !secondary_items.is_empty() {
        out.push_str("## 次要/待补齐高危漏洞清单\n\n");
        for v in secondary_items {
            let id_label = v.cve_id.as_deref().unwrap_or(v.canonical_key.as_str());
            let cvss = v
                .cvss_score
                .map(|c| format!("{c:.1}"))
                .unwrap_or_else(|| "N/A".to_string());
            out.push_str(&format!(
                "- **{}** (`{}`, CVSS {}): {} ([详情]({}))\n",
                id_label, v.severity, cvss, v.title, v.primary_url
            ));
        }
        out.push('\n');
    }

    out
}

fn escape_table_cell(raw: &str) -> String {
    raw.replace('|', "\\|").replace('\n', " ")
}
