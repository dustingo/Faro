//! Diorama simulation world: actor state machine, walking, packets, planes and bubbles.
//! Ported 1:1 from `studio/sim.ts`.

use std::collections::{HashMap, HashSet};

use faro_core::chain::ChainEvent;
use faro_core::config::DeliveryTarget;
use faro_core::models::{BotRecord, BotRunRecord};
use faro_core::pipeline::RunProgressEvent;

use crate::studio::layout::{
    avatar_palette_for, build_orthogonal_cable, build_walk_path, compute_beacon_pylons,
    compute_desk_layout, role_for_bot, seat_for_desk, short_bot_name, DISPATCH_POS, LOUNGE_SLOTS,
};
use crate::studio::types::{
    ActorState, BeaconPylon, BotActor, BotRole, BubbleTone, ConduitPacket, DeskSlot, LoungeKind,
    LoungeSlot, PacketArrival, PaperPlane, PlaneArrival, SpeechBubble, WorldPoint,
};

pub const NAME_FONT_SIZE: f32 = 10.5;
pub const NAME_FONT_PAD: f32 = 14.0;
pub const BUBBLE_FONT_SIZE: f32 = 11.0;
pub const BUBBLE_FONT_PAD: f32 = 18.0;

const SLACK_BUBBLES_COFFEE: [&str; 3] = ["续杯美式 ☕", "喝口咖啡提提神", "等下一波巡检…"];
const SLACK_BUBBLES_SOFA: [&str; 3] = ["沙发充电中…", "值班摸鱼中 🐟", "一切风平浪静"];
const SLACK_BUBBLES_WINDOW: [&str; 2] = ["海港今天很安静", "望望风声…"];

fn is_wide_char(c: char) -> bool {
    let u = c as u32;
    (0x1100..=0x115F).contains(&u)
        || (0x2E80..=0xA4CF).contains(&u)
        || (0xAC00..=0xD7A3).contains(&u)
        || (0xF900..=0xFAFF).contains(&u)
        || (0xFE30..=0xFE4F).contains(&u)
        || (0xFF00..=0xFF60).contains(&u)
        || (0xFFE0..=0xFFE6).contains(&u)
        || (0x1F300..=0x1FAFF).contains(&u)
        || (0x20000..=0x3FFFD).contains(&u)
}

/// Approximate canvas measureText width + padding for pill labels.
pub fn measure_pill_width(text: &str, font_size: f32, pad: f32) -> f32 {
    let mut width = 0.0f32;
    for ch in text.chars() {
        width += if is_wide_char(ch) {
            font_size
        } else {
            font_size * 0.58
        };
    }
    width.ceil() + pad
}

fn make_bubble(text: &str, tone: BubbleTone, duration_ms: f64, now_ms: f64) -> SpeechBubble {
    let clean = if text.chars().count() > 22 {
        let prefix: String = text.chars().take(21).collect();
        format!("{prefix}…")
    } else {
        text.to_string()
    };
    let width = measure_pill_width(&clean, BUBBLE_FONT_SIZE, BUBBLE_FONT_PAD);
    SpeechBubble {
        text: clean,
        width,
        tone,
        until_ms: now_ms + duration_ms,
    }
}

fn lounge_kind_to_state(kind: LoungeKind) -> ActorState {
    match kind {
        LoungeKind::Coffee => ActorState::IdleCoffee,
        _ => ActorState::IdleLounge,
    }
}

fn send_actor_to_desk(actor: &mut BotActor, msg: Option<&str>, now_ms: f64) {
    actor.lounge_slot_id = None;
    actor.lounge_kind = None;
    let dist =
        ((actor.seat_x - actor.x).powi(2) + (actor.seat_y - actor.y).powi(2)).sqrt();
    if dist <= 3.0 {
        actor.x = actor.seat_x;
        actor.y = actor.seat_y;
        actor.waypoints.clear();
        actor.pending_run_start = false;
        actor.state = ActorState::Working;
    } else {
        actor.pending_run_start = true;
        actor.state = ActorState::ToDesk;
        actor.waypoints = build_walk_path(
            WorldPoint::new(actor.x, actor.y),
            WorldPoint::new(actor.seat_x, actor.seat_y),
        );
    }
    if let Some(msg) = msg {
        actor.bubble = Some(make_bubble(msg, BubbleTone::Active, 5500.0, now_ms));
    }
}

