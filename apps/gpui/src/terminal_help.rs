// Match messages across PTY chunks without logging or persisting the transcript.

fn strip_ansi_csi(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == 0x1b && i + 1 < bytes.len() && bytes[i + 1] == b'[' {
            let mut j = i + 2;
            while j < bytes.len() && (0x30..=0x3f).contains(&bytes[j]) {
                j += 1;
            }
            while j < bytes.len() && (0x20..=0x2f).contains(&bytes[j]) {
                j += 1;
            }
            if j < bytes.len() && (0x40..=0x7e).contains(&bytes[j]) {
                i = j + 1;
                continue;
            }
        }
        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn tail_chars(input: &str, max_chars: usize) -> String {
    let chars: Vec<char> = input.chars().collect();
    if chars.len() <= max_chars {
        input.to_string()
    } else {
        chars[chars.len() - max_chars..].iter().collect()
    }
}

pub fn terminal_hint_detector() -> impl FnMut(&str) -> String {
    let mut tail = String::new();
    let mut shown = false;
    move |chunk: &str| -> String {
        if shown {
            return String::new();
        }
        let stripped = strip_ansi_csi(&format!("{tail}{chunk}"));
        tail = tail_chars(&stripped, 2048).to_lowercase();
        let checks: [(&[&str], &str); 4] = [
            (
                &[
                    "model is not supported when using",
                    "model_not_found",
                    "unknown model",
                    "model is not available for",
                ],
                "当前账号不支持所选模型。请从上方选择可用模型，然后在终端重新提问。",
            ),
            (
                &[
                    "not logged in",
                    "please set an auth method",
                    "authentication required",
                ],
                "请先在系统终端登录这个 CLI，再点「重新启动」。",
            ),
            (
                &["no credits remaining", "insufficient_quota"],
                "账户额度不足。请检查余额，或在上方选择有额度的模型。",
            ),
            (
                &["your ip address is not allowed"],
                "服务拒绝了当前网络地址。请联系服务管理员确认允许的访问范围。",
            ),
        ];
        for (patterns, hint) in checks {
            if patterns.iter().any(|pattern| tail.contains(*pattern)) {
                shown = true;
                tail.clear();
                return hint.to_string();
            }
        }
        String::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_rejection_split_over_pty_writes_produces_single_recovery_hint() {
        let mut detect = terminal_hint_detector();
        assert_eq!(detect("The 'example' model is not supp"), "");
        assert!(detect("orted when using Codex").contains("选择可用模型"));
        assert_eq!(detect("not logged in"), "");
    }

    #[test]
    fn fresh_sessions_do_not_retain_auth_errors_or_leak_details_in_hints() {
        let mut auth = terminal_hint_detector();
        assert!(auth("Please set an Auth method").contains("登录"));
        let mut credits = terminal_hint_detector();
        assert!(credits("no credits remaining").contains("额度"));
        let mut ip = terminal_hint_detector();
        assert!(!ip("Your IP address is not allowed test-private").contains("test-private"));
        let mut hello = terminal_hint_detector();
        assert_eq!(hello("Hello from Faro"), "");
    }

    #[test]
    fn strips_ansi_sequences_before_matching_and_keeps_tail_bounded() {
        let mut detect = terminal_hint_detector();
        let chunk = format!("{}not logged in", "\x1b[31m");
        assert!(detect(&chunk).contains("登录"));
        let mut fresh = terminal_hint_detector();
        let long = format!("{}unknown model", "x".repeat(5000));
        assert!(fresh(&long).contains("选择可用模型"));
    }
}
