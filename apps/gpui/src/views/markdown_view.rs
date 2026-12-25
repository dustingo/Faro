use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, LazyLock, Mutex};

use gpui::prelude::*;
use gpui::{
    div, px, relative, AnyElement, Context, ElementId, FontWeight, Hsla, IntoElement, ParentElement,
    SharedString, Styled,
};
use gpui_component::chart::BarChart;
use gpui_component::text::TextView;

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

fn render_metrics(pal: &Palette, items: &[MetricItem]) -> AnyElement {
    let mut grid = div().flex().flex_wrap().gap(px(10.)).my(px(12.));
    for item in items {
        let border = status_color(pal, item.status, pal.hairline);
        let mut card = ui::vstack(4.).flex_1().min_w(px(145.)).p(px(10.)).rounded(px(9.))
            .border_1().border_color(border).bg(pal.well_bg)
            .child(div().text_size(px(11.)).text_color(pal.ink_muted).child(item.label.clone()))
            .child(div().text_size(px(18.)).font_weight(FontWeight::SEMIBOLD).text_color(pal.ink).child(item.value.clone()));
        if !item.delta.is_empty() {
            card = card.child(div().text_size(px(11.)).text_color(status_color(pal, item.status, pal.ink_secondary)).child(item.delta.clone()));
        }
        grid = grid.child(card);
    }
    grid.into_any_element()
}

fn render_chart(pal: &Palette, id: ElementId, items: &[BarItem]) -> AnyElement {
    let p = *pal;
    if (2..=8).contains(&items.len()) && items.iter().all(|i| i.label.chars().count() <= 14) {
        return div().my(px(12.)).p(px(12.)).rounded(px(9.)).border_1().border_color(pal.hairline)
            .bg(pal.well_bg).w_full().h(px(184.))
            .child(BarChart::new(items.to_vec()).id(id).band(|i| i.label.clone()).value(|i| i.num)
                .fill(move |i, _, _, _| -> Hsla { status_color(&p, i.status, p.sky).into() })
                .label(|i| i.display.clone()).grid(true).grid_dashed(true).interactive(true))
            .into_any_element();
    }
    let global_max = items.iter().map(|i| i.num).fold(1.0_f64, f64::max).max(1.0);
    let mut chart = ui::vstack(9.).my(px(12.)).p(px(12.)).rounded(px(9.)).border_1().border_color(pal.hairline).bg(pal.well_bg);
    for item in items {
        let pct = ((item.num / item.max.unwrap_or(global_max).max(1e-9)) * 100.0).round().clamp(2.0, 100.0) as f32;
        chart = chart.child(ui::vstack(4.)
            .child(div().flex().justify_between().text_size(px(13.)).text_color(pal.ink_secondary).child(item.label.clone()).child(item.display.clone()))
            .child(div().h(px(7.)).w_full().rounded(px(4.)).bg(pal.hairline).overflow_hidden()
                .child(div().h_full().w(relative(pct / 100.0)).rounded(px(4.)).bg(status_color(pal, item.status, pal.sky)))));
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

pub fn markdown_view(app: &AppState, source: &str, scope: &str, _cx: &mut Context<AppState>) -> AnyElement {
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
            MarkdownSegment::Metrics(items) => render_metrics(&pal, items),
            MarkdownSegment::Chart(items) => render_chart(&pal, ElementId::Name(SharedString::from(format!("md-chart-{scope}-{idx}"))), items),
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
}
