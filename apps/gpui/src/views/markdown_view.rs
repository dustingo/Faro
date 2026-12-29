use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, LazyLock, Mutex};

use gpui::prelude::*;
use gpui::{
    div, px, relative, AnyElement, Context, ElementId, FontWeight, Hsla, InteractiveElement,
    IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled,
};
use gpui_component::chart::BarChart;
use gpui_component::text::TextView;

use crate::i18n::{t_en, UiLanguage};
use crate::markdown::{split_markdown_segments, BarItem, FlowItem, MarkdownSegment, MetricItem, VisualStatus};
use crate::state::AppState;
use crate::theme::{self, Palette};
use crate::ui;

fn status_color(pal: &Palette, s: VisualStatus, neutral: gpui::Rgba) -> gpui::Rgba {
    match s {
        VisualStatus::Ok => pal.ok, VisualStatus::Warn => pal.amber,
        VisualStatus::Crit => pal.crit, VisualStatus::Sky => pal.sky, VisualStatus::Neutral => neutral,
    }
}

pub fn format_metric_quote(lang: UiLanguage, label: &str, value: &str, delta: &str) -> String {
    let d = delta.trim();
    if lang == UiLanguage::En {
        if d.is_empty() { format!("Regarding metric \"{label}\" = {value}: ") }
        else { format!("Regarding metric \"{label}\" = {value} ({d}): ") }
    } else if d.is_empty() {
        format!("针对指标「{label}」当前值 {value}：")
    } else {
        format!("针对指标「{label}」当前值 {value}（{d}）：")
    }
}

pub fn chart_share_pct(num: f64, total: f64) -> f64 {
    if total <= 1e-9 || num <= 0.0 { 0.0 } else { ((num / total) * 100.0).clamp(0.0, 100.0) }
}

pub fn format_chart_quote(lang: UiLanguage, label: &str, display: &str, share_pct: f64) -> String {
    if lang == UiLanguage::En {
        format!("Regarding chart item \"{label}\" = {display} ({share_pct:.1}%): ")
    } else {
        format!("针对图表项「{label}」数值 {display}（占比 {share_pct:.1}%）：")
    }
}

fn render_metrics(app: &AppState, pal: &Palette, scope: &str, items: &[MetricItem], cx: &mut Context<AppState>) -> AnyElement {
    let lang = app.language;
    let mut grid = div().flex().flex_wrap().gap(px(10.)).my(px(12.));
    for (idx, item) in items.iter().enumerate() {
        let border = status_color(pal, item.status, pal.hairline);
        let quote = format_metric_quote(lang, &item.label, &item.value, &item.delta);
        let hover_bg = pal.hover_bg;
        let card = ui::vstack(4.).id(SharedString::from(format!("md-metric-{scope}-{idx}")))
            .flex_1().min_w(px(145.)).p(px(10.)).rounded(px(9.))
            .border_1().border_color(border).bg(pal.well_bg).cursor_pointer()
            .hover(move |s| s.bg(hover_bg))
            .child(ui::row_between(6.)
                .child(div().text_size(px(11.)).text_color(pal.ink_muted).child(item.label.clone()))
                .child(crate::icons::icon("spark", 11., pal.ink_muted)))
            .child(div().text_size(px(18.)).font_weight(FontWeight::SEMIBOLD).text_color(pal.ink).child(item.value.clone()))
            .when(!item.delta.is_empty(), |el| {
                el.child(div().text_size(px(11.)).text_color(status_color(pal, item.status, pal.ink_secondary)).child(item.delta.clone()))
            })
            .on_click(cx.listener(move |this, _, window, cx| {
                this.quote_into_follow_up(quote.clone(), window, cx);
            }));
        grid = grid.child(ui::with_tooltip(card, t_en(lang, "点击引用到追问框", "Click to quote into follow-up")));
    }
    grid.into_any_element()
}

