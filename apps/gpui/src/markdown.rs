use serde_json::{Map, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VisualStatus {
    Neutral,
    Ok,
    Warn,
    Crit,
    Sky,
}

impl VisualStatus {
    pub fn as_css_suffix(self) -> &'static str {
        match self {
            VisualStatus::Neutral => "",
            VisualStatus::Ok => "ok",
            VisualStatus::Warn => "warn",
            VisualStatus::Crit => "crit",
            VisualStatus::Sky => "sky",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MetricItem {
    pub label: String,
    pub value: String,
    pub delta: String,
    pub status: VisualStatus,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BarItem {
    pub label: String,
    pub num: f64,
    pub display: String,
    pub max: Option<f64>,
    pub status: VisualStatus,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FlowItem {
    pub nodes: Vec<String>,
    /// `edges[i]` labels the arrow between `nodes[i]` and `nodes[i + 1]` (may be empty).
    pub edges: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum MarkdownSegment {
    Markdown(String),
    Metrics(Vec<MetricItem>),
    Chart(Vec<BarItem>),
    Flow(FlowItem),
}

pub fn normalize_visual_status(raw: &str) -> VisualStatus {
    let s = raw.trim().to_lowercase();
    match s.as_str() {
        "ok" | "good" | "success" | "正常" => VisualStatus::Ok,
        "warn" | "warning" | "medium" | "警告" | "注意" => VisualStatus::Warn,
        "crit" | "critical" | "error" | "high" | "fail" | "严重" | "异常" => VisualStatus::Crit,
        "sky" | "info" | "changed" => VisualStatus::Sky,
        _ => VisualStatus::Neutral,
    }
}

fn coalesce<'a>(obj: &'a Map<String, Value>, keys: &[&str]) -> Option<&'a Value> {
    for key in keys {
        if let Some(value) = obj.get(*key) {
            if !value.is_null() {
                return Some(value);
            }
        }
    }
    None
}

fn js_string(value: Option<&Value>) -> String {
    match value {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Bool(b)) => b.to_string(),
        Some(Value::Number(n)) => n
            .as_f64()
            .map(js_number_string)
            .unwrap_or_else(|| n.to_string()),
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| js_string(Some(item)))
            .collect::<Vec<_>>()
            .join(","),
        Some(Value::Object(_)) => "[object Object]".to_string(),
    }
}

fn js_number_string(n: f64) -> String {
    if n == 0.0 {
        "0".to_string()
    } else if n.is_finite() && n.fract() == 0.0 && n.abs() < 1e15 {
        format!("{}", n as i64)
    } else {
        n.to_string()
    }
}

fn try_parse_json_array(body: &str) -> Option<Vec<Map<String, Value>>> {
    let trimmed = body.trim();
    if !trimmed.starts_with('[') {
        return None;
    }
    let parsed: Value = serde_json::from_str(trimmed).ok()?;
    let array = parsed.as_array()?;
    let objs: Vec<Map<String, Value>> = array
        .iter()
        .filter_map(|value| value.as_object().cloned())
        .collect();
    if objs.is_empty() {
        None
    } else {
        Some(objs)
    }
}

fn strip_bullet_prefix(line: &str) -> &str {
    if let Some(rest) = line.strip_prefix('-').or_else(|| line.strip_prefix('*')) {
        rest.trim_start_matches(|c: char| c.is_whitespace())
    } else {
        line
    }
}

fn parse_metrics(body: &str) -> Option<Vec<MetricItem>> {
    let mut items: Vec<MetricItem> = Vec::new();
    if let Some(rows) = try_parse_json_array(body) {
        for row in rows {
            let label = js_string(coalesce(&row, &["label", "name"]))
                .trim()
                .to_string();
            let value = js_string(coalesce(&row, &["value"])).trim().to_string();
            let delta = js_string(coalesce(&row, &["delta", "note"]))
                .trim()
                .to_string();
            let status = normalize_visual_status(&js_string(coalesce(&row, &["status"])));
            if !label.is_empty() && !value.is_empty() {
                items.push(MetricItem {
                    label,
                    value,
                    delta,
                    status,
                });
            }
        }
    } else {
        for raw_line in body.split('\n') {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some(index) = line.find([':', '：']) else {
                continue;
            };
            let sep = line[index..].chars().next().unwrap_or(':');
            let label = strip_bullet_prefix(&line[..index]).trim().to_string();
            let rest = line[index + sep.len_utf8()..].trim();
            let parts: Vec<&str> = rest.split('|').map(str::trim).collect();
            let value = parts.first().copied().unwrap_or("").to_string();
            let delta = parts.get(1).copied().unwrap_or("").to_string();
            let status = normalize_visual_status(parts.get(2).copied().unwrap_or(""));
            if !label.is_empty() && !value.is_empty() {
                items.push(MetricItem {
                    label,
                    value,
                    delta,
                    status,
                });
            }
        }
    }
    if items.is_empty() {
        None
    } else {
        Some(items)
    }
}

fn js_parse_float_prefix(raw: &str) -> Option<f64> {
    let s = raw.trim_start();
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0usize;
    if i < chars.len() && (chars[i] == '+' || chars[i] == '-') {
        i += 1;
    }
    let mut digits = false;
    while i < chars.len() && chars[i].is_ascii_digit() {
        digits = true;
        i += 1;
    }
    if i < chars.len() && chars[i] == '.' {
        let dot = i;
        i += 1;
        let mut frac = false;
        while i < chars.len() && chars[i].is_ascii_digit() {
            frac = true;
            digits = true;
            i += 1;
        }
        if !frac {
            i = dot;
        }
    }
    if !digits {
        return None;
    }
    if i < chars.len() && (chars[i] == 'e' || chars[i] == 'E') {
        let save = i;
        i += 1;
        if i < chars.len() && (chars[i] == '+' || chars[i] == '-') {
            i += 1;
        }
        let mut exp = false;
        while i < chars.len() && chars[i].is_ascii_digit() {
            exp = true;
            i += 1;
        }
        if !exp {
            i = save;
        }
    }
    let slice: String = chars[..i].iter().collect();
    slice.parse::<f64>().ok().filter(|n| n.is_finite())
}

fn find_first_number(display: &str) -> Option<f64> {
    let chars: Vec<char> = display.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        let start = i;
        let mut j = i;
        if chars[j] == '-' {
            j += 1;
            if j >= chars.len() || !chars[j].is_ascii_digit() {
                i += 1;
                continue;
            }
        } else if !chars[j].is_ascii_digit() {
            i += 1;
            continue;
        }
        while j < chars.len() && chars[j].is_ascii_digit() {
            j += 1;
        }
        if j < chars.len()
            && chars[j] == '.'
            && j + 1 < chars.len()
            && chars[j + 1].is_ascii_digit()
        {
            j += 1;
            while j < chars.len() && chars[j].is_ascii_digit() {
                j += 1;
            }
        }
        let slice: String = chars[start..j].iter().collect();
        return slice.parse::<f64>().ok().filter(|n| n.is_finite());
    }
    None
}

fn parse_chart(body: &str) -> Option<Vec<BarItem>> {
    let mut items: Vec<BarItem> = Vec::new();
    if let Some(rows) = try_parse_json_array(body) {
        for row in rows {
            let label = js_string(coalesce(&row, &["label", "name"]))
                .trim()
                .to_string();
            let raw_val = row.get("value");
            let num = match raw_val {
                Some(Value::Number(n)) => n.as_f64(),
                _ => js_parse_float_prefix(&js_string(raw_val)),
            };
            let Some(num) = num.filter(|n| n.is_finite()) else {
                continue;
            };
            if label.is_empty() {
                continue;
            }
            let unit = js_string(coalesce(&row, &["unit"])).trim().to_string();
            let display = match raw_val {
                Some(Value::String(text)) if !text.trim().is_empty() => text.trim().to_string(),
                _ => format!("{}{}", js_number_string(num), unit),
            };
            let max = match row.get("max") {
                Some(Value::Number(n)) => n.as_f64().filter(|m| *m > 0.0),
                _ => None,
            };
            let status = normalize_visual_status(&js_string(coalesce(&row, &["status"])));
            items.push(BarItem {
                label,
                num: num.max(0.0),
                display,
                max,
                status,
            });
        }
    } else {
        for raw_line in body.split('\n') {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some(sep_idx) = line.find([':', '：']) else {
                continue;
            };
            let sep_char = line[sep_idx..].chars().next().unwrap_or(':');
            let label = strip_bullet_prefix(&line[..sep_idx]).trim().to_string();
            let rest = line[sep_idx + sep_char.len_utf8()..].trim();
            let parts: Vec<&str> = rest.split('|').map(str::trim).collect();
            let display = parts.first().copied().unwrap_or("").to_string();
            let Some(parsed) = find_first_number(&display) else {
                continue;
            };
            if label.is_empty() {
                continue;
            }
            let num = parsed.max(0.0);
            let is_pct = display.contains('%');
            let status = if parts.len() > 1 {
                normalize_visual_status(parts[1])
            } else if is_pct && num >= 85.0 {
                VisualStatus::Crit
            } else if is_pct && num >= 70.0 {
                VisualStatus::Warn
            } else {
                VisualStatus::Neutral
            };
            items.push(BarItem {
                label,
                num,
                display,
                max: if is_pct { Some(100.0) } else { None },
                status,
            });
        }
    }
    if items.is_empty() {
        None
    } else {
        Some(items)
    }
}

fn split_flow_chain(chain: &str) -> Vec<String> {
    let mut segments: Vec<String> = Vec::new();
    let mut last = 0usize;
    let mut i = 0usize;
    while i < chain.len() {
        let rest = &chain[i..];
        let arrow_len = if rest.starts_with("->") || rest.starts_with("=>") {
            2
        } else if rest.starts_with('→') {
            '→'.len_utf8()
        } else {
            0
        };
        if arrow_len > 0 {
            segments.push(chain[last..i].trim().to_string());
            i += arrow_len;
            last = i;
            continue;
        }
        let ch = rest.chars().next().unwrap();
        i += ch.len_utf8();
    }
    segments.push(chain[last..].trim().to_string());
    segments
        .into_iter()
        .filter(|segment| !segment.is_empty())
        .collect()
}

fn parse_flow(body: &str) -> Option<FlowItem> {
    let mut nodes: Vec<String> = Vec::new();
    let mut edges: Vec<String> = Vec::new();
    for raw_line in body.split('\n') {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        let colon_idx = line
            .find(':')
            .filter(|index| !line[*index + 1..].contains("->"));
        let edge_label = colon_idx
            .map(|index| line[index + 1..].trim().to_string())
            .unwrap_or_default();
        let chain_part = match colon_idx {
            Some(index) => line[..index].trim(),
            None => line,
        };
        let segments = split_flow_chain(chain_part);
        if segments.len() < 2 {
            continue;
        }
        for (k, segment) in segments.iter().enumerate() {
            let is_new = nodes.last().map(|last| last != segment).unwrap_or(true);
            if is_new {
                if !nodes.is_empty() {
                    edges.push(if k == 1 {
                        edge_label.clone()
                    } else {
                        String::new()
                    });
                }
                nodes.push(segment.clone());
            }
        }
    }
    if nodes.len() < 2 {
        None
    } else {
        Some(FlowItem { nodes, edges })
    }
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
    let bytes = line.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() && (bytes[i] == b' ' || bytes[i] == b'\t') {
        i += 1;
    }
    if i >= bytes.len() {
        return None;
    }
    let ch = bytes[i] as char;
    if ch != '`' && ch != '~' {
        return None;
    }
    let start = i;
    while i < bytes.len() && bytes[i] as char == ch {
        i += 1;
    }
    let len = i - start;
    if len < 3 {
        return None;
    }
    Some((ch, len, &line[i..]))
}

fn leading_lang(info: &str) -> &str {
    let trimmed = info.trim_start();
    let bytes = trimmed.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let byte = bytes[i];
        if byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'+' || byte == b'-' {
            i += 1;
        } else {
            break;
        }
    }
    &trimmed[..i]
}

