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

use crate::markdown::{split_markdown_segments, BarItem, FlowItem, MarkdownSegment, MetricItem, VisualStatus,};
use crate::state::AppState;
use crate::theme::{self, Palette};

fn status_color(pal: &Palette, status: VisualStatus) -> gpui::Rgba {
    match status {
        VisualStatus::Ok => pal.ok,
        VisualStatus::Warn => pal.amber,
        VisualStatus::Crit => pal.crit,
        VisualStatus::Sky => pal.sky,
        VisualStatus::Neutral => pal.hairline,
    }
}

fn status_text_color(pal: &Palette, status: VisualStatus) -> gpui::Rgba {
    match status {
        VisualStatus::Ok => pal.ok,
        VisualStatus::Warn => pal.amber,
        VisualStatus::Crit => pal.crit,
        VisualStatus::Sky => pal.sky,
        VisualStatus::Neutral => pal.ink_secondary,
    }
}

fn render_metrics(pal: &Palette, items: &[MetricItem]) -> AnyElement {
    let mut grid = div().flex().flex_wrap().gap(px(10.)).my(px(12.));
    for item in items {
        let border = match item.status {
            VisualStatus::Neutral => pal.hairline,
            other => status_color(pal, other),
        };
        let mut card = div()
            .flex_1()
            .min_w(px(145.))
            .p(px(10.))
            .rounded(px(9.))
            .border_1()
            .border_color(border)
            .bg(pal.well_bg)
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(
                div()
                    .text_size(px(11.))
                    .text_color(pal.ink_muted)
                    .child(item.label.clone()),
            )
            .child(
                div()
                    .text_size(px(18.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(pal.ink)
                    .child(item.value.clone()),
            );
        if !item.delta.is_empty() {
            card = card.child(
                div()
                    .text_size(px(11.))
                    .text_color(status_text_color(pal, item.status))
                    .child(item.delta.clone()),
            );
        }
        grid = grid.child(card);
    }
    grid.into_any_element()
}

fn render_chart(pal: &Palette, id: ElementId, items: &[BarItem]) -> AnyElement {
    let use_vector_bars = items.len() >= 2
        && items.len() <= 8
        && items.iter().all(|i| i.label.chars().count() <= 14);
    if use_vector_bars {
        let pal_copy = *pal;
        return div()
            .my(px(12.))
            .p(px(12.))
            .rounded(px(9.))
            .border_1()
            .border_color(pal.hairline)
            .bg(pal.well_bg)
            .w_full()
            .h(px(184.))
            .child(
                BarChart::new(items.to_vec())
                    .id(id)
                    .band(|i| i.label.clone())
                    .value(|i| i.num)
                    .fill(move |i, _, _, _| -> Hsla {
                        if i.status == VisualStatus::Neutral {
                            pal_copy.sky.into()
                        } else {
                            status_color(&pal_copy, i.status).into()
                        }
                    })
                    .label(|i| i.display.clone())
                    .grid(true)
                    .grid_dashed(true)
                    .interactive(true),
            )
            .into_any_element();
    }

    let global_max = items
        .iter()
        .map(|i| i.num)
        .fold(1.0_f64, f64::max)
        .max(1.0);
    let mut chart = div()
        .flex()
        .flex_col()
        .gap(px(9.))
        .my(px(12.))
        .p(px(12.))
        .rounded(px(9.))
        .border_1()
        .border_color(pal.hairline)
        .bg(pal.well_bg);
    for item in items {
        let denom = item.max.unwrap_or(global_max).max(1e-9);
        let pct = ((item.num / denom) * 100.0).round().clamp(2.0, 100.0) as f32;
        let fill_color = if item.status == VisualStatus::Neutral {
            pal.sky
        } else {
            status_color(pal, item.status)
        };
        chart = chart.child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .text_size(px(13.))
                        .text_color(pal.ink_secondary)
                        .child(item.label.clone())
                        .child(item.display.clone()),
                )
                .child(
                    div()
                        .h(px(7.))
                        .w_full()
                        .rounded(px(4.))
                        .bg(pal.hairline)
                        .overflow_hidden()
                        .child(
                            div()
                                .h_full()
                                .w(relative(pct / 100.0))
                                .rounded(px(4.))
                                .bg(fill_color),
                        ),
                ),
        );
    }
    chart.into_any_element()
}

fn render_flow(pal: &Palette, flow: &FlowItem) -> AnyElement {
    let mut row = div().flex().flex_wrap().items_center().gap(px(6.)).my(px(12.));
    for (idx, node) in flow.nodes.iter().enumerate() {
        if idx > 0 {
            let edge = flow.edges.get(idx - 1).map(String::as_str).unwrap_or("");
            row = row.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .text_color(pal.ink_muted)
                    .when(!edge.is_empty(), |this| {
                        this.child(
                            div()
                                .text_size(px(11.))
                                .text_color(pal.ink_muted)
                                .child(edge.to_string()),
                        )
                    })
                    .child(crate::icons::icon("chevronRight", 14., pal.ink_muted)),
            );
        }
        row = row.child(
            div()
                .px(px(10.))
                .py(px(6.))
                .rounded(px(8.))
                .border_1()
                .border_color(pal.hairline)
                .bg(pal.pill_bg)
                .text_size(px(13.))
                .text_color(pal.ink)
                .child(node.clone()),
        );
    }
    row.into_any_element()
}

