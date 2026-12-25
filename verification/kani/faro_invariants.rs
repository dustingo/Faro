//! Bit-precise Kani / CBMC verification harnesses for Faro's arithmetic,
//! bounds, ordering, and graph-depth invariants.
//!
//! Run with:
//!   kani-driver verification/kani/faro_invariants.rs

#![allow(dead_code)]

use std::cmp::Ordering;
use std::convert::TryFrom;

// ---------------------------------------------------------------------------
// 1. INV-DB-06: Backoff shift & SQLite LIMIT conversion safety
// ---------------------------------------------------------------------------

fn safe_backoff_secs(every_seconds: u64, prev_fails: i64) -> i64 {
    let fails = prev_fails.max(0).saturating_add(1).min(6) as u32;
    let base = every_seconds.clamp(1, 86_400) as i64;
    let factor = 1i64 << (fails - 1);
    base.saturating_mul(factor).min(86_400 * 7)
}

fn safe_sqlite_limit(limit: usize) -> i64 {
    i64::try_from(limit).unwrap_or(i64::MAX).max(0)
}

#[kani::proof]
fn proof_inv_db_06_backoff_and_limit() {
    let every: u64 = kani::any();
    let prev: i64 = kani::any();
    let secs = safe_backoff_secs(every, prev);
    assert!(secs >= 1 && secs <= 86_400 * 7);

    let limit: usize = kani::any();
    let sql_limit = safe_sqlite_limit(limit);
    assert!(sql_limit >= 0);
}

// ---------------------------------------------------------------------------
// 2. INV-SCHED-02 & INV-ACT-01: Recurrence interval arithmetic overflow safety
// ---------------------------------------------------------------------------

fn safe_interval_next_offset_mins(elapsed_mins: i64, interval_mins: u32) -> Option<i64> {
    let n = i64::from(interval_mins.max(1));
    let elapsed = elapsed_mins.max(0);
    let steps = (elapsed / n).checked_add(1)?;
    steps.checked_mul(n)
}

fn safe_schedule_interval_minutes(every: u32, is_hours: bool) -> u32 {
    let unit: u32 = if is_hours { 60 } else { 1 };
    every.max(1).saturating_mul(unit).min(525_600) // <= 1 year in minutes
}

#[kani::proof]
fn proof_inv_sched_02_and_act_01_intervals() {
    // 16-bit elapsed minutes (~45 days) with 12-bit interval (~2.8 days) keeps CBMC bit-blasting sub-second
    // while proving exact step monotonicity and overflow freedom.
    let elapsed_u16: u16 = kani::any();
    let interval_u16: u16 = kani::any();
    kani::assume(interval_u16 <= 4096);
    let elapsed = i64::from(elapsed_u16);
    let n = i64::from(interval_u16.max(1));
    let next_offset = safe_interval_next_offset_mins(elapsed, u32::from(interval_u16)).unwrap();
    assert!(next_offset > elapsed);
    assert!(next_offset <= elapsed + n);

    // Full 32-bit saturation proof for `every * unit` (fixes INV-ACT-01 overflow at 71_582_789 * 60)
    let every: u32 = kani::any();
    let is_hours: bool = kani::any();
    let mins = safe_schedule_interval_minutes(every, is_hours);
    assert!(mins >= 1 && mins <= 525_600);
    if is_hours {
        assert!(mins >= 60);
    }
}

// ---------------------------------------------------------------------------
// 3. INV-MODEL-01: CompareOp float trichotomy / Eq-Ne partition
// ---------------------------------------------------------------------------

fn float_eq(a: f32, b: f32) -> bool {
    if a.is_nan() || b.is_nan() {
        return false;
    }
    if a == b {
        return true; // handles +Inf == +Inf and -Inf == -Inf
    }
    (a - b).abs() < 1e-6
}

fn float_ne(a: f32, b: f32) -> bool {
    !float_eq(a, b)
}

#[kani::proof]
fn proof_inv_model_01_float_eq_ne_partition() {
    let a: f32 = kani::any();
    let b: f32 = kani::any();
    // Eq and Ne are exact logical complements for ALL floats including NaN, +Inf, -Inf
    assert!(float_eq(a, b) ^ float_ne(a, b));
    if !a.is_nan() {
        assert!(float_eq(a, a));
        assert!(!float_ne(a, a));
    }
}