fn flush_markdown(buffer: &mut String, segments: &mut Vec<MarkdownSegment>) {
    let text = buffer.trim().to_string();
    buffer.clear();
    if !text.is_empty() {
        segments.push(MarkdownSegment::Markdown(text));
    }
}

/// Split a Markdown document into prose blocks (for TextView) and declarative
/// visual fence blocks (`metrics`/`chart`/`flow` and their aliases).
pub fn split_markdown_segments(source: &str) -> Vec<MarkdownSegment> {
    let clean = source
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\0', "");
    if clean.trim().is_empty() {
        return Vec::new();
    }
    let lines: Vec<&str> = clean.split('\n').collect();
    let mut segments: Vec<MarkdownSegment> = Vec::new();
    let mut markdown = String::new();
    let mut i = 0usize;
    while i < lines.len() {
        let line = lines[i];
        if let Some((fence_char, fence_len, info)) = parse_fence_line(line) {
            let lang = leading_lang(info).to_string();
            let mut code_lines: Vec<&str> = Vec::new();
            let mut j = i + 1;
            let mut closed = false;
            while j < lines.len() {
                if let Some((close_char, close_len, rest)) = parse_fence_line(lines[j]) {
                    if close_char == fence_char && close_len >= fence_len && rest.trim().is_empty()
                    {
                        closed = true;
                        j += 1;
                        break;
                    }
                }
                code_lines.push(lines[j]);
                j += 1;
            }
            let body = code_lines.join("\n");
            if let Some(segment) = parse_visual_fence(&lang, &body) {
                flush_markdown(&mut markdown, &mut segments);
                segments.push(segment);
            } else {
                markdown.push_str(line);
                markdown.push('\n');
                for code_line in &code_lines {
                    markdown.push_str(code_line);
                    markdown.push('\n');
                }
                if closed {
                    markdown.push_str(lines[j - 1]);
                    markdown.push('\n');
                }
            }
            i = j;
            continue;
        }
        markdown.push_str(line);
        markdown.push('\n');
        i += 1;
    }
    flush_markdown(&mut markdown, &mut segments);
    segments
}