fn xorshift_next(state: &mut u64) -> f64 {
    let mut x = *state;
    if x == 0 {
        x = 0x9E37_79B9_7F4A_7C15;
    }
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    *state = x;
    ((x >> 11) as f64) / ((1u64 << 53) as f64)
}

pub struct DioramaWorld {
    pub actors: Vec<BotActor>,
    pub desks: Vec<DeskSlot>,
    pub pylons: Vec<BeaconPylon>,
    pub packets: Vec<ConduitPacket>,
    pub planes: Vec<PaperPlane>,
    pub static_dirty: bool,
    pub time_sec: f64,
    next_id: u64,
    latest_running: HashSet<String>,
    layout_signature: String,
    rng_state: u64,
}

impl Default for DioramaWorld {
    fn default() -> Self {
        Self::new()
    }
}

impl DioramaWorld {
    pub fn new() -> Self {
        Self {
            actors: Vec::new(),
            desks: Vec::new(),
            pylons: Vec::new(),
            packets: Vec::new(),
            planes: Vec::new(),
            static_dirty: true,
            time_sec: 0.0,
            next_id: 1,
            latest_running: HashSet::new(),
            layout_signature: String::new(),
            rng_state: 0x9E37_79B9_7F4A_7C15,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn sync_workspace(
        &mut self,
        bots: &[BotRecord],
        latest_runs: &HashMap<String, BotRunRecord>,
        running_bots: &HashSet<String>,
        delivery_targets: &[DeliveryTarget],
        attention_bots: &HashSet<String>,
        saved_desks: &HashMap<String, (f32, f32)>,
        now_ms: f64,
    ) {
        self.latest_running = running_bots.clone();
        self.reconcile(
            bots,
            latest_runs,
            running_bots,
            delivery_targets,
            attention_bots,
            saved_desks,
            now_ms,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn reconcile(
        &mut self,
        bots: &[BotRecord],
        latest_runs: &HashMap<String, BotRunRecord>,
        running_bots: &HashSet<String>,
        delivery_targets: &[DeliveryTarget],
        attention_bots: &HashSet<String>,
        saved_desks: &HashMap<String, (f32, f32)>,
        now_ms: f64,
    ) {
        let mut next_desks = compute_desk_layout(bots);
        for i in 0..next_desks.len() {
            let bot_id = next_desks[i].bot_id.clone();
            if let Some(&(x, y)) = saved_desks.get(&bot_id) {
                let valid_bounds = (142.0..=425.0).contains(&x) && (109.0..=237.0).contains(&y);
                let no_overlap = next_desks.iter().enumerate().all(|(j, d)| {
                    j == i || (x - d.x).abs() >= 48.0 || (y - d.y).abs() >= 41.0
                });
                if valid_bounds && no_overlap {
                    next_desks[i].x = x;
                    next_desks[i].y = y;
                }
            }
        }
        let next_pylons = compute_beacon_pylons(delivery_targets);
        let desks_sig = next_desks
            .iter()
            .map(|d| {
                format!(
                    "{}@{},{}<-{}",
                    d.bot_id,
                    d.x,
                    d.y,
                    d.chain_upstream_id.as_deref().unwrap_or("")
                )
            })
            .collect::<Vec<_>>()
            .join("|");
        let pylons_sig = next_pylons
            .iter()
            .map(|p| format!("{}:{}", p.id, p.color))
            .collect::<Vec<_>>()
            .join("|");
        let sig = format!("{desks_sig}::{pylons_sig}");

        if sig != self.layout_signature {
            self.layout_signature = sig;
            self.desks = next_desks;
            self.pylons = next_pylons;
            self.static_dirty = true;
        }

        let desk_by_bot: HashMap<String, DeskSlot> = self
            .desks
            .iter()
            .map(|d| (d.bot_id.clone(), d.clone()))
            .collect();
        let bot_ids: HashSet<&str> = bots.iter().map(|b| b.id.as_str()).collect();

        let mut prev_by_id: HashMap<String, BotActor> = self
            .actors
            .drain(..)
            .map(|a| (a.bot_id.clone(), a))
            .collect();
        let mut claimed_slots: HashSet<String> = HashSet::new();
        for old in prev_by_id.values() {
            if let Some(slot) = &old.lounge_slot_id {
                if bot_ids.contains(old.bot_id.as_str()) {
                    claimed_slots.insert(slot.clone());
                }
            }
        }

        let try_claim_lounge = |prefer_kind: Option<LoungeKind>,
                                    claimed: &mut HashSet<String>|
         -> Option<LoungeSlot> {
            let pool: Vec<LoungeSlot> = LOUNGE_SLOTS
                .iter()
                .filter(|s| !claimed.contains(s.id))
                .copied()
                .collect();
            if pool.is_empty() {
                return None;
            }
            let picked = prefer_kind
                .and_then(|k| pool.iter().find(|s| s.kind == k).copied())
                .unwrap_or(pool[0]);
            claimed.insert(picked.id.to_string());
            Some(picked)
        };

        let mut new_actors: Vec<BotActor> = Vec::with_capacity(bots.len());
        for (idx, bot) in bots.iter().enumerate() {
            let desk = desk_by_bot.get(&bot.id).cloned().unwrap_or(DeskSlot {
                bot_id: bot.id.clone(),
                x: 240.0,
                y: 158.0,
                role: role_for_bot(bot),
                chain_upstream_id: None,
            });
            let seat = seat_for_desk(&desk);
            let is_running = running_bots.contains(&bot.id);
            let has_attention = attention_bots.contains(&bot.id);
            let last_summary = match latest_runs.get(&bot.id) {
                Some(run) => run.output.summary.clone(),
                None => bot.description.clone(),
            };
            let short_name = short_bot_name(&bot.name);

            if let Some(mut prev) = prev_by_id.remove(&bot.id) {
                prev.name = bot.name.clone();
                if prev.short_name != short_name {
                    prev.short_name = short_name;
                    prev.label_width =
                        measure_pill_width(&prev.short_name, NAME_FONT_SIZE, NAME_FONT_PAD);
                }
                prev.desc = bot.description.clone();
                prev.role = desk.role;
                prev.desk_x = desk.x;
                prev.desk_y = desk.y;
                if (prev.seat_x != seat.x || prev.seat_y != seat.y)
                    && prev.lounge_slot_id.is_none()
                {
                    if prev.state == ActorState::ToDesk {
                        prev.waypoints =
                            build_walk_path(WorldPoint::new(prev.x, prev.y), seat);
                    } else if prev.state != ActorState::WalkingIdle {
                        prev.x = seat.x;
                        prev.y = seat.y;
                    }
                }
                prev.seat_x = seat.x;
                prev.seat_y = seat.y;
                prev.avatar_id = bot.config.avatar.clone();
                prev.palette = avatar_palette_for(Some(bot.config.avatar.as_str()));
                prev.enabled = bot.enabled;
                prev.has_attention = has_attention;
                prev.last_status = bot.last_status.clone();
                prev.last_summary = last_summary;

                if !bot.enabled && !is_running && prev.state != ActorState::Sleeping {
                    prev.lounge_slot_id = None;
                    prev.lounge_kind = None;
                    prev.waypoints.clear();
                    prev.state = ActorState::Sleeping;
                    prev.x = seat.x;
                    prev.y = seat.y;
                } else if is_running && prev.state.is_idle() {
                    send_actor_to_desk(&mut prev, Some("收到任务"), now_ms);
                }
                new_actors.push(prev);
                continue;
            }

            // Fresh arrival mix: spread initial idle ponies across coffee, sofa, and desk-napping.
            let mut init_state = ActorState::IdleNap;
            let mut x = seat.x;
            let mut y = seat.y;
            let mut lounge_slot_id: Option<String> = None;
            let mut lounge_kind: Option<LoungeKind> = None;

            if is_running {
                init_state = ActorState::Working;
            } else if !bot.enabled {
                init_state = ActorState::Sleeping;
            } else if idx % 3 == 0 {
                if let Some(slot) = try_claim_lounge(Some(LoungeKind::Coffee), &mut claimed_slots)
                {
                    x = slot.x;
                    y = slot.y;
                    lounge_slot_id = Some(slot.id.to_string());
                    lounge_kind = Some(slot.kind);
                    init_state = lounge_kind_to_state(slot.kind);
                }
            } else if idx % 3 == 2 {
                if let Some(slot) = try_claim_lounge(Some(LoungeKind::Sofa), &mut claimed_slots) {
                    x = slot.x;
                    y = slot.y;
                    lounge_slot_id = Some(slot.id.to_string());
                    lounge_kind = Some(slot.kind);
                    init_state = lounge_kind_to_state(slot.kind);
                }
            }

            new_actors.push(BotActor {
                bot_id: bot.id.clone(),
                name: bot.name.clone(),
                label_width: measure_pill_width(&short_name, NAME_FONT_SIZE, NAME_FONT_PAD),
                short_name,
                desc: bot.description.clone(),
                role: desk.role,
                avatar_id: bot.config.avatar.clone(),
                palette: avatar_palette_for(Some(bot.config.avatar.as_str())),
                enabled: bot.enabled,
                x,
                y,
                waypoints: Vec::new(),
                desk_x: desk.x,
                desk_y: desk.y,
                seat_x: seat.x,
                seat_y: seat.y,
                lounge_slot_id,
                lounge_kind,
                facing: if idx % 2 == 0 { 1 } else { -1 },
                state: init_state,
                pending_run_start: false,
                phase_offset: idx as f32 * 1.43,
                walk_phase: 0.0,
                work_timer: 0.0,
                hold_timer: 0.0,
                has_attention,
                last_status: bot.last_status.clone(),
                last_summary,
                bubble: if is_running {
                    Some(make_bubble("执行中…", BubbleTone::Active, 8000.0, now_ms))
                } else {
                    None
                },
                hovered: false,
            });
        }
        self.actors = new_actors;
    }

    pub fn handle_progress_event(&mut self, ev: &RunProgressEvent, now_ms: f64) {
        let Some(idx) = self.actors.iter().position(|a| a.bot_id == ev.bot_id) else {
            return;
        };
        let msg = ev.message.trim().to_string();

        match ev.phase.as_str() {
            "prepare" => {
                let text = if msg.is_empty() {
                    "收到任务".to_string()
                } else {
                    msg
                };
                send_actor_to_desk(&mut self.actors[idx], Some(&text), now_ms);
            }
            "observe" => {
                let (role, seat_x, seat_y, cur_x, cur_y) = {
                    let a = &self.actors[idx];
                    (a.role, a.seat_x, a.seat_y, a.x, a.y)
                };
                let actor = &mut self.actors[idx];
                actor.lounge_slot_id = None;
                actor.lounge_kind = None;
                let dist = ((seat_x - cur_x).powi(2) + (seat_y - cur_y).powi(2)).sqrt();
                if dist > 4.0 {
                    actor.pending_run_start = true;
                    actor.state = ActorState::ToDesk;
                    actor.waypoints = build_walk_path(
                        WorldPoint::new(actor.x, actor.y),
                        WorldPoint::new(seat_x, seat_y),
                    );
                } else {
                    actor.x = seat_x;
                    actor.y = seat_y;
                    actor.waypoints.clear();
                    actor.state = ActorState::Working;
                }
                let text = if msg.is_empty() {
                    if role == BotRole::Writer {
                        "撰写报告中…".to_string()
                    } else {
                        "任务执行中…".to_string()
                    }
                } else {
                    msg
                };
                actor.bubble = Some(make_bubble(&text, BubbleTone::Active, 9000.0, now_ms));
            }
            "judge" => {
                let (seat_x, seat_y) = {
                    let a = &self.actors[idx];
                    (a.seat_x, a.seat_y)
                };
                let actor = &mut self.actors[idx];
                actor.x = seat_x;
                actor.y = seat_y;
                actor.waypoints.clear();
                actor.state = ActorState::Judging;
                let text = if msg.is_empty() {
                    "研判分析中…".to_string()
                } else {
                    msg
                };
                actor.bubble = Some(make_bubble(&text, BubbleTone::Active, 5500.0, now_ms));
            }
            "notify" => {
                let quiet = msg.contains("静默");
                let (desk_x, desk_y) = {
                    let a = &self.actors[idx];
                    (a.desk_x, a.desk_y)
                };
                {
                    let actor = &mut self.actors[idx];
                    actor.state = ActorState::Notifying;
                    if quiet {
                        actor.bubble = Some(make_bubble(
                            "无变化 · 静默跳过",
                            BubbleTone::Ok,
                            4200.0,
                            now_ms,
                        ));
                    } else {
                        let text = if msg.is_empty() {
                            "投递结论中…".to_string()
                        } else {
                            msg.clone()
                        };
                        actor.bubble =
                            Some(make_bubble(&text, BubbleTone::Active, 4800.0, now_ms));
                    }
                }
                if !quiet {
                    self.launch_dispatch_envelopes_from(desk_x, desk_y);
                }
            }
            "finished" => {
                let failed = msg.contains("失败")
                    || self.actors[idx].last_status.as_deref() == Some("failed");
                let actor = &mut self.actors[idx];
                actor.pending_run_start = false;
                actor.state = if failed {
                    ActorState::Repairing
                } else {
                    ActorState::Celebrating
                };
                actor.hold_timer = 3.0;
                let text = if failed {
                    "执行异常！".to_string()
                } else if msg.is_empty() {
                    "完成 ✓".to_string()
                } else {
                    msg
                };
                actor.bubble = Some(make_bubble(
                    &text,
                    if failed {
                        BubbleTone::Crit
                    } else {
                        BubbleTone::Ok
                    },
                    4200.0,
                    now_ms,
                ));
            }
            _ => {}
        }
    }

    pub fn handle_chain_event(&mut self, ev: &ChainEvent, now_ms: f64) {
        let from_desk = self
            .desks
            .iter()
            .find(|d| d.bot_id == ev.from_bot_id)
            .cloned();
        let to_desk = self
            .desks
            .iter()
            .find(|d| d.bot_id == ev.to_bot_id)
            .cloned();
        let to_actor_idx = self.actors.iter().position(|a| a.bot_id == ev.to_bot_id);
        if ev.kind == "handoff_start" {
            if let (Some(from_desk), Some(to_desk), Some(_)) =
                (from_desk, to_desk, to_actor_idx)
            {
                let path = build_orthogonal_cable(&from_desk, &to_desk);
                let id = self.next_id;
                self.next_id += 1;
                self.packets.push(ConduitPacket {
                    id,
                    path,
                    progress: 0.0,
                    speed: 1.15,
                    color: "#f59e0b".to_string(),
                    arrival: PacketArrival::Handoff {
                        to_bot_id: ev.to_bot_id.clone(),
                        reason: ev.reason.clone(),
                    },
                });
            }
        } else if ev.kind == "handoff_skipped" {
            if let Some(idx) = to_actor_idx {
                self.actors[idx].bubble = Some(make_bubble(
                    "上游无变动 · 静默",
                    BubbleTone::Normal,
                    3600.0,
                    now_ms,
                ));
            }
        }
    }

    fn launch_dispatch_envelopes_from(&mut self, desk_x: f32, desk_y: f32) {
        let targets: Vec<BeaconPylon> = if !self.pylons.is_empty() {
            self.pylons.clone()
        } else {
            vec![BeaconPylon {
                id: "file".to_string(),
                channel: "file".to_string(),
                label: String::new(),
                color: "#94a3b8".to_string(),
                x: DISPATCH_POS.x,
                y: DISPATCH_POS.y,
                pulse: 0.0,
            }]
        };
        for (idx, pylon) in targets.iter().enumerate() {
            let id = self.next_id;
            self.next_id += 1;
            self.planes.push(PaperPlane {
                id,
                from: WorldPoint::new(desk_x, desk_y - 6.0),
                to: WorldPoint::new(pylon.x, pylon.y),
                progress: -(idx as f32) * 0.14,
                speed: 0.95,
                color: pylon.color.clone(),
                arrival: PlaneArrival::Pylon(pylon.id.clone()),
            });
        }
    }

    pub fn trigger_idle_stroll(&mut self, now_ms: f64) -> bool {
        let idle_indices: Vec<usize> = self
            .actors
            .iter()
            .enumerate()
            .filter(|(_, a)| {
                a.enabled
                    && matches!(
                        a.state,
                        ActorState::IdleNap | ActorState::IdleCoffee | ActorState::IdleLounge
                    )
            })
            .map(|(i, _)| i)
            .collect();
        if idle_indices.is_empty() {
            return false;
        }
        self.rng_state ^= now_ms
            .to_bits()
            .wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let r_pick = xorshift_next(&mut self.rng_state);
        let idx = idle_indices[((r_pick * idle_indices.len() as f64).floor() as usize)
            % idle_indices.len()];

        let in_lounge = self.actors[idx].lounge_slot_id.is_some();
        if in_lounge && xorshift_next(&mut self.rng_state) < 0.42 {
            let start = WorldPoint::new(self.actors[idx].x, self.actors[idx].y);
            let seat = WorldPoint::new(self.actors[idx].seat_x, self.actors[idx].seat_y);
            let actor = &mut self.actors[idx];
            actor.lounge_slot_id = None;
            actor.lounge_kind = None;
            actor.pending_run_start = false;
            actor.state = ActorState::WalkingIdle;
            actor.waypoints = build_walk_path(start, seat);
            return true;
        }

        let used: HashSet<String> = self
            .actors
            .iter()
            .filter_map(|a| a.lounge_slot_id.clone())
            .collect();
        let free_slots: Vec<LoungeSlot> = LOUNGE_SLOTS
            .iter()
            .filter(|s| !used.contains(s.id))
            .copied()
            .collect();
        if free_slots.is_empty() {
            let state = self.actors[idx].state;
            let pool: &[&str] = if state == ActorState::IdleCoffee {
                &SLACK_BUBBLES_COFFEE
            } else {
                &SLACK_BUBBLES_SOFA
            };
            let pick = (xorshift_next(&mut self.rng_state) * pool.len() as f64).floor() as usize
                % pool.len();
            self.actors[idx].bubble =
                Some(make_bubble(pool[pick], BubbleTone::Normal, 2800.0, now_ms));
            return true;
        }
        let slot_pick = (xorshift_next(&mut self.rng_state) * free_slots.len() as f64).floor()
            as usize
            % free_slots.len();
        let slot = free_slots[slot_pick];
        {
            let start = WorldPoint::new(self.actors[idx].x, self.actors[idx].y);
            let actor = &mut self.actors[idx];
            actor.lounge_slot_id = Some(slot.id.to_string());
            actor.lounge_kind = Some(slot.kind);
            actor.pending_run_start = false;
            actor.state = ActorState::WalkingIdle;
            actor.waypoints = build_walk_path(start, WorldPoint::new(slot.x, slot.y));
        }
        if xorshift_next(&mut self.rng_state) < 0.45 {
            let pool: &[&str] = match slot.kind {
                LoungeKind::Coffee => &SLACK_BUBBLES_COFFEE,
                LoungeKind::Window => &SLACK_BUBBLES_WINDOW,
                LoungeKind::Sofa => &SLACK_BUBBLES_SOFA,
            };
            let pick = (xorshift_next(&mut self.rng_state) * pool.len() as f64).floor() as usize
                % pool.len();
            self.actors[idx].bubble =
                Some(make_bubble(pool[pick], BubbleTone::Normal, 3000.0, now_ms));
        }
        true
    }

    pub fn has_urgent_motion(&self) -> bool {
        if !self.packets.is_empty() || !self.planes.is_empty() {
            return true;
        }
        if self.pylons.iter().any(|p| p.pulse > 0.01) {
            return true;
        }
        self.actors.iter().any(|a| {
            matches!(
                a.state,
                ActorState::WalkingIdle
                    | ActorState::ToDesk
                    | ActorState::Working
                    | ActorState::Judging
                    | ActorState::Notifying
                    | ActorState::Celebrating
                    | ActorState::Repairing
            )
        })
    }

    /// Even when completely idle, subtle living pixel animations run gently at low fps.
    pub fn has_idle_living_anim(&self) -> bool {
        !self.actors.is_empty()
    }

    pub fn step(&mut self, dt_sec: f64, now_ms: f64) {
        let dt = dt_sec.clamp(0.001, 0.05);
        let dt_f = dt as f32;
        self.time_sec += dt;

        {
            let latest_running = &self.latest_running;
            let actors = &mut self.actors;
            let len = actors.len();
            for idx in 0..len {
                let bubble_expired = actors[idx]
                    .bubble
                    .as_ref()
                    .map(|bubble| now_ms > bubble.until_ms)
                    .unwrap_or(false);
                if bubble_expired {
                    actors[idx].bubble = None;
                }

                let state = actors[idx].state;
                if state == ActorState::ToDesk || state == ActorState::WalkingIdle {
                    let next_wp = actors[idx].waypoints.first().copied();
                    if let Some(next_wp) = next_wp {
                        let x = actors[idx].x;
                        let y = actors[idx].y;
                        let dx = next_wp.x - x;
                        let dy = next_wp.y - y;
                        let dist = (dx * dx + dy * dy).sqrt();
                        let speed = if state == ActorState::ToDesk {
                            108.0f32
                        } else {
                            54.0f32
                        };
                        if dist <= speed * dt_f {
                            actors[idx].x = next_wp.x;
                            actors[idx].y = next_wp.y;
                            actors[idx].waypoints.remove(0);
                            if actors[idx].waypoints.is_empty() {
                                let pending = actors[idx].pending_run_start;
                                let lounge_kind = actors[idx].lounge_kind;
                                actors[idx].state = if pending {
                                    ActorState::Working
                                } else if let Some(kind) = lounge_kind {
                                    lounge_kind_to_state(kind)
                                } else {
                                    ActorState::IdleNap
                                };
                                actors[idx].pending_run_start = false;
                            }
                        } else {
                            actors[idx].x += dx / dist * speed * dt_f;
                            actors[idx].y += dy / dist * speed * dt_f;
                            if dx.abs() > 1.5 {
                                actors[idx].facing = if dx >= 0.0 { 1 } else { -1 };
                            }
                            actors[idx].walk_phase += dt_f
                                * if state == ActorState::ToDesk {
                                    12.0
                                } else {
                                    8.0
                                };
                        }
                    } else {
                        let pending = actors[idx].pending_run_start;
                        let lounge_kind = actors[idx].lounge_kind;
                        actors[idx].state = if pending {
                            ActorState::Working
                        } else if let Some(kind) = lounge_kind {
                            lounge_kind_to_state(kind)
                        } else {
                            ActorState::IdleNap
                        };
                        actors[idx].pending_run_start = false;
                    }
                } else if state == ActorState::Celebrating || state == ActorState::Repairing {
                    actors[idx].hold_timer -= dt_f;
                    if actors[idx].hold_timer <= 0.0
                        && !latest_running.contains(&actors[idx].bot_id)
                    {
                        let used: HashSet<String> = actors
                            .iter()
                            .filter_map(|a| a.lounge_slot_id.clone())
                            .collect();
                        let slot = LOUNGE_SLOTS
                            .iter()
                            .find(|s| !used.contains(s.id))
                            .copied();
                        actors[idx].pending_run_start = false;
                        if let Some(slot) = slot {
                            let start = WorldPoint::new(actors[idx].x, actors[idx].y);
                            actors[idx].lounge_slot_id = Some(slot.id.to_string());
                            actors[idx].lounge_kind = Some(slot.kind);
                            actors[idx].state = ActorState::WalkingIdle;
                            actors[idx].waypoints =
                                build_walk_path(start, WorldPoint::new(slot.x, slot.y));
                        } else {
                            actors[idx].lounge_slot_id = None;
                            actors[idx].lounge_kind = None;
                            actors[idx].state = ActorState::IdleNap;
                            actors[idx].x = actors[idx].seat_x;
                            actors[idx].y = actors[idx].seat_y;
                        }
                    }
                }
            }
        }

        let old_packets = std::mem::take(&mut self.packets);
        let mut next_packets = Vec::with_capacity(old_packets.len());
        for mut pkt in old_packets {
            pkt.progress += pkt.speed * dt_f;
            if pkt.progress >= 1.0 {
                if let PacketArrival::Handoff { to_bot_id, reason } = pkt.arrival.clone() {
                    if let Some(idx) = self.actors.iter().position(|a| a.bot_id == to_bot_id) {
                        let text = format!("⚡ 接棒：{reason}");
                        send_actor_to_desk(&mut self.actors[idx], Some(&text), now_ms);
                        self.actors[idx].bubble =
                            Some(make_bubble(&text, BubbleTone::Warn, 5200.0, now_ms));
                    }
                }
            } else {
                next_packets.push(pkt);
            }
        }
        self.packets = next_packets;

        let old_planes = std::mem::take(&mut self.planes);
        let mut next_planes = Vec::with_capacity(old_planes.len());
        for mut pl in old_planes {
            pl.progress += pl.speed * dt_f;
            if pl.progress >= 1.0 {
                if let PlaneArrival::Pylon(pylon_id) = &pl.arrival {
                    if let Some(hit) = self.pylons.iter_mut().find(|p| &p.id == pylon_id) {
                        hit.pulse = 1.0;
                    }
                }
            } else {
                next_planes.push(pl);
            }
        }
        self.planes = next_planes;

        for py in &mut self.pylons {
            if py.pulse > 0.0 {
                py.pulse = (py.pulse - dt_f * 0.9).max(0.0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use faro_core::models::{BotConfig, BotSpec};

    fn make_bot(id: &str, name: &str, enabled: bool) -> BotRecord {
        BotRecord {
            id: id.to_string(),
            name: name.to_string(),
            description: String::new(),
            bot_type: "agent_task".to_string(),
            enabled,
            config: BotConfig::default(),
            spec: Some(BotSpec::default()),
            created_at: "2026-12-01T00:00:00Z".to_string(),
            updated_at: "2026-12-01T00:00:00Z".to_string(),
            last_run_at: None,
            last_status: None,
            last_focus_count: 0,
            last_secondary_count: 0,
            last_error: None,
        }
    }

    #[test]
    fn sync_creates_desks_and_actors_and_progress_moves_to_working() {
        let bots = vec![make_bot("a", "Alpha", true)];
        let latest_runs = HashMap::new();
        let running = HashSet::new();
        let targets: Vec<DeliveryTarget> = Vec::new();
        let attention = HashSet::new();
        let saved_desks = HashMap::new();
        let mut world = DioramaWorld::new();
        world.sync_workspace(
            &bots,
            &latest_runs,
            &running,
            &targets,
            &attention,
            &saved_desks,
            0.0,
        );
        assert_eq!(world.desks.len(), 1);
        assert_eq!(world.actors.len(), 1);
        assert_eq!(world.actors[0].bot_id, "a");

        let prepare = RunProgressEvent {
            bot_id: "a".to_string(),
            phase: "prepare".to_string(),
            message: "收到任务".to_string(),
            detail: None,
            ts: "00:00:00".to_string(),
        };
        world.handle_progress_event(&prepare, 100.0);
        assert_eq!(world.actors[0].state, ActorState::ToDesk);

        let mut t = 0.0f64;
        for _ in 0..400 {
            t += 0.05;
            world.step(0.05, 100.0 + t * 1000.0);
            if world.actors[0].state == ActorState::Working {
                break;
            }
        }
        assert_eq!(world.actors[0].state, ActorState::Working);

        let finished = RunProgressEvent {
            bot_id: "a".to_string(),
            phase: "finished".to_string(),
            message: "完成".to_string(),
            detail: None,
            ts: "00:00:05".to_string(),
        };
        world.handle_progress_event(&finished, 6000.0);
        assert_eq!(world.actors[0].state, ActorState::Celebrating);
    }

    #[test]
    fn failed_bot_enters_repairing_state() {
        let mut bots = vec![make_bot("a", "Alpha", true)];
        bots[0].last_status = Some("failed".to_string());
        let mut world = DioramaWorld::new();
        world.sync_workspace(
            &bots,
            &HashMap::new(),
            &HashSet::new(),
            &[],
            &HashSet::new(),
            &HashMap::new(),
            0.0,
        );
        let finished = RunProgressEvent {
            bot_id: "a".to_string(),
            phase: "finished".to_string(),
            message: "失败".to_string(),
            detail: None,
            ts: "00:00:05".to_string(),
        };
        world.handle_progress_event(&finished, 6000.0);
        assert_eq!(world.actors[0].state, ActorState::Repairing);
    }

    #[test]
    fn chain_handoff_packet_arrives_and_sends_actor_to_desk() {
        let bots = vec![
            make_bot("a", "Alpha", true),
            make_bot("b", "Beta", true),
        ];
        let mut config = BotConfig::default();
        config.chain_trigger = Some(faro_core::models::ChainTrigger {
            enabled: true,
            upstream_bot_id: "a".to_string(),
            when: "on_attention".to_string(),
        });
        let mut bots = bots;
        bots[1].config = config;
        let mut world = DioramaWorld::new();
        world.sync_workspace(
            &bots,
            &HashMap::new(),
            &HashSet::new(),
            &[],
            &HashSet::new(),
            &HashMap::new(),
            0.0,
        );
        let ev = ChainEvent {
            kind: "handoff_start".to_string(),
            root_run_id: 1,
            from_bot_id: "a".to_string(),
            from_bot_name: "Alpha".to_string(),
            to_bot_id: "b".to_string(),
            to_bot_name: "Beta".to_string(),
            from_run_id: 1,
            to_run_id: None,
            reason: "new findings".to_string(),
            status: None,
            delta: None,
            item_count: 1,
            depth: 0,
            ts: "00:00:00".to_string(),
        };
        world.handle_chain_event(&ev, 0.0);
        assert_eq!(world.packets.len(), 1);
        for i in 0..200 {
            world.step(0.05, i as f64 * 50.0);
        }
        assert!(world.packets.is_empty());
        let b = world.actors.iter().find(|a| a.bot_id == "b").unwrap();
        assert!(matches!(
            b.state,
            ActorState::Working | ActorState::ToDesk
        ));
    }
}
