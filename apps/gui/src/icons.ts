import inkBlue from "./avatars/01-ink-blue.webp";
import warmTerracotta from "./avatars/02-warm-terracotta.webp";
import silverLilac from "./avatars/03-silver-lilac.webp";
import tealNight from "./avatars/04-teal-night.webp";
import roseNoon from "./avatars/05-rose-noon.webp";
import goldenHour from "./avatars/06-golden-hour.webp";
import softSage from "./avatars/07-soft-sage.webp";
import plumDusk from "./avatars/08-plum-dusk.webp";

export function icon(name: IconName, size = 16): string {
  const s = String(size);
  const paths: Record<IconName, string> = {
    radar: `<circle cx="12" cy="12" r="9"/><path d="M12 12 17.5 6.5"/><circle cx="12" cy="12" r="4.5"/><circle cx="12" cy="12" r="1.2" fill="currentColor" stroke="none"/>`,
    faro: `<path d="M6 3v18" stroke-width="2.6"/><path d="M6 3h9" stroke-width="2.6"/><path d="M6 11h5.5" stroke-width="2.6"/><circle cx="15.5" cy="13.5" r="2.6" fill="currentColor" stroke="none"/>`,
    shield: `<path d="M12 3 4.5 6.2v5.4c0 4.6 3.2 8.7 7.5 9.9 4.3-1.2 7.5-5.3 7.5-9.9V6.2L12 3z"/><path d="M12 8.5v4"/><circle cx="12" cy="15.5" r="0.8" fill="currentColor" stroke="none"/>`,
    rss: `<path d="M5 19a1.5 1.5 0 1 0 0-3 1.5 1.5 0 0 0 0 3z" fill="currentColor" stroke="none"/><path d="M4 11a9 9 0 0 1 9 9"/><path d="M4 5a15 15 0 0 1 15 15"/>`,
    activity: `<path d="M3 12h4l3-7 4 14 3-7h4"/>`,
    import: `<path d="M12 3v12"/><path d="m7.5 10.5 4.5 4.5 4.5-4.5"/><path d="M4 17.5v2A1.5 1.5 0 0 0 5.5 21h13a1.5 1.5 0 0 0 1.5-1.5v-2"/>`,
    spark: `<path d="M12 3l1.9 5.1L19 10l-5.1 1.9L12 17l-1.9-5.1L5 10l5.1-1.9L12 3z"/>`,
    plus: `<path d="M12 5v14"/><path d="M5 12h14"/>`,
    play: `<path d="M7 5.5v13l11-6.5-11-6.5z" fill="currentColor" stroke="none"/>`,
    square: `<rect x="6.5" y="6.5" width="11" height="11" rx="2" fill="currentColor" stroke="none"/>`,
    clock: `<circle cx="12" cy="12" r="9"/><path d="M12 7v5l3.5 2"/>`,
    globe: `<circle cx="12" cy="12" r="9"/><path d="M3.5 12h17"/><path d="M12 3a13.5 13.5 0 0 1 0 18"/><path d="M12 3a13.5 13.5 0 0 0 0 18"/>`,
    folder: `<path d="M3.5 7.5A1.5 1.5 0 0 1 5 6h4l2 2h8a1.5 1.5 0 0 1 1.5 1.5v8.5A1.5 1.5 0 0 1 19 19.5H5a1.5 1.5 0 0 1-1.5-1.5v-10.5z"/>`,
    copy: `<rect x="9" y="9" width="11" height="11" rx="2"/><path d="M5 15H4.5A1.5 1.5 0 0 1 3 13.5v-9A1.5 1.5 0 0 1 4.5 3h9A1.5 1.5 0 0 1 15 4.5V5"/>`,
    sun: `<circle cx="12" cy="12" r="4"/><path d="M12 2v2"/><path d="M12 20v2"/><path d="m4.9 4.9 1.4 1.4"/><path d="m17.7 17.7 1.4 1.4"/><path d="M2 12h2"/><path d="M20 12h2"/><path d="m4.9 19.1 1.4-1.4"/><path d="m17.7 6.3 1.4-1.4"/>`,
    moon: `<path d="M19.5 14.5A8 8 0 0 1 9.5 4.5a8 8 0 1 0 10 10z"/>`,
    check: `<path d="m5.5 12.5 4 4 9-9"/>`,
    x: `<path d="M6 6l12 12"/><path d="M18 6 6 18"/>`,
    trash: `<path d="M4 7h16"/><path d="M9.5 7V4.5h5V7"/><path d="M6.5 7l1 12.5a1.5 1.5 0 0 0 1.5 1.5h6a1.5 1.5 0 0 0 1.5-1.5L17.5 7"/>`,
    external: `<path d="M14 4h6v6"/><path d="M10 14 20 4"/><path d="M19 14v5a1.5 1.5 0 0 1-1.5 1.5h-12A1.5 1.5 0 0 1 4 19.5v-12A1.5 1.5 0 0 1 5.5 6H11"/>`,
    chevronDown: `<path d="m6 9 6 6 6-6"/>`,
    chevronRight: `<path d="m9 6 6 6-6 6"/>`,
    chevronLeft: `<path d="m15 6-6 6 6 6"/>`,
    search: `<circle cx="11" cy="11" r="7"/><path d="m20 20-3.5-3.5"/>`,
    bell: `<path d="M6.5 16.5h11l-1.2-2.2V10a4.3 4.3 0 1 0-8.6 0v4.3l-1.2 2.2z"/><path d="M10 19a2 2 0 0 0 4 0"/>`,
    panelRight: `<rect x="3" y="4" width="18" height="16" rx="2"/><path d="M15 4v16"/>`,
    fileText: `<path d="M14 3.5H7A1.5 1.5 0 0 0 5.5 5v14A1.5 1.5 0 0 0 7 20.5h10a1.5 1.5 0 0 0 1.5-1.5V8L14 3.5z"/><path d="M14 3.5V8h4.5"/><path d="M9 12.5h6"/><path d="M9 16h4"/>`,
    sliders: `<path d="M4 7h4"/><path d="M12 7h8"/><circle cx="10" cy="7" r="2"/><path d="M4 17h10"/><path d="M18 17h2"/><circle cx="16" cy="17" r="2"/>`,
    history: `<path d="M3.5 12a8.5 8.5 0 1 0 2.5-6"/><path d="M3.5 3.5v4h4"/><path d="M12 7.5V12l3 2"/>`,
    plug: `<path d="M9 7V3"/><path d="M15 7V3"/><path d="M7 7h10v4a5 5 0 0 1-10 0V7z"/><path d="M12 16v5"/>`,
  };
  return `<svg width="${s}" height="${s}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${paths[name]}</svg>`;
}

