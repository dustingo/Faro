export type BotRole = "writer" | "engineer" | "scout";

export type ActorState =
  | "idle_nap"
  | "idle_coffee"
  | "idle_lounge"
  | "walking_idle"
  | "sleeping"
  | "to_desk"
  | "working"
  | "judging"
  | "notifying"
  | "celebrating"
  | "repairing";

export interface WorldPoint {
  x: number;
  y: number;
}

export interface AvatarPalette {
  coat: string;
  coatShade: string;
  scarf: string;
  scarfShade: string;
  accent: string;
  cheek: string;
}

export interface DeskSlot {
  botId: string;
  x: number;
  y: number;
  role: BotRole;
  chainUpstreamId: string | null;
}

export interface LoungeSlot {
  id: string;
  x: number;
  y: number;
  kind: "coffee" | "sofa" | "window";
}

export interface BeaconPylon {
  id: string;
  channel: string;
  label: string;
  color: string;
  x: number;
  y: number;
  pulse: number;
}

export interface ConduitPacket {
  id: number;
  path: WorldPoint[];
  progress: number;
  speed: number;
  color: string;
  onArrive?: () => void;
}

export interface PaperPlane {
  id: number;
  from: WorldPoint;
  to: WorldPoint;
  progress: number;
  speed: number;
  color: string;
  onArrive?: () => void;
}

export interface SpeechBubble {
  text: string;
  width: number;
  tone: "normal" | "active" | "warn" | "crit" | "ok";
  untilMs: number;
}

export interface BotActor {
  botId: string;
  name: string;
  shortName: string;
  labelWidth: number;
  desc: string;
  role: BotRole;
  avatarId: string;
  palette: AvatarPalette;
  enabled: boolean;

  x: number;
  y: number;
  waypoints: WorldPoint[];
  deskX: number;
  deskY: number;
  seatX: number;
  seatY: number;
  loungeSlotId: string | null;
  loungeKind: "coffee" | "sofa" | "window" | null;
  facing: -1 | 1;
  state: ActorState;
  pendingRunStart: boolean;

  phaseOffset: number;
  walkPhase: number;
  workTimer: number;
  holdTimer: number;
  hasAttention: boolean;
  lastStatus: string | null;
  lastSummary: string;
  bubble: SpeechBubble | null;
  hovered: boolean;
}