fn strip_leading_heading(line: &str) -> &str {
    let bytes = line.as_bytes();
    let mut count = 0usize;
    while count < bytes.len() && bytes[count] == b'#' {
        count += 1;
    }
    if (1..=6).contains(&count) {
        let after = &line[count..];
        if after
            .chars()
            .next()
            .map(|c| c.is_whitespace())
            .unwrap_or(false)
        {
            return after.trim_start_matches(|c: char| c.is_whitespace());
        }
    }
    line
}

fn strip_blockquote_prefix(mut line: &str) -> &str {
    while let Some(rest) = line.strip_prefix('>') {
        line = rest.trim_start_matches(|c: char| c.is_whitespace());
    }
    line
}

fn strip_list_prefix(line: &str) -> &str {
    let Some(first) = line.chars().next() else {
        return line;
    };
    if matches!(first, '-' | '*' | '+') {
        let rest = &line[first.len_utf8()..];
        if rest
            .chars()
            .next()
            .map(|c| c.is_whitespace())
            .unwrap_or(false)
        {
            return rest.trim_start_matches(|c: char| c.is_whitespace());
        }
    }
    if first.is_ascii_digit() {
        let bytes = line.as_bytes();
        let mut i = 0usize;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        if i < bytes.len() && bytes[i] == b'.' {
            let rest = &line[i + 1..];
            if rest
                .chars()
                .next()
                .map(|c| c.is_whitespace())
                .unwrap_or(false)
            {
                return rest.trim_start_matches(|c: char| c.is_whitespace());
            }
        }
    }
    line
}

