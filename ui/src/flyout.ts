// The flyout window: renders the view state and keeps the native window as tall as its content.
// Controls send intents; what they show always comes back from the core in the next view, so a
// write the Device refuses reverts by itself.

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

import { bindText, figure, setData, setVar, suppressContextMenu } from "./dom";
import { onView, send, type ViewState } from "./view";

const panel = document.querySelector<HTMLElement>(".flyout")!;
const battery = document.querySelector<HTMLElement>(".battery")!;
const calibrate = document.querySelector<HTMLButtonElement>(".calibrate")!;
const calibrationLabel = calibrate.querySelector<HTMLElement>(".label")!;
const vibrationSwitch = document.querySelector<HTMLButtonElement>(".switch")!;
const delays = [...document.querySelectorAll<HTMLButtonElement>("[data-delay]")];
const reminder = document.querySelector<HTMLElement>(".reminder-wrap")!;
document.getElementById("badge")!.insertAdjacentHTML("afterbegin", figure(24));

/** The last view, for the controls' click handlers. */
let view: ViewState | null = null;

/** Which segment holds the delay; -1 when the Device holds a value that isn't one of the four. */
function delayIndex(delay: number | null): number {
  return delays.findIndex((b) => Number(b.dataset.delay) === delay);
}

function render(v: ViewState): void {
  const previous = view;
  view = v;
  setData("conn", v.conn);
  setData("mode", v.mode);
  setData("charging", v.charging);
  setData("battery", v.battery === null ? "none" : "known");
  setVar("--tilt", `${v.tilt.toFixed(1)}deg`);
  bindText("title", v.title);
  bindText("detail", v.detail);
  if (v.battery !== null) {
    setVar("--battery", `${v.battery}%`);
    bindText("battery", `${v.battery}%`);
    battery.setAttribute("aria-label", `Battery ${v.battery}%${v.charging ? ", charging" : ""}`);
  }

  // Calibration: the button runs the flow, and each count of the countdown lands with a tick.
  const c = v.calibration;
  setData("calibration", c.step);
  setData("calibrationBusy", c.busy);
  setData("calibrationPrimary", c.primary);
  calibrate.disabled = !c.enabled;
  bindText("calibrationLabel", c.label);
  bindText("calibrationHint", c.hint);
  if (previous && (previous.calibration.step !== c.step || previous.calibration.count !== c.count) && c.step !== "idle") {
    replay(calibrationLabel, "tick");
  }
  // Closed, it is out of reach for keyboard and screen reader too, not just out of sight.
  setData("reminder", v.reminder);
  reminder.inert = !v.reminder;

  // Vibration and its delay, as the Device holds them (or as just chosen, until it answers).
  setData("vibration", v.vibration === null ? "unknown" : v.vibration);
  vibrationSwitch.setAttribute("aria-checked", String(v.vibration === true));
  vibrationSwitch.disabled = v.vibration === null;
  bindText("vibrationNote", v.vibrationNote);
  const chosen = delayIndex(v.delay);
  setData("delayChosen", chosen >= 0);
  if (chosen >= 0) setVar("--delay-index", String(chosen));
  for (const [i, b] of delays.entries()) {
    b.setAttribute("aria-checked", String(i === chosen));
    b.disabled = v.vibration !== true;
    // One tab stop for the group: the chosen segment, or the first if none is.
    b.tabIndex = i === Math.max(chosen, 0) ? 0 : -1;
  }

  bindText("indicatorAction", v.settings.indicatorShown ? "Hide floating indicator" : "Show floating indicator");
}

/** Restart a one-shot animation class. */
function replay(el: HTMLElement, cls: string): void {
  el.classList.remove(cls);
  void el.offsetWidth; // A reflow, so removing and re-adding the class starts it again.
  el.classList.add(cls);
}

// ---- Controls ----

document.addEventListener("click", (e) => {
  const target = (e.target as Element).closest<HTMLButtonElement>("button");
  if (!target || target.disabled || !view) return;
  if (target.dataset.delay) {
    void send({ kind: "setDelay", value: Number(target.dataset.delay) });
    return;
  }
  switch (target.dataset.action) {
    case "calibrate":
      void send({ kind: "calibrate" });
      break;
    case "dismissReminder":
      void send({ kind: "dismissReminder" });
      break;
    case "vibration":
      void send({ kind: "setVibration", value: view.vibration !== true });
      break;
    case "indicator":
      void send({ kind: "setIndicatorShown", value: !view.settings.indicatorShown });
      break;
    case "disconnect":
      void send({ kind: "disconnect" });
      break;
  }
});

// The delay is a radio group: arrow keys move the choice, as in Windows' own segmented controls.
document.querySelector(".segmented")!.addEventListener("keydown", (e) => {
  const key = (e as KeyboardEvent).key;
  const step = key === "ArrowRight" || key === "ArrowDown" ? 1 : key === "ArrowLeft" || key === "ArrowUp" ? -1 : 0;
  if (!step || !view || view.vibration !== true) return;
  e.preventDefault();
  const at = delayIndex(view.delay);
  const next = delays[Math.min(delays.length - 1, Math.max(0, (at < 0 ? 0 : at) + step))];
  next.focus();
  void send({ kind: "setDelay", value: Number(next.dataset.delay) });
});

// ---- Window ----

// The native window follows the content's height in one move-and-resize (done in Rust).
let reported = 0;
function reportHeight(force = false): void {
  const height = Math.ceil(panel.getBoundingClientRect().height);
  if (height === reported && !force) return;
  reported = height;
  void invoke("set_flyout_height", { height });
}
new ResizeObserver(() => reportHeight()).observe(panel);

// Replay the opening rise each time the flyout is shown, and re-measure: layout may have been
// throttled while the window was hidden.
void listen("flyout-shown", () => {
  reportHeight(true);
  replay(panel, "entering");
});

document.addEventListener("keydown", (e) => {
  if (e.key === "Escape") void invoke("hide_flyout");
});

suppressContextMenu();
void onView(render);