type CachedSegments = (u64, usize, Arc<Vec<MarkdownSegment>>);
static SEGMENT_CACHE: LazyLock<Mutex<Vec<CachedSegments>>> = LazyLock::new(|| Mutex::new(Vec::new()));
const SEGMENT_CACHE_CAP: usize = 8;

fn cached_markdown_segments(source: &str) -> Arc<Vec<MarkdownSegment>> {
    let mut hasher = DefaultHasher::new();
    source.hash(&mut hasher);
    let hash = hasher.finish();
    let len = source.len();
    {
        let cache = SEGMENT_CACHE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, _, segments)) = cache.iter().find(|(h, l, _)| *h == hash && *l == len) {
            return segments.clone();
        }
    }
    let segments = Arc::new(split_markdown_segments(source));
    let mut cache = SEGMENT_CACHE.lock().unwrap_or_else(|e| e.into_inner());
    cache.retain(|(h, l, _)| !(*h == hash && *l == len));
    cache.insert(0, (hash, len, segments.clone()));
    cache.truncate(SEGMENT_CACHE_CAP);
    segments
}

pub fn markdown_view(
    app: &AppState,
    source: &str,
    scope: &str,
    _cx: &mut Context<AppState>,
) -> AnyElement {
    let pal = *theme::palette(app.theme);
    let segments = cached_markdown_segments(source);
    if segments.is_empty() {
        return div().into_any_element();
    }
    let mut container = div().flex().flex_col().w_full();
    for (idx, segment) in segments.iter().enumerate() {
        let el: AnyElement = match segment {
            MarkdownSegment::Markdown(text) => {
                let trimmed = text.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let id = ElementId::Name(SharedString::from(format!("md-{scope}-{idx}")));
                div()
                    .w_full()
                    .text_size(px(14.))
                    .line_height(relative(1.7))
                    .text_color(pal.ink)
                    .child(
                        TextView::markdown(id, SharedString::from(trimmed.to_string()))
                            .selectable(true)
                            .on_link_click(|url, _ev, _window, cx| {
                                if crate::terminal::is_safe_hyperlink_url(url.as_ref()) {
                                    cx.open_url(url.as_ref());
                                }
                            })
                            .w_full(),
                    )
                    .into_any_element()
            }
            MarkdownSegment::Metrics(items) => render_metrics(&pal, items),
            MarkdownSegment::Chart(items) => render_chart(
                &pal,
                ElementId::Name(SharedString::from(format!("md-chart-{scope}-{idx}"))),
                items,
            ),
            MarkdownSegment::Flow(flow) => render_flow(&pal, flow),
        };
        container = container.child(el);
    }
    container.into_any_element()
}

pub fn wrap_markdown_code_fence(text: &str) -> String {
    let mut max_run = 0usize;
    let mut cur_run = 0usize;
    for ch in text.chars() {
        if ch == '`' {
            cur_run += 1;
            if cur_run > max_run {
                max_run = cur_run;
            }
        } else {
            cur_run = 0;
        }
    }
    let fence_len = max_run.max(2) + 1;
    let fence: String = std::iter::repeat_n('`', fence_len).collect();
    let trimmed = text.trim_end_matches('\n');
    format!("{fence}text\n{trimmed}\n{fence}")
}

pub fn render_plain_pre(id: impl Into<ElementId>, text: &str, pal: &Palette) -> AnyElement {
    let fenced = wrap_markdown_code_fence(text);
    div()
        .w_full()
        .text_size(px(13.))
        .line_height(px(20.))
        .font_family(theme::mono_font())
        .text_color(pal.ink)
        .child(
            TextView::markdown(id, SharedString::from(fenced))
                .selectable(true)
                .w_full(),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrap_markdown_code_fence_escapes_inner_backticks() {
        let simple = wrap_markdown_code_fence("hello\nworld\n");
        assert!(simple.starts_with("```text\n"));
        assert!(simple.ends_with("\n```"));
        assert!(simple.contains("hello\nworld"));

        let nested = wrap_markdown_code_fence("outer\n```\ninner\n```\nend");
        assert!(nested.starts_with("````text\n"));
        assert!(nested.ends_with("\n````"));
    }

    #[test]
    fn cached_segments_reuses_parsed_segments() {
        let source = "```metrics\nCPU: 72%\n```";
        let first = cached_markdown_segments(source);
        let second = cached_markdown_segments(source);
        assert!(Arc::ptr_eq(&first, &second));
        assert!(matches!(first.as_slice(), [MarkdownSegment::Metrics(_)]));
    }
}