fn render_chart(app: &AppState, pal: &Palette, scope_key: String, items: &[BarItem], cx: &mut Context<AppState>) -> AnyElement {
    let (p, lang) = (*pal, app.language);
    let table_mode = app.chart_table_modes.contains(&scope_key);
    let total: f64 = items.iter().map(|i| i.num.max(0.0)).sum();
    let toggle_key = scope_key.clone();
    let header = ui::row_between(8.).mb(px(8.))
        .child(div().text_size(px(11.)).text_color(pal.ink_muted).child(t_en(lang, "点击数据项可引用追问", "Click an item to quote")))
        .child(ui::button(
            SharedString::from(format!("md-chart-toggle-{scope_key}")),
            if table_mode { t_en(lang, "图表", "Chart") } else { t_en(lang, "表格", "Table") },
            pal, ui::BtnKind::Ghost, false,
        ).h(px(24.)).px(px(8.)).text_size(px(11.5))
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.chart_table_modes.remove(&toggle_key) {
                    this.chart_table_modes.insert(toggle_key.clone());
                }
                cx.notify();
            })));

    if table_mode {
        let mut table = ui::vstack(0.).w_full().rounded(px(7.)).border_1().border_color(pal.hairline).overflow_hidden()
            .child(div().flex().bg(pal.canvas_bg).border_b_1().border_color(pal.hairline)
                .text_size(px(11.5)).font_weight(FontWeight::SEMIBOLD).text_color(pal.ink_secondary)
                .child(div().flex_grow(2.).flex_basis(px(0.)).px(px(10.)).py(px(6.)).child(t_en(lang, "项目", "Item")))
                .child(div().flex_1().flex_basis(px(0.)).px(px(10.)).py(px(6.)).text_right().child(t_en(lang, "数值", "Value")))
                .child(div().flex_1().flex_basis(px(0.)).px(px(10.)).py(px(6.)).text_right().child(t_en(lang, "占比", "Share"))));
        for (i, item) in items.iter().enumerate() {
            let pct = chart_share_pct(item.num, total);
            let quote = format_chart_quote(lang, &item.label, &item.display, pct);
            let hover_bg = pal.hover_bg;
            table = table.child(
                div().id(SharedString::from(format!("md-chart-row-{scope_key}-{i}")))
                    .flex().border_b_1().border_color(pal.hairline).cursor_pointer()
                    .hover(move |s| s.bg(hover_bg)).text_size(px(12.5)).text_color(pal.ink)
                    .child(div().flex_grow(2.).flex_basis(px(0.)).px(px(10.)).py(px(6.)).truncate().child(item.label.clone()))
                    .child(div().flex_1().flex_basis(px(0.)).px(px(10.)).py(px(6.)).text_right().font_family(theme::mono_font()).child(item.display.clone()))
                    .child(div().flex_1().flex_basis(px(0.)).px(px(10.)).py(px(6.)).text_right().text_color(pal.ink_secondary).child(format!("{pct:.1}%")))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.quote_into_follow_up(quote.clone(), window, cx);
                    })),
            );
        }
        return ui::vstack(0.).my(px(12.)).p(px(12.)).rounded(px(9.)).border_1().border_color(pal.hairline)
            .bg(pal.well_bg).w_full().child(header).child(table).into_any_element();
    }

    if (2..=8).contains(&items.len()) && items.iter().all(|i| i.label.chars().count() <= 14) {
        let mut chips = div().flex().flex_wrap().gap(px(6.)).mt(px(8.));
        for (i, item) in items.iter().enumerate() {
            let pct = chart_share_pct(item.num, total);
            let quote = format_chart_quote(lang, &item.label, &item.display, pct);
            let dot = status_color(pal, item.status, pal.sky);
            let hover_bg = pal.hover_bg;
            chips = chips.child(
                ui::hstack(5.).id(SharedString::from(format!("md-chart-chip-{scope_key}-{i}")))
                    .px(px(8.)).py(px(3.)).rounded(px(6.)).border_1().border_color(pal.hairline)
                    .bg(pal.canvas_bg).cursor_pointer().hover(move |s| s.bg(hover_bg))
                    .text_size(px(11.5)).text_color(pal.ink_secondary)
                    .child(ui::status_dot(6., dot))
                    .child(format!("{}: {}", item.label, item.display))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.quote_into_follow_up(quote.clone(), window, cx);
                    })),
            );
        }
        return ui::vstack(0.).my(px(12.)).p(px(12.)).rounded(px(9.)).border_1().border_color(pal.hairline)
            .bg(pal.well_bg).w_full().child(header)
            .child(div().w_full().h(px(164.)).child(
                BarChart::new(items.to_vec()).id(ElementId::Name(SharedString::from(format!("md-chart-{scope_key}"))))
                    .band(|i| i.label.clone()).value(|i| i.num)
                    .fill(move |i, _, _, _| -> Hsla { status_color(&p, i.status, p.sky).into() })
                    .label(|i| i.display.clone()).grid(true).grid_dashed(true).interactive(true),
            ))
            .child(chips)
            .into_any_element();
    }

    let global_max = items.iter().map(|i| i.num).fold(1.0_f64, f64::max).max(1.0);
    let mut chart = ui::vstack(6.).my(px(12.)).p(px(12.)).rounded(px(9.)).border_1().border_color(pal.hairline).bg(pal.well_bg).child(header);
    for (i, item) in items.iter().enumerate() {
        let pct_bar = ((item.num / item.max.unwrap_or(global_max).max(1e-9)) * 100.0).round().clamp(2.0, 100.0) as f32;
        let pct = chart_share_pct(item.num, total);
        let quote = format_chart_quote(lang, &item.label, &item.display, pct);
        let hover_bg = pal.hover_bg;
        chart = chart.child(
            ui::vstack(4.).id(SharedString::from(format!("md-chart-bar-{scope_key}-{i}")))
                .px(px(6.)).py(px(4.)).mx(px(-6.)).rounded(px(6.)).cursor_pointer().hover(move |s| s.bg(hover_bg))
                .child(div().flex().justify_between().text_size(px(13.)).text_color(pal.ink_secondary).child(item.label.clone()).child(item.display.clone()))
                .child(div().h(px(7.)).w_full().rounded(px(4.)).bg(pal.hairline).overflow_hidden()
                    .child(div().h_full().w(relative(pct_bar / 100.0)).rounded(px(4.)).bg(status_color(pal, item.status, pal.sky))))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.quote_into_follow_up(quote.clone(), window, cx);
                })),
        );
    }
    chart.into_any_element()
}

