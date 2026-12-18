//! Coordinate/layout logic for the Watchroom diorama (ported from `studio/layout.ts`).

use std::collections::{HashMap, HashSet};

use faro_core::config::DeliveryTarget;
use faro_core::models::BotRecord;

use crate::studio::animal_sprites::resolve_animal_species;
use crate::studio::types::{
    AvatarPalette, BeaconPylon, BotRole, DeskSlot, LoungeKind, LoungeSlot, WorldPoint,
};

pub const WORLD_W: f32 = 480.0;
pub const WORLD_H: f32 = 270.0;
pub const DISPATCH_POS: WorldPoint = WorldPoint { x: 448.0, y: 88.0 };

pub const LOUNGE_SLOTS: &[LoungeSlot] = &[
    LoungeSlot {
        id: "coffee-1",
        x: 42.0,
        y: 117.0,
        kind: LoungeKind::Coffee,
    },
    LoungeSlot {
        id: "coffee-2",
        x: 74.0,
        y: 117.0,
        kind: LoungeKind::Coffee,
    },
    LoungeSlot {
        id: "sofa-1",
        x: 60.0,
        y: 234.0,
        kind: LoungeKind::Sofa,
    },
    LoungeSlot {
        id: "sofa-2",
        x: 86.0,
        y: 234.0,
        kind: LoungeKind::Sofa,
    },
    LoungeSlot {
        id: "sofa-3",
        x: 112.0,
        y: 212.0,
        kind: LoungeKind::Sofa,
    },
    LoungeSlot {
        id: "win-1",
        x: 216.0,
        y: 102.0,
        kind: LoungeKind::Window,
    },
    LoungeSlot {
        id: "win-2",
        x: 272.0,
        y: 102.0,
        kind: LoungeKind::Window,
    },
];

pub fn avatar_palette_for(avatar_id: Option<&str>) -> AvatarPalette {
    let species = resolve_animal_species(avatar_id);
    AvatarPalette {
        coat: species.palette.coat.to_string(),
        coat_shade: species.palette.coat_shade.to_string(),
        scarf: species.palette.scarf.to_string(),
        scarf_shade: species.palette.scarf_shade.to_string(),
        accent: species.palette.accent.to_string(),
        cheek: species.palette.cheek.to_string(),
    }
}

pub fn role_for_bot(bot: &BotRecord) -> BotRole {
    let sources = bot
        .spec
        .as_ref()
        .map(|spec| spec.sources.as_slice())
        .unwrap_or(&[]);
    if bot.bot_type == "agent_task"
        || bot.bot_type == "custom"
        || sources.iter().any(|s| s.adapter == "agent")
    {
        return BotRole::Writer;
    }
    if bot.bot_type == "cli_task" || sources.iter().any(|s| s.adapter == "cli") {
        return BotRole::Engineer;
    }
    BotRole::Scout
}

pub fn role_label(role: BotRole) -> &'static str {
    match role {
        BotRole::Writer => "AI 写作台",
        BotRole::Engineer => "脚本终端",
        BotRole::Scout => "观测探针",
    }
}

pub fn short_bot_name(name: &str) -> String {
    if name.chars().count() > 10 {
        let prefix: String = name.chars().take(9).collect();
        format!("{prefix}…")
    } else {
        name.to_string()
    }
}

