use serde_json::{Map, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VisualStatus { Neutral, Ok, Warn, Crit, Sky }

impl VisualStatus {
    pub fn as_css_suffix(self) -> &'static str {
        match self {
            Self::Neutral => "", Self::Ok => "ok", Self::Warn => "warn", Self::Crit => "crit", Self::Sky => "sky",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MetricItem { pub label: String, pub value: String, pub delta: String, pub status: VisualStatus }

#[derive(Clone, Debug, PartialEq)]
pub struct BarItem { pub label: String, pub num: f64, pub display: String, pub max: Option<f64>, pub status: VisualStatus }

#[derive(Clone, Debug, PartialEq)]
pub struct FlowItem { pub nodes: Vec<String>, pub edges: Vec<String> }

#[derive(Clone, Debug, PartialEq)]
pub enum MarkdownSegment {
    Markdown(String),
    Metrics(Vec<MetricItem>),
    Chart(Vec<BarItem>),
    Flow(FlowItem),
}

pub fn normalize_visual_status(raw: &str) -> VisualStatus {
    match raw.trim().to_lowercase().as_str() {
        "ok" | "good" | "success" | "正常" => VisualStatus::Ok,
        "warn" | "warning" | "medium" | "警告" | "注意" => VisualStatus::Warn,
        "crit" | "critical" | "error" | "high" | "fail" | "严重" | "异常" => VisualStatus::Crit,
        "sky" | "info" | "changed" => VisualStatus::Sky,
        _ => VisualStatus::Neutral,
    }
}

fn coalesce<'a>(obj: &'a Map<String, Value>, keys: &[&str]) -> Option<&'a Value> {
    keys.iter().find_map(|k| obj.get(*k).filter(|v| !v.is_null()))
}

fn js_number_string(n: f64) -> String {
    if n == 0.0 { "0".into() }
    else if n.is_finite() && n.fract() == 0.0 && n.abs() < 1e15 { format!("{}", n as i64) }
    else { n.to_string() }
}

fn js_string(value: Option<&Value>) -> String {
    match value {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Bool(b)) => b.to_string(),
        Some(Value::Number(n)) => n.as_f64().map(js_number_string).unwrap_or_else(|| n.to_string()),
        Some(Value::Array(items)) => items.iter().map(|i| js_string(Some(i))).collect::<Vec<_>>().join(","),
        Some(Value::Object(_)) => "[object Object]".into(),
    }
}

fn try_parse_json_array(body: &str) -> Option<Vec<Map<String, Value>>> {
    let trimmed = body.trim();
    if !trimmed.starts_with('[') { return None; }
    let objs: Vec<_> = serde_json::from_str::<Value>(trimmed).ok()?.as_array()?
        .iter().filter_map(|v| v.as_object().cloned()).collect();
    (!objs.is_empty()).then_some(objs)
}

fn strip_bullet_prefix(line: &str) -> &str {
    line.strip_prefix('-').or_else(|| line.strip_prefix('*')).map(|r| r.trim_start()).unwrap_or(line)
}

fn split_kv_line(raw: &str) -> Option<(&str, Vec<&str>)> {
    let line = raw.trim();
    if line.is_empty() || line.starts_with('#') { return None; }
    let idx = line.find([':', '：'])?;
    let sep = line[idx..].chars().next().unwrap_or(':');
    let label = strip_bullet_prefix(&line[..idx]).trim();
    let parts = line[idx + sep.len_utf8()..].trim().split('|').map(str::trim).collect();
    Some((label, parts))
}

fn parse_metrics(body: &str) -> Option<Vec<MetricItem>> {
    let mut items = Vec::new();
    if let Some(rows) = try_parse_json_array(body) {
        for r in rows {
            let (label, value) = (js_string(coalesce(&r, &["label", "name"])).trim().to_string(), js_string(coalesce(&r, &["value"])).trim().to_string());
            if !label.is_empty() && !value.is_empty() {
                items.push(MetricItem {
                    label, value,
                    delta: js_string(coalesce(&r, &["delta", "note"])).trim().to_string(),
                    status: normalize_visual_status(&js_string(coalesce(&r, &["status"]))),
                });
            }
        }
    } else if body.trim().starts_with('[') {
        return None;
    } else {
        for (label, p) in body.split('\n').filter_map(split_kv_line) {
            let value = p.first().copied().unwrap_or("");
            if !label.is_empty() && !value.is_empty() {
                items.push(MetricItem {
                    label: label.into(), value: value.into(),
                    delta: p.get(1).copied().unwrap_or("").into(),
                    status: normalize_visual_status(p.get(2).copied().unwrap_or("")),
                });
            }
        }
    }
    (!items.is_empty()).then_some(items)
}

