// The flyout window: renders the view state and keeps the native window as tall as its content.
// Controls send intents; what they show always comes back from the core in the next view, so a
// write the Device refuses reverts by itself.

import { getVersion } from "@tauri-apps/api/app";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

import { bindText, figure, setAttr, setData, setText, setVar, suppressContextMenu } from "./dom";
import { onView, send, type Candidate, type StatsView, type ViewState } from "./view";

const panel = document.querySelector<HTMLElement>(".flyout")!;
const battery = document.querySelector<HTMLElement>(".battery")!;
const calibrate = document.querySelector<HTMLButtonElement>(".calibrate")!;
const calibrationLabel = calibrate.querySelector<HTMLElement>(".label")!;
const vibrationSwitch = document.querySelector<HTMLButtonElement>("[data-action=vibration]")!;
const delays = [...document.querySelectorAll<HTMLButtonElement>("[data-delay]")];
const reminder = document.querySelector<HTMLElement>(".reminder-wrap")!;
const titles = document.querySelector<HTMLElement>(".titles")!;
const notConnected = document.querySelector<HTMLElement>(".not-connected")!;
const connected = document.querySelector<HTMLElement>(".connected")!;
const connAction = document.querySelector<HTMLButtonElement>(".conn-action")!;
const picker = document.querySelector<HTMLUListElement>(".picker")!;
const disclose = document.querySelector<HTMLButtonElement>(".disclose")!;
const statsWrap = document.querySelector<HTMLElement>(".stats-wrap")!;
const stats = statsWrap.querySelector<HTMLElement>(".stats")!;
const week = document.querySelector<HTMLOListElement>(".week")!;
const home = document.querySelector<HTMLElement>(".page.home")!;
const settings = document.querySelector<HTMLElement>(".page.settings")!;
const appVersion = settings.querySelector<HTMLElement>(".app-version")!;
const gear = document.querySelector<HTMLButtonElement>(".gear")!;
const back = document.querySelector<HTMLButtonElement>(".back")!;
const startSwitch = document.querySelector<HTMLButtonElement>("[data-action=startWithWindows]")!;
const autoSwitch = document.querySelector<HTMLButtonElement>("[data-action=connectAutomatically]")!;
const forget = document.querySelector<HTMLButtonElement>(".forget")!;
const forgetQuestion = document.querySelector<HTMLElement>(".forget-question")!;
const cancelForget = document.querySelector<HTMLButtonElement>("[data-action=cancelForget]")!;
document.getElementById("badge")!.insertAdjacentHTML("afterbegin", figure(24));

/** The last view, for the controls' click handlers. */
let view: ViewState | null = null;

/** Whether Statistics are open. Only this window cares: collapsed at start, then as the user left
 *  it, for as long as the app runs. */
let statsOpen = false;

/** Which page shows: the flyout itself, or Settings over it. Back to the flyout whenever it opens. */
type Page = "home" | "settings";
let page: Page = "home";

/** Which segment holds the delay; -1 when the Device holds a value that isn't one of the four. */
function delayIndex(delay: number | null): number {
  return delays.findIndex((b) => Number(b.dataset.delay) === delay);
}

function render(v: ViewState): void {
  const previous = view;
  view = v;
  setData("conn", v.conn);
  const stage = stageOf(v);
  setData("stage", stage);
  // Just Connected, the last action stays in place (inert) until the Connected flyout has
  // readings to show, so nothing half-filled or empty flashes in between.
  connAction.disabled = v.action === "none";
  if (v.action !== "none") {
    setData("connAction", v.action);
    bindText("actionLabel", v.actionLabel);
  }
  renderPicker(v.candidates);
  // Moving between Connection states, the new message and controls fade in where the old ones
  // were, instead of being swapped in one hard frame.
  if (previous && (stageOf(previous) !== stage || (stage === "notConnected" && previous.conn !== v.conn))) {
    if (previous.title !== v.title) replay(titles, "swap");
    replay(stage === "connected" ? connected : notConnected, "swap");
  }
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

  renderStats(v.stats);
  renderSettings(v);

  bindText("indicatorAction", v.settings.indicatorShown ? "Hide floating indicator" : "Show floating indicator");
}