pub fn channel_color(channel: &str) -> &'static str {
    match channel {
        "feishu" => "#4f8ff7",
        "dingtalk" => "#22b8cf",
        "wecom" => "#37b24d",
        "generic" => "#e5a93c",
        _ => "#9aa5b5",
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StudioViewport {
    pub scale: f32,
    pub offset_x: f32,
    pub offset_y: f32,
}

/// Full-bleed edge-to-edge cover mapping keeping north windows & center desks framed.
pub fn compute_viewport(view_w: f32, view_h: f32) -> StudioViewport {
    let scale = (view_w / WORLD_W).max(view_h / WORLD_H);
    let drawn_w = WORLD_W * scale;
    let drawn_h = WORLD_H * scale;
    let offset_x = (view_w - drawn_w) * 0.5;
    let offset_y = 0.0f32.min((view_h - drawn_h).max((view_h - drawn_h) * 0.35));
    StudioViewport {
        scale,
        offset_x,
        offset_y,
    }
}

/// Seat sits behind desk facing south toward the camera so face & typing hooves stay visible.
pub fn seat_for_desk(desk: &DeskSlot) -> WorldPoint {
    WorldPoint {
        x: desk.x,
        y: desk.y - 6.0,
    }
}

/// Place chained bots next to each other in neat orthographic horizontal rows in the center zone.
pub fn compute_desk_layout(bots: &[BotRecord]) -> Vec<DeskSlot> {
    let by_id: HashMap<&str, usize> = bots
        .iter()
        .enumerate()
        .map(|(i, b)| (b.id.as_str(), i))
        .collect();

    let upstream_of = |b: &BotRecord| -> Option<String> {
        let ct = b.config.chain_trigger.as_ref()?;
        if !ct.enabled {
            return None;
        }
        let up = ct.upstream_bot_id.trim();
        if up.is_empty() || up == b.id || !by_id.contains_key(up) {
            return None;
        }
        Some(ct.upstream_bot_id.clone())
    };

    let mut ordered: Vec<(usize, Option<String>)> = Vec::new();
    let mut visited: HashSet<String> = HashSet::new();
    let mut children_by_parent: HashMap<String, Vec<usize>> = HashMap::new();
    let mut roots: Vec<usize> = Vec::new();

    for (i, b) in bots.iter().enumerate() {
        if let Some(up) = upstream_of(b) {
            children_by_parent.entry(up).or_default().push(i);
        } else {
            roots.push(i);
        }
    }

    fn dfs(
        bots: &[BotRecord],
        idx: usize,
        up: Option<String>,
        visited: &mut HashSet<String>,
        ordered: &mut Vec<(usize, Option<String>)>,
        children_by_parent: &HashMap<String, Vec<usize>>,
    ) {
        let bot = &bots[idx];
        if !visited.insert(bot.id.clone()) {
            return;
        }
        ordered.push((idx, up));
        if let Some(children) = children_by_parent.get(&bot.id) {
            for &ci in children {
                dfs(
                    bots,
                    ci,
                    Some(bots[idx].id.clone()),
                    visited,
                    ordered,
                    children_by_parent,
                );
            }
        }
    }

    for &r in &roots {
        dfs(
            bots,
            r,
            None,
            &mut visited,
            &mut ordered,
            &children_by_parent,
        );
    }
    for i in 0..bots.len() {
        if !visited.contains(&bots[i].id) {
            dfs(
                bots,
                i,
                upstream_of(&bots[i]),
                &mut visited,
                &mut ordered,
                &children_by_parent,
            );
        }
    }

    let count = ordered.len();
    if count == 0 {
        return Vec::new();
    }

    let row_ys: Vec<f32>;
    let max_per_row: usize;
    let step_x: f32;
    let mut min_x = 154.0f32;
    let mut max_x = 412.0f32;

    if count <= 3 {
        row_ys = vec![158.0];
        max_per_row = count;
        step_x = 80.0;
    } else if count <= 8 {
        row_ys = vec![126.0, 192.0];
        max_per_row = 4;
        step_x = 72.0;
    } else if count <= 12 {
        row_ys = vec![114.0, 166.0, 218.0];
        max_per_row = 4;
        step_x = 72.0;
    } else {
        row_ys = vec![110.0, 152.0, 194.0, 232.0];
        max_per_row = 5usize.max((count + row_ys.len() - 1) / row_ys.len());
        min_x = 142.0;
        max_x = 422.0;
        step_x = ((max_x - min_x) / (max_per_row.saturating_sub(1).max(1) as f32)).floor();
    }

    let center_span_x = (min_x + max_x) * 0.5;
    ordered
        .into_iter()
        .enumerate()
        .map(|(idx, (bot_idx, upstream_id))| {
            let row_idx = (row_ys.len() - 1).min(idx / max_per_row);
            let col_idx = idx % max_per_row;
            let items_in_row = if row_idx == row_ys.len() - 1 {
                1usize.max(max_per_row.min(count.saturating_sub(row_idx * max_per_row)))
            } else {
                max_per_row.min(count.saturating_sub(row_idx * max_per_row))
            };
            let total_row_w = (items_in_row.saturating_sub(1) as f32) * step_x;
            let x = (center_span_x - total_row_w * 0.5 + col_idx as f32 * step_x).round();
            let y = row_ys[row_idx];
            let bot = &bots[bot_idx];
            DeskSlot {
                bot_id: bot.id.clone(),
                x,
                y,
                role: role_for_bot(bot),
                chain_upstream_id: upstream_id,
            }
        })
        .collect()
}

/// Orthogonal 90-degree floor cable connecting upstream and downstream desks.
pub fn build_orthogonal_cable(from: &DeskSlot, to: &DeskSlot) -> Vec<WorldPoint> {
    let p0 = WorldPoint {
        x: from.x,
        y: from.y + 8.0,
    };
    let p_end = WorldPoint {
        x: to.x,
        y: to.y + 8.0,
    };
    if (p0.y - p_end.y).abs() <= 2.0 {
        return vec![
            p0,
            WorldPoint {
                x: p0.x,
                y: p0.y + 14.0,
            },
            WorldPoint {
                x: p_end.x,
                y: p0.y + 14.0,
            },
            p_end,
        ];
    }
    let mid_y = ((p0.y + p_end.y) * 0.5).round();
    vec![
        p0,
        WorldPoint { x: p0.x, y: mid_y },
        WorldPoint { x: p_end.x, y: mid_y },
        p_end,
    ]
}

/// Build an aisle-friendly orthogonal path so walking ponies step around desk rows cleanly.
pub fn build_walk_path(from: WorldPoint, to: WorldPoint) -> Vec<WorldPoint> {
    let dist = ((to.x - from.x).powi(2) + (to.y - from.y).powi(2)).sqrt();
    if dist < 28.0 {
        return vec![to];
    }
    let corridor_x = 128.0;
    let crosses_zone = (from.x < corridor_x) != (to.x < corridor_x);
    let hall_y = if to.y > 170.0 || from.y > 170.0 {
        202.0
    } else {
        108.0
    };
    if crosses_zone {
        return vec![
            WorldPoint {
                x: corridor_x,
                y: from.y.round(),
            },
            WorldPoint {
                x: corridor_x,
                y: hall_y,
            },
            WorldPoint {
                x: to.x.round(),
                y: hall_y,
            },
            WorldPoint {
                x: to.x.round(),
                y: to.y.round(),
            },
        ];
    }
    vec![
        WorldPoint {
            x: from.x.round(),
            y: hall_y,
        },
        WorldPoint {
            x: to.x.round(),
            y: hall_y,
        },
        WorldPoint {
            x: to.x.round(),
            y: to.y.round(),
        },
    ]
}

pub fn compute_beacon_pylons(targets: &[DeliveryTarget]) -> Vec<BeaconPylon> {
    let enabled: Vec<&DeliveryTarget> = targets
        .iter()
        .filter(|t| t.enabled && !t.url.trim().is_empty())
        .collect();
    let items: Vec<(String, String, String)> = if !enabled.is_empty() {
        enabled
            .iter()
            .take(4)
            .map(|t| {
                (
                    t.id.clone(),
                    t.channel.clone(),
                    if t.name.trim().is_empty() {
                        t.id.clone()
                    } else {
                        t.name.clone()
                    },
                )
            })
            .collect()
    } else {
        vec![(
            "file".to_string(),
            "file".to_string(),
            "本地存档".to_string(),
        )]
    };
    items
        .into_iter()
        .enumerate()
        .map(|(idx, (id, channel, label))| BeaconPylon {
            color: crate::studio::animal_sprites::parse_color(channel_color(&channel)),
            x: DISPATCH_POS.x - 12.0 + idx as f32 * 8.0,
            y: DISPATCH_POS.y,
            pulse: 0.0,
            id,
            channel,
            label,
        })
        .collect()
}