fn js_parse_float_prefix(raw: &str) -> Option<f64> {
    let b = raw.trim_start().as_bytes();
    let (mut i, mut digits) = (0usize, false);
    if i < b.len() && matches!(b[i], b'+' | b'-') { i += 1; }
    while i < b.len() && b[i].is_ascii_digit() { digits = true; i += 1; }
    if i < b.len() && b[i] == b'.' {
        let dot = i; i += 1;
        let mut frac = false;
        while i < b.len() && b[i].is_ascii_digit() { frac = true; digits = true; i += 1; }
        if !frac { i = dot; }
    }
    if !digits { return None; }
    if i < b.len() && matches!(b[i], b'e' | b'E') {
        let save = i; i += 1;
        if i < b.len() && matches!(b[i], b'+' | b'-') { i += 1; }
        let mut exp = false;
        while i < b.len() && b[i].is_ascii_digit() { exp = true; i += 1; }
        if !exp { i = save; }
    }
    std::str::from_utf8(&b[..i]).ok()?.parse::<f64>().ok().filter(|n| n.is_finite())
}

fn find_first_number(display: &str) -> Option<f64> {
    let b = display.as_bytes();
    let mut i = 0usize;
    while i < b.len() {
        let start = i;
        if b[i] == b'-' {
            if i + 1 >= b.len() || !b[i + 1].is_ascii_digit() { i += 1; continue; }
            i += 1;
        } else if !b[i].is_ascii_digit() { i += 1; continue; }
        while i < b.len() && b[i].is_ascii_digit() { i += 1; }
        if i + 1 < b.len() && b[i] == b'.' && b[i + 1].is_ascii_digit() {
            i += 1;
            while i < b.len() && b[i].is_ascii_digit() { i += 1; }
        }
        if i < b.len() && matches!(b[i], b'e' | b'E') {
            let save = i; i += 1;
            if i < b.len() && matches!(b[i], b'+' | b'-') { i += 1; }
            let mut exp = false;
            while i < b.len() && b[i].is_ascii_digit() { exp = true; i += 1; }
            if !exp { i = save; }
        }
        return std::str::from_utf8(&b[start..i]).ok()?.parse::<f64>().ok().filter(|n| n.is_finite());
    }
    None
}

fn parse_chart(body: &str) -> Option<Vec<BarItem>> {
    let mut items = Vec::new();
    if let Some(rows) = try_parse_json_array(body) {
        for r in rows {
            let label = js_string(coalesce(&r, &["label", "name"])).trim().to_string();
            let raw_val = r.get("value");
            let num = match raw_val {
                Some(Value::Number(n)) => n.as_f64(),
                _ => js_parse_float_prefix(&js_string(raw_val)),
            };
            let Some(num) = num.filter(|n| n.is_finite()) else { continue };
            if label.is_empty() { continue; }
            let unit = js_string(coalesce(&r, &["unit"])).trim().to_string();
            let display = match raw_val {
                Some(Value::String(t)) if !t.trim().is_empty() => t.trim().to_string(),
                _ => format!("{}{unit}", js_number_string(num)),
            };
            let max = r.get("max").and_then(Value::as_f64).filter(|m| m.is_finite() && *m > 0.0);
            items.push(BarItem { label, num: num.max(0.0), display, max, status: normalize_visual_status(&js_string(coalesce(&r, &["status"]))) });
        }
    } else if body.trim().starts_with('[') {
        return None;
    } else {
        for (label, p) in body.split('\n').filter_map(split_kv_line) {
            let display = p.first().copied().unwrap_or("");
            let Some(parsed) = find_first_number(display) else { continue };
            if label.is_empty() { continue; }
            let (num, is_pct) = (parsed.max(0.0), display.contains('%'));
            let status = if p.len() > 1 { normalize_visual_status(p[1]) }
                else if is_pct && num >= 85.0 { VisualStatus::Crit }
                else if is_pct && num >= 70.0 { VisualStatus::Warn }
                else { VisualStatus::Neutral };
            items.push(BarItem { label: label.into(), num, display: display.into(), max: is_pct.then_some(100.0), status });
        }
    }
    (!items.is_empty()).then_some(items)
}