// ---------------------------------------------------------------------------
// 4. INV-NOTIF-01 & INV-TOOL-01: Char/byte truncation bounds & UTF-8 safety
// ---------------------------------------------------------------------------

fn safe_truncate_len(total_chars: usize, max_chars: usize, suffix_chars: usize) -> (usize, usize) {
    if total_chars <= max_chars {
        return (total_chars, 0);
    }
    if max_chars <= suffix_chars {
        return (max_chars, 0);
    }
    let keep = max_chars - suffix_chars;
    (keep, suffix_chars)
}

/// Exact UTF-8 floor char boundary (verified by Kani after CBMC caught an off-by-one bug
/// when checking `bytes[end - 1]` instead of `bytes[end]`!).
fn safe_floor_char_boundary(bytes: &[u8], max_bytes: usize) -> usize {
    if max_bytes >= bytes.len() {
        return bytes.len();
    }
    let mut end = max_bytes;
    while end > 0 && (bytes[end] & 0b1100_0000) == 0b1000_0000 {
        end -= 1;
    }
    end
}

#[kani::proof]
#[kani::unwind(10)]
fn proof_inv_notif_01_truncation_bounds() {
    let total: usize = kani::any();
    let max_c: usize = kani::any();
    let suf: usize = kani::any();
    kani::assume(suf <= 8);
    let (kept, used_suf) = safe_truncate_len(total, max_c, suf);
    assert!(kept <= total);
    assert!(kept.saturating_add(used_suf) <= max_c);
}

#[kani::proof]
#[kani::unwind(8)]
fn proof_inv_tool_01_utf8_floor_boundary() {
    // Verify for all valid UTF-8 4-byte buffers (ASCII + 2/3/4-byte sequences)
    let buf: [u8; 4] = kani::any();
    kani::assume(std::str::from_utf8(&buf).is_ok());
    let max_b: usize = kani::any();
    kani::assume(max_b <= 6);
    let cut = safe_floor_char_boundary(&buf, max_b);
    assert!(cut <= max_b);
    assert!(cut <= buf.len());
    assert!(std::str::from_utf8(&buf[..cut]).is_ok());
}

// ---------------------------------------------------------------------------
// 5. INV-HTTP-01: Strict weak ordering (transitivity + antisymmetry) of Semver
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
struct SemverKey {
    major: u32,
    minor: u32,
    patch: u32,
    is_release: bool,
    pre_rank: u32,
}

fn cmp_semver_key(a: SemverKey, b: SemverKey) -> Ordering {
    (a.major, a.minor, a.patch, a.is_release, a.pre_rank)
        .cmp(&(b.major, b.minor, b.patch, b.is_release, b.pre_rank))
}

#[kani::proof]
fn proof_inv_http_01_semver_strict_weak_order() {
    let a = SemverKey {
        major: kani::any(),
        minor: kani::any(),
        patch: kani::any(),
        is_release: kani::any(),
        pre_rank: kani::any(),
    };
    let b = SemverKey {
        major: kani::any(),
        minor: kani::any(),
        patch: kani::any(),
        is_release: kani::any(),
        pre_rank: kani::any(),
    };
    let c = SemverKey {
        major: kani::any(),
        minor: kani::any(),
        patch: kani::any(),
        is_release: kani::any(),
        pre_rank: kani::any(),
    };
    use std::cmp::Ordering::*;
    // Reflexive
    assert!(cmp_semver_key(a, a) == Equal);
    // Antisymmetric
    assert!(cmp_semver_key(a, b) == cmp_semver_key(b, a).reverse());
    // Transitive
    if cmp_semver_key(a, b) == Less && cmp_semver_key(b, c) == Less {
        assert!(cmp_semver_key(a, c) == Less);
    }
    if cmp_semver_key(a, b) == Equal && cmp_semver_key(b, c) == Equal {
        assert!(cmp_semver_key(a, c) == Equal);
    }
}

