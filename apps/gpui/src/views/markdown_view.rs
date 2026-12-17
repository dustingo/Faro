use gpui::prelude::*;
use gpui::{
    div, px, relative, AnyElement, Context, ElementId, FontWeight, IntoElement, ParentElement,
    SharedString, Styled,
};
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

fn render_metrics(pal: &Palette, items: Vec<MetricItem>) -> AnyElement {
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
                    .child(item.label),
            )
            .child(
                div()
                    .text_size(px(18.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(pal.ink)
                    .child(item.value),
            );
        if !item.delta.is_empty() {
            card = card.child(
                div()
                    .text_size(px(11.))
                    .text_color(status_text_color(pal, item.status))
                    .child(item.delta),
            );
        }
        grid = grid.child(card);
    }
    grid.into_any_element()
}

fn render_chart(pal: &Palette, items: Vec<BarItem>) -> AnyElement {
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
                        .child(item.label)
                        .child(item.display),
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

fn render_flow(pal: &Palette, flow: FlowItem) -> AnyElement {
    let mut row = div().flex().flex_wrap().items_center().gap(px(6.)).my(px(12.));
    for (idx, node) in flow.nodes.iter().enumerate() {
        if idx > 0 {
            let edge = flow.edges.get(idx - 1).cloned().unwrap_or_default();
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
                                .child(edge),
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

pub fn markdown_view(
    app: &AppState,
    source: &str,
    scope: &str,
    _cx: &mut Context<AppState>,
) -> AnyElement {
    let pal = *theme::palette(app.theme);
    let segments = split_markdown_segments(source);
    if segments.is_empty() {
        return div().into_any_element();
    }
    let mut container = div().flex().flex_col().w_full();
    for (idx, segment) in segments.into_iter().enumerate() {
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
                            .w_full(),
                    )
                    .into_any_element()
            }
            MarkdownSegment::Metrics(items) => render_metrics(&pal, items),
            MarkdownSegment::Chart(items) => render_chart(&pal, items),
            MarkdownSegment::Flow(flow) => render_flow(&pal, flow),
        };
        container = container.child(el);
    }
    container.into_any_element()
}

pub fn render_plain_pre(text: &str, pal: &Palette) -> AnyElement {
    div()
        .w_full()
        .text_size(px(13.))
        .line_height(px(20.))
        .font_family(theme::mono_font())
        .text_color(pal.ink)
        .child(text.to_string())
        .into_any_element()
}