fn render_flow(pal: &Palette, flow: &FlowItem) -> AnyElement {
    let mut row = div().flex().flex_wrap().items_center().gap(px(6.)).my(px(12.));
    for (idx, node) in flow.nodes.iter().enumerate() {
        if idx > 0 {
            let edge = flow.edges.get(idx - 1).map(String::as_str).unwrap_or("");
            row = row.child(ui::hstack(4.).text_color(pal.ink_muted)
                .when(!edge.is_empty(), |el| el.child(div().text_size(px(11.)).text_color(pal.ink_muted).child(edge.to_string())))
                .child(crate::icons::icon("chevronRight", 14., pal.ink_muted)));
        }
        row = row.child(div().px(px(10.)).py(px(6.)).rounded(px(8.)).border_1().border_color(pal.hairline)
            .bg(pal.pill_bg).text_size(px(13.)).text_color(pal.ink).child(node.clone()));
    }
    row.into_any_element()
}

type CachedSegments = (u64, usize, Arc<Vec<MarkdownSegment>>);
static SEGMENT_CACHE: LazyLock<Mutex<Vec<CachedSegments>>> = LazyLock::new(|| Mutex::new(Vec::new()));

fn cached_markdown_segments(source: &str) -> Arc<Vec<MarkdownSegment>> {
    let mut h = DefaultHasher::new();
    source.hash(&mut h);
    let (hash, len) = (h.finish(), source.len());
    if let Some((_, _, segs)) = SEGMENT_CACHE.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|(x, l, _)| *x == hash && *l == len) {
        return segs.clone();
    }
    let segs = Arc::new(split_markdown_segments(source));
    let mut cache = SEGMENT_CACHE.lock().unwrap_or_else(|e| e.into_inner());
    cache.retain(|(x, l, _)| !(*x == hash && *l == len));
    cache.insert(0, (hash, len, segs.clone()));
    cache.truncate(8);
    segs
}