/** Today's share and the week's bars. They update live, even while closed, so opening shows the
 *  latest numbers at once. */
function renderStats(s: StatsView): void {
  // The first posture of the day swaps the empty-day line for the taller summary: while open, the
  // window follows that as smoothly as it follows opening.
  const { statsEmpty: wasEmpty, stage } = document.documentElement.dataset;
  if (statsOpen && stage === "connected" && page === "home" && wasEmpty !== undefined && wasEmpty !== String(s.empty)) {
    tweenWindow(STATS_SIZING, () => setData("statsEmpty", s.empty));
  } else {
    setData("statsEmpty", s.empty);
  }
  bindText("uprightPct", `${s.uprightPct}%`);
  bindText("uprightTime", s.upright);
  bindText("slouchTime", s.slouch);
  bindText("buzzes", s.buzzes);
  setVar("--today-upright", s.uprightShare.toFixed(4));
  setVar("--today-slouch", s.slouchShare.toFixed(4));
  setData("todaySplit", s.uprightShare > 0 && s.slouchShare > 0);

  if (week.children.length !== s.week.length) {
    week.replaceChildren(
      ...s.week.map((_, i) => {
        const day = document.createElement("li");
        day.style.setProperty("--i", String(i));
        day.innerHTML = '<span class="col" role="img"><span class="bar"><i class="s"></i><i class="u"></i></span></span><span class="day" aria-hidden="true"></span>';
        return day;
      }),
    );
  }
  const chart = chartHeight();
  for (const [i, d] of s.week.entries()) {
    const day = week.children[i] as HTMLElement;
    setData("empty", d.empty, day);
    setData("today", d.today, day);
    setVar("--height", d.height.toFixed(4), day);
    setVar("--upright-share", d.uprightShare.toFixed(4), day);
    setVar("--slouch-share", d.slouchShare.toFixed(4), day);
    // The gap between the parts only where both are tall enough to read as parts (3 px).
    setData("split", Math.min(d.uprightShare, d.slouchShare) * d.height * chart >= 3, day);
    setAttr(day.firstElementChild!, "aria-label", d.summary);
    setText(day.lastElementChild!, d.letter);
  }
}

/** The week chart's height in CSS pixels, as flyout.css sets it. */
let chart = 0;
function chartHeight(): number {
  chart ||= parseFloat(getComputedStyle(week).getPropertyValue("--chart-height"));
  return chart;
}

function setStatsOpen(open: boolean): void {
  tweenWindow(STATS_SIZING, () => {
    statsOpen = open;
    setData("statsOpen", open);
    disclose.setAttribute("aria-expanded", String(open));
    // Closed, it is out of reach for keyboard and screen reader too, not just out of sight.
    statsWrap.inert = !open;
    // Opening, the bars rise into place.
    if (open && !reducedMotion.matches) replay(week, "rising");
  });
}

/** The flyout's height with Statistics as they now are: the rest, plus them if open. */
function statsHeight(): number {
  const rest = panel.getBoundingClientRect().height - statsWrap.getBoundingClientRect().height;
  return rest + (statsOpen ? stats.offsetHeight : 0);
}

// ---- Settings ----

/** Forget was confirmed: the flyout comes back once the core has forgotten the GO 2, so it slides
 *  in already showing Not connected, and the window tweens to that height. */
let forgetting = false;

function renderSettings(v: ViewState): void {
  setAttr(startSwitch, "aria-checked", String(v.settings.startWithWindows));
  setAttr(autoSwitch, "aria-checked", String(v.settings.connectAutomatically));
  setData("remembered", v.settings.hasRememberedDevice);
  forget.disabled = !v.settings.hasRememberedDevice;
  if (!v.settings.hasRememberedDevice) {
    if (forgetting) {
      forgetting = false;
      showPage("home");
    } else {
      // Forgotten from elsewhere (the simulator, say): the question goes with it.
      askToForget(false);
    }
  }
}