fn split_flow_chain(chain: &str) -> Vec<String> {
    let (mut segs, mut last, mut i) = (Vec::new(), 0usize, 0usize);
    while i < chain.len() {
        let rest = &chain[i..];
        let alen = if rest.starts_with("->") || rest.starts_with("=>") { 2 }
            else if rest.starts_with('→') { '→'.len_utf8() } else { 0 };
        if alen > 0 { segs.push(chain[last..i].trim().to_string()); i += alen; last = i; }
        else { i += rest.chars().next().unwrap().len_utf8(); }
    }
    segs.push(chain[last..].trim().to_string());
    segs.into_iter().filter(|s| !s.is_empty()).collect()
}

fn parse_flow(body: &str) -> Option<FlowItem> {
    let (mut nodes, mut edges) = (Vec::<String>::new(), Vec::<String>::new());
    for line in body.split('\n').map(str::trim).filter(|l| !l.is_empty()) {
        let colon = line.find(':').filter(|idx| !line[*idx + 1..].contains("->"));
        let (chain, edge) = match colon {
            Some(idx) => (line[..idx].trim(), line[idx + 1..].trim()),
            None => (line, ""),
        };
        let segs = split_flow_chain(chain);
        if segs.len() < 2 { continue; }
        for (k, seg) in segs.iter().enumerate() {
            if nodes.last().is_none_or(|last| last != seg) {
                if !nodes.is_empty() { edges.push(if k == 1 { edge.into() } else { String::new() }); }
                nodes.push(seg.clone());
            }
        }
    }
    (nodes.len() >= 2).then_some(FlowItem { nodes, edges })
}

fn parse_visual_fence(lang: &str, body: &str) -> Option<MarkdownSegment> {
    match lang.trim().to_lowercase().as_str() {
        "metrics" | "kpi" => parse_metrics(body).map(MarkdownSegment::Metrics),
        "chart" | "bars" => parse_chart(body).map(MarkdownSegment::Chart),
        "flow" | "steps" => parse_flow(body).map(MarkdownSegment::Flow),
        _ => None,
    }
}

fn parse_fence_line(line: &str) -> Option<(char, usize, &str)> {
    let b = line.as_bytes();
    let mut i = b.iter().take_while(|c| matches!(**c, b' ' | b'\t')).count();
    let ch = *b.get(i)? as char;
    if !matches!(ch, '`' | '~') { return None; }
    let start = i;
    while i < b.len() && b[i] as char == ch { i += 1; }
    (i - start >= 3).then_some((ch, i - start, &line[i..]))
}

fn leading_lang(info: &str) -> &str {
    let t = info.trim_start();
    let end = t.bytes().take_while(|b| b.is_ascii_alphanumeric() || matches!(*b, b'_' | b'+' | b'-')).count();
    &t[..end]
}

fn flush_markdown(buf: &mut String, segs: &mut Vec<MarkdownSegment>) {
    let text = buf.trim().to_string();
    buf.clear();
    if !text.is_empty() { segs.push(MarkdownSegment::Markdown(text)); }
}

pub fn split_markdown_segments(source: &str) -> Vec<MarkdownSegment> {
    let clean = source.replace("\r\n", "\n").replace('\r', "\n").replace('\0', "");
    if clean.trim().is_empty() { return Vec::new(); }
    let lines: Vec<&str> = clean.split('\n').collect();
    let (mut segs, mut md, mut i) = (Vec::new(), String::new(), 0usize);
    while i < lines.len() {
        let line = lines[i];
        if let Some((fc, flen, info)) = parse_fence_line(line) {
            let lang = leading_lang(info);
            let (mut code, mut j, mut closed) = (Vec::new(), i + 1, false);
            while j < lines.len() {
                if let Some((cc, clen, rest)) = parse_fence_line(lines[j]) {
                    if cc == fc && clen >= flen && rest.trim().is_empty() { closed = true; j += 1; break; }
                }
                code.push(lines[j]); j += 1;
            }
            if let Some(seg) = parse_visual_fence(lang, &code.join("\n")) {
                flush_markdown(&mut md, &mut segs);
                segs.push(seg);
            } else {
                md.push_str(line); md.push('\n');
                for l in &code { md.push_str(l); md.push('\n'); }
                if closed { md.push_str(lines[j - 1]); md.push('\n'); }
            }
            i = j; continue;
        }
        md.push_str(line); md.push('\n'); i += 1;
    }
    flush_markdown(&mut md, &mut segs);
    segs
}