pub fn markdown_view(app: &AppState, source: &str, scope: &str, cx: &mut Context<AppState>) -> AnyElement {
    let (pal, segments) = (*theme::palette(app.theme), cached_markdown_segments(source));
    if segments.is_empty() { return div().into_any_element(); }
    let mut container = ui::vstack(0.).w_full();
    for (idx, seg) in segments.iter().enumerate() {
        let el = match seg {
            MarkdownSegment::Markdown(text) => {
                let trimmed = text.trim();
                if trimmed.is_empty() { continue; }
                let id = ElementId::Name(SharedString::from(format!("md-{scope}-{idx}")));
                div().w_full().text_size(px(14.)).line_height(relative(1.7)).text_color(pal.ink)
                    .child(TextView::markdown(id, SharedString::from(trimmed.to_string())).selectable(true)
                        .on_link_click(|url, _, _, cx| {
                            if crate::terminal::is_safe_hyperlink_url(url.as_ref()) { cx.open_url(url.as_ref()); }
                        }).w_full()).into_any_element()
            }
            MarkdownSegment::Metrics(items) => render_metrics(app, &pal, &format!("{scope}-{idx}"), items, cx),
            MarkdownSegment::Chart(items) => render_chart(app, &pal, format!("{scope}-{idx}"), items, cx),
            MarkdownSegment::Flow(flow) => render_flow(&pal, flow),
        };
        container = container.child(el);
    }
    container.into_any_element()
}

pub fn wrap_markdown_code_fence(text: &str) -> String {
    let (mut max_run, mut cur) = (0usize, 0usize);
    for ch in text.chars() {
        cur = if ch == '`' { cur + 1 } else { 0 };
        max_run = max_run.max(cur);
    }
    let fence: String = std::iter::repeat_n('`', max_run.max(2) + 1).collect();
    format!("{fence}text\n{}\n{fence}", text.trim_end_matches('\n'))
}

pub fn render_plain_pre(id: impl Into<ElementId>, text: &str, pal: &Palette) -> AnyElement {
    div().w_full().text_size(px(13.)).line_height(px(20.)).font_family(theme::mono_font()).text_color(pal.ink)
        .child(TextView::markdown(id, SharedString::from(wrap_markdown_code_fence(text))).selectable(true).w_full())
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrap_markdown_code_fence_escapes_inner_backticks() {
        let simple = wrap_markdown_code_fence("hello\nworld\n");
        assert!(simple.starts_with("```text\n") && simple.ends_with("\n```") && simple.contains("hello\nworld"));
        let nested = wrap_markdown_code_fence("outer\n```\ninner\n```\nend");
        assert!(nested.starts_with("````text\n") && nested.ends_with("\n````"));
    }

    #[test]
    fn cached_segments_reuses_parsed_segments() {
        let source = "```metrics\nCPU: 72%\n```";
        let (first, second) = (cached_markdown_segments(source), cached_markdown_segments(source));
        assert!(Arc::ptr_eq(&first, &second));
        assert!(matches!(first.as_slice(), [MarkdownSegment::Metrics(_)]));
    }

    #[test]
    fn quote_formatters_and_chart_share_handle_edge_cases() {
        assert_eq!(format_metric_quote(UiLanguage::Zh, "CPU", "72%", "+5%"), "针对指标「CPU」当前值 72%（+5%）：");
        assert_eq!(format_metric_quote(UiLanguage::Zh, "Disk", "40G", ""), "针对指标「Disk」当前值 40G：");
        assert_eq!(format_metric_quote(UiLanguage::En, "Latency", "120ms", "+20ms"), "Regarding metric \"Latency\" = 120ms (+20ms): ");
        assert_eq!(format_metric_quote(UiLanguage::En, "Latency", "120ms", " "), "Regarding metric \"Latency\" = 120ms: ");
        assert!((chart_share_pct(25.0, 100.0) - 25.0).abs() < 1e-6);
        assert_eq!(chart_share_pct(10.0, 0.0), 0.0);
        assert_eq!(chart_share_pct(-5.0, 100.0), 0.0);
        assert_eq!(format_chart_quote(UiLanguage::Zh, "target", "26G", 50.0), "针对图表项「target」数值 26G（占比 50.0%）：");
        assert_eq!(format_chart_quote(UiLanguage::En, "target", "26G", 50.0), "Regarding chart item \"target\" = 26G (50.0%): ");
    }
}