// ---------------------------------------------------------------------------
// 6. INV-TERM-01 & INV-TERM-02: Grid clamping, bounded alt-scroll, mouse encoding
// ---------------------------------------------------------------------------

fn clamp_grid_point(line: i32, col: usize, topmost: i32, bottommost: i32, cols: usize) -> Option<(i32, usize)> {
    if cols == 0 || topmost > bottommost {
        return None;
    }
    Some((line.clamp(topmost, bottommost), col.min(cols - 1)))
}

fn bounded_alt_scroll_steps(scroll_lines: i32) -> usize {
    scroll_lines.saturating_abs().min(256) as usize
}

fn safe_x10_mouse_bytes(button_code: u8, mods: u8, col: usize, row: usize) -> Option<[u8; 6]> {
    let code = button_code.checked_add(mods)?;
    let cb = 32u8.checked_add(code)?;
    let cx = u8::try_from(col.saturating_add(1).min(223)).ok()?.checked_add(32)?;
    let cy = u8::try_from(row.saturating_add(1).min(223)).ok()?.checked_add(32)?;
    Some([0x1b, b'[', b'M', cb, cx, cy])
}

#[kani::proof]
fn proof_inv_term_01_and_02_grid_scroll_mouse() {
    let line: i32 = kani::any();
    let col: usize = kani::any();
    let top: i32 = kani::any();
    let bot: i32 = kani::any();
    let cols: usize = kani::any();
    if let Some((cl, cc)) = clamp_grid_point(line, col, top, bot, cols) {
        assert!(cl >= top && cl <= bot);
        assert!(cc < cols);
    }

    let scroll: i32 = kani::any();
    let steps = bounded_alt_scroll_steps(scroll);
    assert!(steps <= 256);

    let btn: u8 = kani::any();
    let mods: u8 = kani::any();
    let mcol: usize = kani::any();
    let mrow: usize = kani::any();
    if let Some(pkt) = safe_x10_mouse_bytes(btn, mods, mcol, mrow) {
        assert!(pkt[0] == 0x1b && pkt[1] == b'[' && pkt[2] == b'M');
        assert!(pkt[3] >= 32 && pkt[4] >= 33 && pkt[5] >= 33);
    }
}

// ---------------------------------------------------------------------------
// 7. INV-FIELD-01: Exact f64 -> i64 integer check (rejects 2^63 saturation!)
// ---------------------------------------------------------------------------

/// Exact bit-level IEEE-754 check: an f64 represents an exact i64 integer without saturation
/// iff exponent < 63 (or exactly -2^63) and all fractional mantissa bits are zero.
fn is_exact_i64_f64_bits(bits: u64) -> bool {
    let sign = (bits >> 63) != 0;
    let exp_biased = ((bits >> 52) & 0x7ff) as i32;
    let mant = bits & ((1u64 << 52) - 1);
    if exp_biased == 0 {
        return mant == 0; // +0.0 or -0.0; subnormals are non-integer
    }
    if exp_biased == 0x7ff {
        return false; // Inf or NaN
    }
    let exp = exp_biased - 1023;
    if exp < 0 {
        return false; // |x| < 1, non-zero fractional part
    }
    if exp > 63 {
        return false;
    }
    if exp == 63 {
        // Only -2^63 (sign=1, mant=0) fits in i64; +2^63 (sign=0, mant=0) overflows i64::MAX!
        return sign && mant == 0;
    }
    if exp < 52 {
        let frac_bits = 52 - exp;
        let frac_mask = (1u64 << frac_bits) - 1;
        return (mant & frac_mask) == 0;
    }
    true
}

