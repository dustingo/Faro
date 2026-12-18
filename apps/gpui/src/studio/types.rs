//! Core data types for the pixel Watchroom ("studio") diorama.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BotRole {
    Writer,
    Engineer,
    Scout,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActorState {
    IdleNap,
    IdleCoffee,
    IdleLounge,
    WalkingIdle,
    Sleeping,
    ToDesk,
    Working,
    Judging,
    Notifying,
    Celebrating,
    Repairing,
}

impl ActorState {
    pub fn is_idle(self) -> bool {
        matches!(
            self,
            ActorState::IdleNap
                | ActorState::IdleCoffee
                | ActorState::IdleLounge
                | ActorState::WalkingIdle
                | ActorState::Sleeping
        )
    }

    pub fn is_work(self) -> bool {
        matches!(
            self,
            ActorState::Working | ActorState::Judging | ActorState::Notifying
        )
    }

    pub fn as_str(self) -> &'static str {
        match self {
            ActorState::IdleNap => "idle_nap",
            ActorState::IdleCoffee => "idle_coffee",
            ActorState::IdleLounge => "idle_lounge",
            ActorState::WalkingIdle => "walking_idle",
            ActorState::Sleeping => "sleeping",
            ActorState::ToDesk => "to_desk",
            ActorState::Working => "working",
            ActorState::Judging => "judging",
            ActorState::Notifying => "notifying",
            ActorState::Celebrating => "celebrating",
            ActorState::Repairing => "repairing",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WorldPoint {
    pub x: f32,
    pub y: f32,
}

impl WorldPoint {
    pub fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AvatarPalette {
    pub coat: String,
    pub coat_shade: String,
    pub scarf: String,
    pub scarf_shade: String,
    pub accent: String,
    pub cheek: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DeskSlot {
    pub bot_id: String,
    pub x: f32,
    pub y: f32,
    pub role: BotRole,
    pub chain_upstream_id: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoungeKind {
    Coffee,
    Sofa,
    Window,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LoungeSlot {
    pub id: &'static str,
    pub x: f32,
    pub y: f32,
    pub kind: LoungeKind,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BeaconPylon {
    pub id: String,
    pub channel: String,
    pub label: String,
    pub color: [u8; 4],
    pub x: f32,
    pub y: f32,
    pub pulse: f32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PacketArrival {
    None,
    Handoff { to_bot_id: String, reason: String },
}

#[derive(Clone, Debug)]
pub struct ConduitPacket {
    pub id: u64,
    pub path: Vec<WorldPoint>,
    pub progress: f32,
    pub speed: f32,
    pub color: String,
    pub arrival: PacketArrival,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlaneArrival {
    None,
    Pylon(String),
}

#[derive(Clone, Debug)]
pub struct PaperPlane {
    pub id: u64,
    pub from: WorldPoint,
    pub to: WorldPoint,
    pub progress: f32,
    pub speed: f32,
    pub color: [u8; 4],
    pub arrival: PlaneArrival,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BubbleTone {
    Normal,
    Active,
    Warn,
    Crit,
    Ok,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SpeechBubble {
    pub text: String,
    pub width: f32,
    pub tone: BubbleTone,
    pub until_ms: f64,
}

#[derive(Clone, Debug)]
pub struct BotActor {
    pub bot_id: String,
    pub name: String,
    pub short_name: String,
    pub label_width: f32,
    pub desc: String,
    pub role: BotRole,
    pub avatar_id: String,
    pub palette: AvatarPalette,
    pub enabled: bool,

    pub x: f32,
    pub y: f32,
    pub waypoints: Vec<WorldPoint>,
    pub desk_x: f32,
    pub desk_y: f32,
    pub seat_x: f32,
    pub seat_y: f32,
    pub lounge_slot_id: Option<String>,
    pub lounge_kind: Option<LoungeKind>,
    pub facing: i8,
    pub state: ActorState,
    pub pending_run_start: bool,

    pub phase_offset: f32,
    pub walk_phase: f32,
    pub work_timer: f32,
    pub hold_timer: f32,
    pub has_attention: bool,
    pub last_status: Option<String>,
    pub last_summary: String,
    pub bubble: Option<SpeechBubble>,
    pub hovered: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StudioTheme {
    Dark,
    Light,
}

impl StudioTheme {
    pub fn is_light(self) -> bool {
        matches!(self, StudioTheme::Light)
    }
}