/** Push Settings in from the gear, or go back to the flyout. The window follows the new page's
 *  height as it slides in. */
function showPage(next: Page, motion = true): void {
  if (next === page) return;
  const change = (): void => {
    page = next;
    setData("page", next);
    // The page out of sight is out of reach for keyboard and screen reader too.
    home.inert = next !== "home";
    settings.inert = next !== "settings";
    if (next === "home") setAskingToForget(false);
  };
  if (!motion) {
    setData("pageMotion", false);
    change();
    requestAnimationFrame(() => requestAnimationFrame(() => setData("pageMotion", true)));
    return;
  }
  tweenWindow(PAGE_SIZING, change);
  (next === "settings" ? back : gear).focus({ preventScroll: true });
}

/** The flyout's height with the current page in place. */
function pageHeight(): number {
  return (page === "home" ? home : settings).offsetHeight;
}

/** Forget this device… asks first: the question takes the button's place. Opening, Cancel takes
 *  focus, the safe choice; closing, focus goes back to the button if it was in the question. */
let askingToForget = false;
function askToForget(on: boolean): void {
  if (on === askingToForget) return;
  const hadFocus = forgetQuestion.contains(document.activeElement);
  if (page === "settings") tweenWindow(PAGE_SIZING, () => setAskingToForget(on));
  else setAskingToForget(on);
  if (on) cancelForget.focus({ preventScroll: true });
  else if (hadFocus) (forget.disabled ? back : forget).focus({ preventScroll: true });
}

function setAskingToForget(on: boolean): void {
  askingToForget = on;
  setData("askingToForget", on);
  forgetQuestion.inert = !on;
  forget.inert = on;
}

/** Which layout shows: the Connected flyout once it has readings, else the state's one action. */
function stageOf(v: ViewState): "connected" | "notConnected" {
  return v.conn === "connected" && v.mode !== "pending" ? "connected" : "notConnected";
}