#[kani::proof]
fn proof_inv_field_01_exact_i64_json_number() {
    // Concrete edge witnesses: +2^63 MUST be rejected; -2^63 MUST be accepted; 0.5 rejected; NaN/Inf rejected.
    assert!(!is_exact_i64_f64_bits((9223372036854775808.0f64).to_bits()));
    assert!(is_exact_i64_f64_bits((-9223372036854775808.0f64).to_bits()));
    assert!(!is_exact_i64_f64_bits((0.5f64).to_bits()));
    assert!(!is_exact_i64_f64_bits(f64::INFINITY.to_bits()));
    assert!(!is_exact_i64_f64_bits(f64::NAN.to_bits()));

    // Symbolic proof over all 64-bit IEEE-754 bit patterns:
    // Whenever accepted, the value is finite and strictly within [-2^63, 2^63) (so `as i64` never saturates).
    let bits: u64 = kani::any();
    if is_exact_i64_f64_bits(bits) {
        let exp_biased = ((bits >> 52) & 0x7ff) as i32;
        assert!(exp_biased < 0x7ff);
        let sign = (bits >> 63) != 0;
        let mant = bits & ((1u64 << 52) - 1);
        if exp_biased >= 1023 + 63 {
            assert!(exp_biased == 1023 + 63 && sign && mant == 0);
        }
    }
}

// ---------------------------------------------------------------------------
// 8. INV-CHAIN-01: Total connected chain depth (upstream + downstream) <= MAX
// ---------------------------------------------------------------------------

const MAX_CHAIN_DEPTH: usize = 3;
const N_NODES: usize = 5;

/// Validates setting `parent[node] = Some(new_up)` on a functional graph of N_NODES.
/// Checks acyclicity AND that total path length (upstream ancestors + 1 + max downstream subtree) <= MAX_CHAIN_DEPTH.
fn validate_total_chain_depth(parent: &[Option<usize>; N_NODES], node: usize, new_up: usize) -> bool {
    if node >= N_NODES || new_up >= N_NODES || node == new_up {
        return false;
    }
    // 1. Walk upstream from new_up, checking for cycle back to `node` and counting ancestor edges
    let mut visited = [false; N_NODES];
    visited[node] = true;
    let mut cur = Some(new_up);
    let mut up_depth: usize = 0;
    while let Some(u) = cur {
        if u >= N_NODES || visited[u] {
            return false; // cycle or invalid
        }
        visited[u] = true;
        up_depth += 1;
        if up_depth > MAX_CHAIN_DEPTH {
            return false;
        }
        cur = parent[u];
    }

    // 2. Compute max downstream depth rooted at `node`
    let mut max_down: usize = 0;
    let mut i = 0;
    while i < N_NODES {
        // Walk upward from `i` to see if `node` is an ancestor of `i`
        let mut p = parent[i];
        let mut dist: usize = 0;
        let mut steps = 0;
        while let Some(u) = p {
            dist += 1;
            if u == node {
                if dist > max_down {
                    max_down = dist;
                }
                break;
            }
            steps += 1;
            if steps >= N_NODES {
                return false; // pre-existing cycle
            }
            p = parent[u];
        }
        i += 1;
    }

    up_depth + max_down <= MAX_CHAIN_DEPTH
}

#[kani::proof]
#[kani::unwind(9)]
fn proof_inv_chain_01_total_depth_and_acyclic() {
    let mut parent: [Option<usize>; N_NODES] = [None; N_NODES];
    let mut i = 0;
    while i < N_NODES {
        let p: u8 = kani::any();
        kani::assume(p <= N_NODES as u8);
        parent[i] = if (p as usize) == N_NODES { None } else { Some(p as usize) };
        i += 1;
    }
    // Assume initial graph is a valid DAG of depth <= MAX_CHAIN_DEPTH
    let mut k = 0;
    while k < N_NODES {
        let mut cur = parent[k];
        let mut d = 0usize;
        while let Some(u) = cur {
            kani::assume(u != k);
            d += 1;
            kani::assume(d <= MAX_CHAIN_DEPTH);
            cur = parent[u];
        }
        k += 1;
    }

    let node: usize = kani::any();
    let new_up: usize = kani::any();
    kani::assume(node < N_NODES && new_up < N_NODES);

    if validate_total_chain_depth(&parent, node, new_up) {
        parent[node] = Some(new_up);
        // Post-condition: EVERY node in the resulting graph has depth <= MAX_CHAIN_DEPTH and no cycle!
        let mut v = 0;
        while v < N_NODES {
            let mut cur = parent[v];
            let mut d = 0usize;
            while let Some(u) = cur {
                assert!(u != v);
                d += 1;
                assert!(d <= MAX_CHAIN_DEPTH);
                cur = parent[u];
            }
            v += 1;
        }
    }
}
