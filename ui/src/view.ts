// The view state pushed from Rust (core `view::ViewState`, serialised camelCase), and the few
// ways a window talks back. Windows only render this; every decision is made in the core.

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

export type Conn =
  | "notConnected"
  | "notFound"
  | "searching"
  | "picking"
  | "looking"
  | "connecting"
  | "reconnecting"
  | "connected";

export type Mode =
  | "off"
  | "looking"
  | "pending"
  | "upright"
  | "slouching"
  | "notWorn"
  | "charging"
  | "calibrating"
  | "notCalibrated";

export interface CalibrationView {
  step: "idle" | "countdown" | "calibrating" | "done" | "failed";
  count: number;
  label: string;
  hint: string;
  primary: boolean;
  enabled: boolean;
  /** The flow is running (countdown, Calibrating, Calibrated). */
  busy: boolean;
}

export interface WeekDay {
  letter: string;
  /** The bar in words, for screen readers. */
  summary: string;
  /** The bar's height, as a fraction of the chart's. */
  height: number;
  /** How the bar splits into Upright (below) and Slouching (above), as fractions of it. */
  uprightShare: number;
  slouchShare: number;
  /** Nothing recorded that day. */
  empty: boolean;
  today: boolean;
}

export interface StatsView {
  empty: boolean;
  uprightPct: number;
  upright: string;
  slouch: string;
  /** The ratio bar: today's time split into Upright and Slouching, as fractions. */
  uprightShare: number;
  slouchShare: number;
  buzzes: string;
  week: WeekDay[];
}

export interface Candidate {
  id: string;
  name: string;
  /** 1–3 signal bars. */
  bars: number;
  /** The bars in words, for screen readers. */
  signal: string;
}

export interface SettingsView {
  startWithWindows: boolean;
  connectAutomatically: boolean;
  indicatorShown: boolean;
  hasRememberedDevice: boolean;
}

export interface ViewState {
  conn: Conn;
  mode: Mode;
  title: string;
  detail: string;
  puckDetail: string;
  puckVisible: boolean;
  trayTooltip: string;
  /** Proximity ring fill, 0..1 of the circle. */
  ringFill: number;
  /** Where the Slouching threshold's tick sits on the ring, 0..1 of the circle. */
  ringMark: number;
  tilt: number;
  overThreshold: boolean;
  showRing: boolean;
  battery: number | null;
  charging: boolean;
  calibration: CalibrationView;
  reminder: boolean;
  vibration: boolean | null;
  delay: number | null;
  vibrationNote: string;
  buzzing: boolean;
  buzzCount: number;
  stats: StatsView;
  candidates: Candidate[];
  settings: SettingsView;
  /** The single action offered while not Connected; its value is also the intent it sends. */
  action: "connect" | "stopLooking" | "cancel" | "none";
  /** Its button text: "Connect", "Try again", "Stop looking", "Cancel". */
  actionLabel: string;
}

/** What the user asks for; mirrors core `runtime::Intent` (`{kind, value}`). */
export type Intent =
  | { kind: "connect" }
  | { kind: "disconnect" }
  | { kind: "stopLooking" }
  | { kind: "cancel" }
  | { kind: "pick"; value: string }
  | { kind: "forget" }
  | { kind: "calibrate" }
  | { kind: "dismissReminder" }
  | { kind: "setVibration"; value: boolean }
  | { kind: "setDelay"; value: number }
  | { kind: "setStartWithWindows"; value: boolean }
  | { kind: "setConnectAutomatically"; value: boolean }
  | { kind: "setIndicatorShown"; value: boolean }
  | { kind: "setPuckPosition"; value: [number, number] }
  | { kind: "quit" };

export function send(intent: Intent): Promise<void> {
  return invoke("intent", { intent });
}

/**
 * Call `render` with the current view state now, and again every time it changes. Subscribes
 * before asking for the current state, so no update can fall between the two.
 */
export async function onView(render: (v: ViewState) => void): Promise<void> {
  let seen = false;
  await listen<ViewState>("view", (e) => {
    seen = true;
    render(e.payload);
  });
  const current = await invoke<ViewState | null>("current_view");
  if (current && !seen) render(current);
}