fn strip_line_prefixes(mut line: &str) -> &str {
    let b = line.as_bytes();
    let hashes = b.iter().take_while(|c| **c == b'#').count();
    if (1..=6).contains(&hashes) && line[hashes..].starts_with(char::is_whitespace) { line = line[hashes..].trim_start(); }
    while let Some(r) = line.strip_prefix('>') { line = r.trim_start(); }
    if let Some(first) = line.chars().next() {
        if matches!(first, '-' | '*' | '+') && line[first.len_utf8()..].starts_with(char::is_whitespace) {
            line = line[first.len_utf8()..].trim_start();
        } else if first.is_ascii_digit() {
            let d = line.bytes().take_while(|c| c.is_ascii_digit()).count();
            if line.as_bytes().get(d) == Some(&b'.') && line[d + 1..].starts_with(char::is_whitespace) {
                line = line[d + 1..].trim_start();
            }
        }
    }
    let lb = line.as_bytes();
    if lb.len() >= 3 && lb[0] == b'[' && lb[2] == b']' && matches!(lb[1], b' ' | b'x' | b'X') && line[3..].starts_with(char::is_whitespace) {
        line = line[3..].trim_start();
    }
    line
}

fn is_hr(line: &str) -> bool {
    let b = line.as_bytes();
    b.len() >= 3 && matches!(b[0], b'-' | b'*' | b'_') && b.iter().all(|&x| x == b[0])
}