/** The GO 2s to choose from, strongest first; rebuilt only when the list itself changes. */
let shownCandidates = "";
function renderPicker(candidates: Candidate[]): void {
  const key = JSON.stringify(candidates);
  if (key === shownCandidates) return;
  shownCandidates = key;
  picker.replaceChildren(
    ...candidates.map((c) => {
      const row = document.createElement("li");
      const pick = document.createElement("button");
      pick.className = "candidate";
      pick.dataset.pick = c.id;
      pick.setAttribute("aria-label", `${c.name}, ${c.signal}`);
      const name = document.createElement("span");
      name.className = "name";
      name.textContent = c.name;
      const bars = document.createElement("span");
      bars.className = "signal";
      bars.dataset.bars = String(c.bars);
      bars.setAttribute("aria-hidden", "true");
      bars.append(...[1, 2, 3].map(() => document.createElement("i")));
      pick.append(name, bars);
      row.append(pick);
      return row;
    }),
  );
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
  if (target.dataset.pick) {
    void send({ kind: "pick", value: target.dataset.pick });
    return;
  }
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
    case "statistics":
      setStatsOpen(!statsOpen);
      break;
    case "settings":
      showPage("settings");
      break;
    case "back":
      showPage("home");
      break;
    case "startWithWindows":
      void send({ kind: "setStartWithWindows", value: !view.settings.startWithWindows });
      break;
    case "connectAutomatically":
      void send({ kind: "setConnectAutomatically", value: !view.settings.connectAutomatically });
      break;
    case "forget":
      askToForget(true);
      break;
    case "cancelForget":
      askToForget(false);
      break;
    case "confirmForget":
      // Back to first run; the flyout returns showing Not connected, with Connect (renderSettings).
      forgetting = true;
      void send({ kind: "forget" });
      break;
    case "connAction":
      // The action's name is the intent it sends: connect, stopLooking or cancel.
      if (view.action !== "none") void send({ kind: view.action });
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
new ResizeObserver(() => {
  if (resizing === null) reportHeight();
}).observe(panel);

// Statistics opening, a page sliding in, the Forget question: these move the window, not just the
// content. Content that animates its own height runs a frame ahead of the window, which only
// follows over IPC, so the footer would be cut off all the way. Instead the window's height is
// tweened here, and meanwhile the page lays out to the window it actually has (data-sizing):
//   - "stats": the Statistics take whatever room the rest leaves, so header and footer stay whole
//     and in place on every frame;
//   - "page": the page sits at the top and the window reveals or trims its foot.
const reducedMotion = matchMedia("(prefers-reduced-motion: reduce)");
let resizing: number | null = null;
let ease: ((t: number) => number) | null = null;

/** How the page lays out while the window tweens, and the height it wants once `change` is made. */
interface Sizing {
  mode: "stats" | "page";
  height: () => number;
}
const STATS_SIZING: Sizing = { mode: "stats", height: statsHeight };
const PAGE_SIZING: Sizing = { mode: "page", height: pageHeight };

/** Make `change`, and tween the window to the height the page then wants. */
function tweenWindow(sizing: Sizing, change: () => void): void {
  if (resizing === null) {
    // The window's client area falls short of the height it is given (by its invisible frame);
    // laid out to the window, the page keeps that same shortfall so nothing shifts at either end.
    setVar("--clipped", `${Math.max(0, reported - innerHeight)}px`);
  } else {
    // Reversed midway: carry on from where the window is now.
    cancelAnimationFrame(resizing);
  }
  const from = panel.getBoundingClientRect().height;
  // From here the page follows the window, so the change can't push anything out of it.
  setData("sizing", sizing.mode);
  change();
  // Rounded up, as the page reports its height, so the hand-back at the end moves nothing.
  const to = Math.ceil(sizing.height());
  const finish = (): void => {
    stopResizing();
    reportHeight(true);
  };
  if (reducedMotion.matches || Math.abs(to - from) < 1) {
    finish();
    return;
  }
  ease ??= cssEase();
  const curve = ease;
  const duration = parseFloat(getComputedStyle(document.documentElement).getPropertyValue("--t-resize")) * 1000;
  const start = performance.now();
  const step = (now: number): void => {
    const t = Math.min(1, (now - start) / duration);
    const height = from + (to - from) * curve(t);
    reported = Math.ceil(height);
    void invoke("set_flyout_height", { height });
    if (t < 1) resizing = requestAnimationFrame(step);
    else finish();
  };
  resizing = requestAnimationFrame(step);
}

/** End a tween where it is and hand the height back to the content. */
function stopResizing(): void {
  if (resizing !== null) cancelAnimationFrame(resizing);
  resizing = null;
  setData("sizing", "content");
}

/** The panels' easing (`--ease` in tokens.css), so the window moves on the same curve as the CSS. */
function cssEase(): (t: number) => number {
  const css = getComputedStyle(document.documentElement).getPropertyValue("--ease");
  const [x1, y1, x2, y2] = (css.match(/-?[\d.]+/g) ?? ["0", "0", "1", "1"]).map(Number);
  const at = (a: number, b: number, s: number): number => 3 * a * s * (1 - s) ** 2 + 3 * b * s * s * (1 - s) + s ** 3;
  return (t) => {
    // Find the curve parameter whose x is t (bisection: x rises monotonically), then its y.
    let lo = 0;
    let hi = 1;
    for (let i = 0; i < 24; i++) {
      const mid = (lo + hi) / 2;
      if (at(x1, x2, mid) < t) lo = mid;
      else hi = mid;
    }
    return at(y1, y2, (lo + hi) / 2);
  };
}

// Replay the opening rise each time the flyout is shown, and re-measure: layout may have been
// throttled while the window was hidden.
void listen("flyout-shown", () => {
  stopResizing();
  showPage("home", false);
  reportHeight(true);
  replay(panel, "entering");
});

document.addEventListener("keydown", (e) => {
  if (e.key === "Escape") void invoke("hide_flyout");
});

suppressContextMenu();
void onView(render);

// The version you're running, at the foot of Settings: the same number the installer shows.
void getVersion().then((v) => setText(appVersion, `Desk Upright ${v}`));
