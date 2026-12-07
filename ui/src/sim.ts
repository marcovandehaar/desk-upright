// The simulator control window (`--simulate` only): buttons, switches and sliders that drive the
// simulated Device, plus its live status next to what Desk Upright currently shows.

import { invoke } from "@tauri-apps/api/core";

import { bindText, setData, setVar } from "./dom";
import { onView, send } from "./view";

/** Mirrors core `sim::SimStatus`. */
interface SimStatus {
  angle: number;
  upright: number;
  threshold: number;
  walk: boolean;
  charging: boolean;
  worn: boolean;
  phoneHolds: boolean;
  secondDevice: boolean;
  failWrites: boolean;
  battery: number;
  posture: "upright" | "slouching" | "buzzing";
  calibration: "notCalibrated" | "calibrating" | "calibrated";
  vibration: boolean;
  delay: number;
  advertising: boolean;
  connected: boolean;
}

/** Mirrors core `sim::SimControl` (`{kind, value}`). */
type SimControl =
  | { kind: "sit" }
  | { kind: "slouch" }
  | { kind: "walk"; value: boolean }
  | { kind: "lean"; value: number }
  | { kind: "charger"; value: boolean }
  | { kind: "drop" }
  | { kind: "phoneHolds"; value: boolean }
  | { kind: "worn"; value: boolean }
  | { kind: "battery"; value: number }
  | { kind: "secondDevice"; value: boolean }
  | { kind: "failWrites"; value: boolean };

const control = (c: SimControl) => invoke("sim_control", { control: c });

// ---- Controls ----

for (const b of document.querySelectorAll<HTMLButtonElement>("[data-control]")) {
  const kind = b.dataset.control as "sit" | "slouch" | "drop";
  b.addEventListener("click", () => void control({ kind }));
}

// Back to first run, as Settings' "Forget this device…" does, so first connect and the picker
// can be tried again.
document.querySelector("[data-forget]")!.addEventListener("click", () => void send({ kind: "forget" }));

type ToggleKind = "walk" | "worn" | "charger" | "phoneHolds" | "secondDevice" | "failWrites";
const toggles = new Map<ToggleKind, HTMLInputElement>();
for (const t of document.querySelectorAll<HTMLInputElement>("[data-toggle]")) {
  const kind = t.dataset.toggle as ToggleKind;
  toggles.set(kind, t);
  t.addEventListener("change", () => void control({ kind, value: t.checked }));
}

const lean = document.querySelector<HTMLInputElement>('[data-slider="lean"]')!;
lean.addEventListener("input", () => {
  bindText("lean", degrees(Number(lean.value)));
  void control({ kind: "lean", value: Number(lean.value) });
});

const battery = document.querySelector<HTMLInputElement>('[data-slider="battery"]')!;
battery.addEventListener("input", () => {
  bindText("batteryValue", `${battery.value}%`);
  void control({ kind: "battery", value: Number(battery.value) });
});

// ---- Status ----

function degrees(d: number): string {
  return `${d > 0 ? "+" : ""}${d.toFixed(1)}°`;
}

const POSTURE = { upright: "Upright", slouching: "Slouching", buzzing: "Slouching, buzzing" } as const;
const CALIBRATION = { notCalibrated: "Not calibrated", calibrating: "Calibrating…", calibrated: "Calibrated" } as const;

/** The gauge spans from 10° below upright to 25° past the threshold. */
function gaugePosition(s: SimStatus, angle: number): string {
  const from = s.upright - 10;
  const to = s.threshold + 25;
  return `${(Math.min(1, Math.max(0, (angle - from) / (to - from))) * 100).toFixed(2)}%`;
}

function renderStatus(s: SimStatus): void {
  bindText("connection", s.connected ? "Connected" : s.advertising ? "Advertising" : "Not advertising");
  bindText("posture", POSTURE[s.posture]);
  bindText("calibration", CALIBRATION[s.calibration]);
  bindText("angle", `${s.angle.toFixed(1)}°  (upright ${s.upright.toFixed(1)}°, slouch past ${s.threshold.toFixed(1)}°)`);
  bindText("charging", s.charging ? "On the charger" : "Off the charger");
  bindText("battery", `${s.battery}%`);
  bindText("vibration", s.vibration ? `On, after ${s.delay} s` : "Off");

  setVar("--at-needle", gaugePosition(s, s.angle));
  setVar("--at-upright", gaugePosition(s, s.upright));
  setVar("--at-threshold", gaugePosition(s, s.threshold));
  setData("posture", s.posture);

  // Follow the Device, except for a control the pointer is holding right now. The Lean slider
  // keeps the lean the user chose; it is dimmed while the random walk drives the angle instead.
  setData("walk", s.walk);
  const state: Record<ToggleKind, boolean> = {
    walk: s.walk,
    worn: s.worn,
    charger: s.charging,
    phoneHolds: s.phoneHolds,
    secondDevice: s.secondDevice,
    failWrites: s.failWrites,
  };
  for (const [kind, el] of toggles) {
    if (held !== el) el.checked = state[kind];
  }
  if (held !== battery) {
    battery.value = String(s.battery);
    bindText("batteryValue", `${s.battery}%`);
  }
}

/** The control under a pressed pointer, if any: polling mustn't move it under the user's hand. */
let held: Element | null = null;
document.addEventListener("pointerdown", (e) => {
  held = (e.target as Element).closest("input");
});
document.addEventListener("pointerup", () => (held = null));
document.addEventListener("pointercancel", () => (held = null));

// Poll ten times a second while the window is visible.
let timer: number | undefined;
function poll(): void {
  void invoke<SimStatus>("sim_status").then(renderStatus);
}
function setPolling(): void {
  window.clearInterval(timer);
  timer = undefined;
  if (!document.hidden) {
    poll();
    timer = window.setInterval(poll, 100);
  }
}
document.addEventListener("visibilitychange", setPolling);
setPolling();

void onView((v) => {
  bindText("title", v.title);
  bindText("detail", v.detail);
});