fn strip_task_marker(line: &str) -> &str {
    let bytes = line.as_bytes();
    if bytes.len() >= 3
        && bytes[0] == b'['
        && bytes[2] == b']'
        && matches!(bytes[1], b' ' | b'x' | b'X')
    {
        let rest = &line[3..];
        if rest
            .chars()
            .next()
            .map(|c| c.is_whitespace())
            .unwrap_or(false)
        {
            return rest.trim_start_matches(|c: char| c.is_whitespace());
        }
    }
    line
}

fn replace_images(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut i = 0usize;
    while i < input.len() {
        let rest = &input[i..];
        if let Some(after) = rest.strip_prefix("![") {
            if let Some(close_rel) = after.find(']') {
                let close = 2 + close_rel;
                if rest[close + 1..].starts_with('(') {
                    if let Some(end_rel) = rest[close + 2..].find(')') {
                        let end = close + 2 + end_rel;
                        out.push_str(&after[..close_rel]);
                        i += end + 1;
                        continue;
                    }
                }
            }
        }
        let ch = rest.chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn replace_links(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut i = 0usize;
    while i < input.len() {
        let rest = &input[i..];
        if let Some(after) = rest.strip_prefix('[') {
            if let Some(close_rel) = after.find(']') {
                let close = 1 + close_rel;
                if close > 1 && rest[close + 1..].starts_with('(') {
                    if let Some(end_rel) = rest[close + 2..].find(')') {
                        let end = close + 2 + end_rel;
                        out.push_str(&after[..close_rel]);
                        i += end + 1;
                        continue;
                    }
                }
            }
        }
        let ch = rest.chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn replace_code_spans(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut i = 0usize;
    while i < input.len() {
        let rest = &input[i..];
        if let Some(after) = rest.strip_prefix('`') {
            if let Some(close_rel) = after.find('`') {
                out.push_str(&after[..close_rel]);
                i += close_rel + 2;
                continue;
            }
        }
        let ch = rest.chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn replace_marked(input: &str, markers: &[&str]) -> String {
    let mut out = String::with_capacity(input.len());
    let mut i = 0usize;
    while i < input.len() {
        let rest = &input[i..];
        let mut replaced = false;
        for marker in markers {
            if let Some(after) = rest.strip_prefix(marker) {
                if let Some(close_rel) = after.find(marker) {
                    out.push_str(&after[..close_rel]);
                    i += marker.len() + close_rel + marker.len();
                    replaced = true;
                    break;
                }
            }
        }
        if replaced {
            continue;
        }
        let ch = rest.chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn is_hr(line: &str) -> bool {
    let trimmed = line.as_bytes();
    if trimmed.len() < 3 {
        return false;
    }
    let first = trimmed[0];
    if first != b'-' && first != b'*' && first != b'_' {
        return false;
    }
    trimmed.iter().all(|&byte| byte == first)
}

fn strip_trailing_hashes(input: &str) -> String {
    let trimmed = input.trim_end_matches(|c: char| c.is_whitespace());
    let bytes = trimmed.as_bytes();
    let mut idx = bytes.len();
    while idx > 0 && bytes[idx - 1] == b'#' {
        idx -= 1;
    }
    if idx > 0 && idx < bytes.len() {
        let before = &trimmed[..idx];
        let before_trimmed = before.trim_end_matches(|c: char| c.is_whitespace());
        if before_trimmed.len() < before.len() {
            return before_trimmed.to_string();
        }
    }
    trimmed.to_string()
}

/// Convert a Markdown summary/excerpt into a clean single-line plain-text preview
/// in a single fast pass (no full-document `.replace()` allocations or 11-pass string churn).
pub fn strip_markdown_excerpt(raw: Option<&str>) -> String {
    let Some(raw) = raw else {
        return String::new();
    };
    if raw.is_empty() {
        return String::new();
    }
    for original in raw.split('\n') {
        let line = original.trim_end_matches('\r').trim();
        if line.is_empty() || line.starts_with("```") || is_hr(line) {
            continue;
        }
        let s = strip_task_marker(strip_list_prefix(strip_blockquote_prefix(
            strip_leading_heading(line),
        )));
        // Strip trailing ATX heading hashes (`### Title ###`) without allocating
        let s = {
            let t = s.trim_end();
            let stripped = t.trim_end_matches('#');
            if stripped.len() < t.len() && (stripped.is_empty() || stripped.ends_with([' ', '\t'])) {
                stripped.trim_end()
            } else {
                t
            }
        };
        // Single-pass inline markdown stripper + whitespace collapse
        let bytes = s.as_bytes();
        let mut out = String::with_capacity(s.len().min(200));
        let mut i = 0usize;
        let mut last_space = true;
        let push_ch = |out: &mut String, last_space: &mut bool, ch: char| {
            if ch.is_whitespace() {
                if !*last_space {
                    out.push(' ');
                    *last_space = true;
                }
            } else {
                out.push(ch);
                *last_space = false;
            }
        };
        while i < bytes.len() {
            // Image `![alt](url)` or link `[label](url)`
            if bytes[i] == b'!' && i + 1 < bytes.len() && bytes[i + 1] == b'[' {
                if let Some(close_br) = s[i + 2..].find(']') {
                    let after_br = i + 2 + close_br + 1;
                    if after_br < bytes.len() && bytes[after_br] == b'(' {
                        if let Some(close_p) = s[after_br + 1..].find(')') {
                            for ch in s[i + 2..i + 2 + close_br].chars() {
                                push_ch(&mut out, &mut last_space, ch);
                            }
                            i = after_br + 1 + close_p + 1;
                            continue;
                        }
                    }
                }
            } else if bytes[i] == b'[' {
                if let Some(close_br) = s[i + 1..].find(']') {
                    let after_br = i + 1 + close_br + 1;
                    if after_br < bytes.len() && bytes[after_br] == b'(' {
                        if let Some(close_p) = s[after_br + 1..].find(')') {
                            for ch in s[i + 1..i + 1 + close_br].chars() {
                                push_ch(&mut out, &mut last_space, ch);
                            }
                            i = after_br + 1 + close_p + 1;
                            continue;
                        }
                    }
                }
            }
            // Strip inline code backticks & emphasis/strikethrough delimiters (`**`, `__`, `~~`, `*`, `_`, `` ` ``)
            if matches!(bytes[i], b'`' | b'*' | b'~') {
                i += 1;
                continue;
            }
            if bytes[i] == b'_' {
                // Only strip `_` when used as emphasis boundary (not snake_case identifiers)
                let prev_alnum = i > 0 && bytes[i - 1].is_ascii_alphanumeric();
                let next_alnum = i + 1 < bytes.len() && bytes[i + 1].is_ascii_alphanumeric();
                if !(prev_alnum && next_alnum) {
                    i += 1;
                    continue;
                }
            }
            let ch = s[i..].chars().next().unwrap();
            push_ch(&mut out, &mut last_space, ch);
            i += ch.len_utf8();
        }
        let trimmed = out.trim_end();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    String::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_excerpt_cases() {
        assert_eq!(
            strip_markdown_excerpt(Some("## 研发动态\n- 第二行")),
            "研发动态"
        );
        assert_eq!(
            strip_markdown_excerpt(Some(
                "> **高危告警** 查看 [详情](https://example.com) `err`"
            )),
            "高危告警 查看 详情 err"
        );
        assert_eq!(
            strip_markdown_excerpt(Some("```sh\n# ignored heading\nactual line\n```")),
            "ignored heading"
        );
        assert_eq!(
            strip_markdown_excerpt(Some("---\n\n- [x] 已完成备份")),
            "已完成备份"
        );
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
                assert_eq!(items[0].label, "可用率");
                assert_eq!(items[0].value, "99.95%");
                assert_eq!(items[0].delta, "+0.02%");
                assert_eq!(items[0].status, VisualStatus::Ok);
                assert_eq!(items[1].status, VisualStatus::Warn);
            }
            other => panic!("unexpected {other:?}"),
        }
        match &segments[1] {
            MarkdownSegment::Chart(items) => {
                assert_eq!(items.len(), 2);
                assert_eq!(items[0].label, "CPU");
                assert_eq!(items[0].num, 72.0);
                assert_eq!(items[0].display, "72%");
                assert_eq!(items[0].max, Some(100.0));
                assert_eq!(items[0].status, VisualStatus::Warn);
                assert_eq!(items[1].status, VisualStatus::Neutral);
            }
            other => panic!("unexpected {other:?}"),
        }
        match &segments[2] {
            MarkdownSegment::Flow(flow) => {
                assert_eq!(
                    flow.nodes.iter().map(String::as_str).collect::<Vec<_>>(),
                    vec!["哨兵采集", "AI 研判", "自动归档"]
                );
                assert_eq!(
                    flow.edges.iter().map(String::as_str).collect::<Vec<_>>(),
                    vec!["发现变化", ""]
                );
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn json_visual_fences_parse_and_malformed_chart_falls_back() {
        let md = "```metrics\n[{\"label\":\"Disk\",\"value\":\"86%\",\"delta\":\"+2\",\"status\":\"critical\"}]\n```";
        let segments = split_markdown_segments(md);
        assert_eq!(segments.len(), 1);
        match &segments[0] {
            MarkdownSegment::Metrics(items) => {
                assert_eq!(items[0].label, "Disk");
                assert_eq!(items[0].status, VisualStatus::Crit);
            }
            other => panic!("unexpected {other:?}"),
        }

        let mixed = "# Report\n\n```rust\nfn main() { println!(\"hi\"); }\n```\n\n```chart\nCPU: 72% | crit\n```\n\nTail";
        let segments = split_markdown_segments(mixed);
        assert_eq!(segments.len(), 3);
        match &segments[0] {
            MarkdownSegment::Markdown(text) => {
                assert!(text.contains("# Report"));
                assert!(text.contains("```rust"));
                assert!(text.contains("fn main()"));
            }
            other => panic!("unexpected {other:?}"),
        }
        assert!(
            matches!(&segments[1], MarkdownSegment::Chart(items) if items[0].status == VisualStatus::Crit)
        );
        assert_eq!(segments[2], MarkdownSegment::Markdown("Tail".to_string()));

        let malformed = split_markdown_segments("```chart\nnot a number\n```");
        assert_eq!(malformed.len(), 1);
        match &malformed[0] {
            MarkdownSegment::Markdown(text) => assert!(text.contains("```chart")),
            other => panic!("unexpected {other:?}"),
        }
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
        let segments = split_markdown_segments(
            "```bars\n[{\"name\":\"cpu\",\"value\":\"72.5%\",\"unit\":\"%\",\"max\":100},{\"name\":\"bad\",\"value\":\"x\"}]\n```",
        );
        assert_eq!(segments.len(), 1);
        match &segments[0] {
            MarkdownSegment::Chart(items) => {
                assert_eq!(items.len(), 1);
                assert_eq!(items[0].label, "cpu");
                assert_eq!(items[0].num, 72.5);
                assert_eq!(items[0].display, "72.5%");
                assert_eq!(items[0].max, Some(100.0));
            }
            other => panic!("unexpected {other:?}"),
        }
        assert_eq!(js_parse_float_prefix("  -12.5ms"), Some(-12.5));
        assert_eq!(js_parse_float_prefix("abc"), None);
    }

    #[test]
    fn fullwidth_colon_wins_when_it_appears_before_ascii_colon() {
        let segments = split_markdown_segments("```metrics\n最后同步：14:30 | ok\n节点：10.0.0.1:8080\n```");
        assert_eq!(segments.len(), 1);
        match &segments[0] {
            MarkdownSegment::Metrics(items) => {
                assert_eq!(items.len(), 2);
                assert_eq!(items[0].label, "最后同步");
                assert_eq!(items[0].value, "14:30");
                assert_eq!(items[1].label, "节点");
                assert_eq!(items[1].value, "10.0.0.1:8080");
            }
            other => panic!("unexpected {other:?}"),
        }
    }
}