export type IconName =
  | "radar"
  | "faro"
  | "shield"
  | "rss"
  | "activity"
  | "import"
  | "spark"
  | "plus"
  | "play"
  | "square"
  | "clock"
  | "globe"
  | "folder"
  | "copy"
  | "sun"
  | "moon"
  | "check"
  | "x"
  | "trash"
  | "external"
  | "chevronDown"
  | "chevronRight"
  | "chevronLeft"
  | "search"
  | "bell"
  | "panelRight"
  | "fileText"
  | "sliders"
  | "history"
  | "plug";

export function botTypeIconName(botType: string): IconName {
  switch (botType) {
    case "faro":
    case "radar":
    case "sentinel":
      return "shield";
    case "rss_digest":
    case "rss":
      return "rss";
    case "http_monitor":
      return "activity";
    case "ai_brief":
      return "spark";
    case "custom":
      return "sliders";
    default:
      return "radar";
  }
}

export function botTypeLabel(botType: string): string {
  switch (botType) {
    case "vuln_radar":
    case "faro":
    case "radar":
    case "sentinel":
      return "高危漏洞雷达";
    case "rss_digest":
    case "rss":
      return "RSS 资讯订阅";
    case "http_monitor":
      return "接口站点巡检";
    case "ai_brief":
      return "AI 定时简报";
    case "cli_task":
      return "CLI 工具编排";
    case "agent_task":
      return "Agent 推理任务";
    case "custom":
      return "自定义";
    default:
      return botType;
  }
}

type BotAvatarDef = {
  id: string;
  legacyId: string;
  label: string;
  image: string;
};

export const BOT_AVATARS: BotAvatarDef[] = [
  { id: "ink-blue", legacyId: "owl", label: "靛蓝", image: inkBlue },
  { id: "warm-terracotta", legacyId: "fox", label: "赭橙", image: warmTerracotta },
  { id: "silver-lilac", legacyId: "bot", label: "银紫", image: silverLilac },
  { id: "teal-night", legacyId: "cat", label: "墨绿", image: tealNight },
  { id: "rose-noon", legacyId: "shiba", label: "珊瑚粉", image: roseNoon },
  { id: "golden-hour", legacyId: "bunny", label: "琥珀金", image: goldenHour },
  { id: "soft-sage", legacyId: "bear", label: "浅绿", image: softSage },
  { id: "plum-dusk", legacyId: "panda", label: "暮紫", image: plumDusk },
];

export function resolveAvatarDef(avatarId?: string): BotAvatarDef {
  const id = avatarId?.trim();
  return BOT_AVATARS.find((avatar) => avatar.id === id || avatar.legacyId === id) ?? BOT_AVATARS[0];
}

export function renderBotAvatar(avatarId: string | undefined, size = 28): string {
  const avatar = resolveAvatarDef(avatarId);
  return `<span class="bot-avatar" style="width:${size}px;height:${size}px" title="${avatar.label}"><img src="${avatar.image}" alt=""></span>`;
}