/// Single-pass Markdown summary/excerpt preview stripper.
pub fn strip_markdown_excerpt(raw: Option<&str>) -> String {
    let Some(raw) = raw.filter(|s| !s.is_empty()) else { return String::new() };
    for original in raw.split('\n') {
        let line = original.trim_end_matches('\r').trim();
        if line.is_empty() || line.starts_with("```") || is_hr(line) { continue; }
        let s = strip_line_prefixes(line).trim_end();
        let sh = s.trim_end_matches('#');
        let s = if sh.len() < s.len() && (sh.is_empty() || sh.ends_with([' ', '\t'])) { sh.trim_end() } else { s };
        let (bytes, mut out, mut i, mut last_space) = (s.as_bytes(), String::with_capacity(s.len().min(200)), 0usize, true);
        let push_ch = |out: &mut String, ls: &mut bool, ch: char| {
            if ch.is_whitespace() { if !*ls { out.push(' '); *ls = true; } } else { out.push(ch); *ls = false; }
        };
        while i < bytes.len() {
            let link_start = if bytes[i] == b'!' && bytes.get(i + 1) == Some(&b'[') { Some(i + 2) }
                else if bytes[i] == b'[' { Some(i + 1) } else { None };
            if let Some(ls) = link_start {
                if let Some(cbr) = s[ls..].find(']') {
                    let after = ls + cbr + 1;
                    if bytes.get(after) == Some(&b'(') {
                        if let Some(cp) = s[after + 1..].find(')') {
                            for ch in s[ls..ls + cbr].chars() { push_ch(&mut out, &mut last_space, ch); }
                            i = after + 1 + cp + 1; continue;
                        }
                    }
                }
            }
            if matches!(bytes[i], b'`' | b'*' | b'~') { i += 1; continue; }
            if bytes[i] == b'_' && !(i > 0 && bytes[i - 1].is_ascii_alphanumeric() && bytes.get(i + 1).is_some_and(u8::is_ascii_alphanumeric)) {
                i += 1; continue;
            }
            let ch = s[i..].chars().next().unwrap();
            push_ch(&mut out, &mut last_space, ch);
            i += ch.len_utf8();
        }
        let trimmed = out.trim_end();
        if !trimmed.is_empty() { return trimmed.to_string(); }
    }
    String::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_excerpt_cases() {
        assert_eq!(strip_markdown_excerpt(Some("## 研发动态\n- 第二行")), "研发动态");
        assert_eq!(strip_markdown_excerpt(Some("> **高危告警** 查看 [详情](https://example.com) `err`")), "高危告警 查看 详情 err");
        assert_eq!(strip_markdown_excerpt(Some("```sh\n# ignored heading\nactual line\n```")), "ignored heading");
        assert_eq!(strip_markdown_excerpt(Some("---\n\n- [x] 已完成备份")), "已完成备份");
        assert_eq!(strip_markdown_excerpt(Some("   ")), "");
        assert_eq!(strip_markdown_excerpt(None), "");
    }

    #[test]
    fn splits_visual_fences_into_segments() {
        let md = "```metrics\n可用率: 99.95% | +0.02% | ok\nP95 延迟: 184 ms | +42 ms | warn\n```\n\n```chart\nCPU: 72%\n内存: 48%\n```\n\n```flow\n哨兵采集 -> AI 研判 : 发现变化\nAI 研判 -> 自动归档\n```";
        let segments = split_markdown_segments(md);
        assert_eq!(segments.len(), 3);
        match &segments[0] {
            MarkdownSegment::Metrics(items) => {
                assert_eq!(items.len(), 2);
                assert_eq!((items[0].label.as_str(), items[0].value.as_str(), items[0].delta.as_str(), items[0].status), ("可用率", "99.95%", "+0.02%", VisualStatus::Ok));
                assert_eq!(items[1].status, VisualStatus::Warn);
            }
            other => panic!("unexpected {other:?}"),
        }
        match &segments[1] {
            MarkdownSegment::Chart(items) => {
                assert_eq!(items.len(), 2);
                assert_eq!((items[0].label.as_str(), items[0].num, items[0].display.as_str(), items[0].max, items[0].status), ("CPU", 72.0, "72%", Some(100.0), VisualStatus::Warn));
                assert_eq!(items[1].status, VisualStatus::Neutral);
            }
            other => panic!("unexpected {other:?}"),
        }
        match &segments[2] {
            MarkdownSegment::Flow(flow) => {
                assert_eq!(flow.nodes.iter().map(String::as_str).collect::<Vec<_>>(), vec!["哨兵采集", "AI 研判", "自动归档"]);
                assert_eq!(flow.edges.iter().map(String::as_str).collect::<Vec<_>>(), vec!["发现变化", ""]);
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn json_visual_fences_parse_and_malformed_chart_falls_back() {
        let md = "```metrics\n[{\"label\":\"Disk\",\"value\":\"86%\",\"delta\":\"+2\",\"status\":\"critical\"}]\n```";
        let segments = split_markdown_segments(md);
        assert!(matches!(&segments[0], MarkdownSegment::Metrics(items) if items[0].label == "Disk" && items[0].status == VisualStatus::Crit));
        let mixed = "# Report\n\n```rust\nfn main() { println!(\"hi\"); }\n```\n\n```chart\nCPU: 72% | crit\n```\n\nTail";
        let segments = split_markdown_segments(mixed);
        assert_eq!(segments.len(), 3);
        assert!(matches!(&segments[0], MarkdownSegment::Markdown(t) if t.contains("# Report") && t.contains("```rust") && t.contains("fn main()")));
        assert!(matches!(&segments[1], MarkdownSegment::Chart(items) if items[0].status == VisualStatus::Crit));
        assert_eq!(segments[2], MarkdownSegment::Markdown("Tail".into()));
        let malformed = split_markdown_segments("```chart\nnot a number\n```");
        assert!(matches!(&malformed[0], MarkdownSegment::Markdown(t) if t.contains("```chart")));
    }

    #[test]
    fn visual_status_mapping_matches_ts() {
        assert_eq!(normalize_visual_status("OK"), VisualStatus::Ok);
        assert_eq!(normalize_visual_status("medium"), VisualStatus::Warn);
        assert_eq!(normalize_visual_status("异常"), VisualStatus::Crit);
        assert_eq!(normalize_visual_status("changed"), VisualStatus::Sky);
        assert_eq!(normalize_visual_status("wat"), VisualStatus::Neutral);
        assert_eq!(VisualStatus::Crit.as_css_suffix(), "crit");
    }

    #[test]
    fn chart_json_display_and_parse_float_prefix() {
        let segments = split_markdown_segments("```bars\n[{\"name\":\"cpu\",\"value\":\"72.5%\",\"unit\":\"%\",\"max\":100},{\"name\":\"bad\",\"value\":\"x\"}]\n```");
        assert!(matches!(&segments[0], MarkdownSegment::Chart(items) if items.len() == 1 && items[0].label == "cpu" && items[0].num == 72.5 && items[0].display == "72.5%" && items[0].max == Some(100.0)));
        assert_eq!(js_parse_float_prefix("  -12.5ms"), Some(-12.5));
        assert_eq!(js_parse_float_prefix("abc"), None);
    }

    #[test]
    fn fullwidth_colon_wins_when_it_appears_before_ascii_colon() {
        let segments = split_markdown_segments("```metrics\n最后同步：14:30 | ok\n节点：10.0.0.1:8080\n```");
        match &segments[0] {
            MarkdownSegment::Metrics(items) => {
                assert_eq!((items[0].label.as_str(), items[0].value.as_str()), ("最后同步", "14:30"));
                assert_eq!((items[1].label.as_str(), items[1].value.as_str()), ("节点", "10.0.0.1:8080"));
            }
            other => panic!("unexpected {other:?}"),
        }
    }
}
