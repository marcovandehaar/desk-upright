// The puck window (spec §7.1, §7.2): the face shows the state, the proximity ring the live lean,
// and a label slides out on hover or when the Device buzzes. Rust owns the window: it hit-tests the
// cursor, makes the rest of the window click-through and tells us when the pointer enters or leaves.

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

import { bindText, figure, setData, setVar, suppressContextMenu } from "./dom";
import { onView, type ViewState } from "./view";

const FACE = 56;

const pill = document.querySelector<HTMLElement>(".pill")!;
const labelText = document.querySelector<HTMLElement>(".label-text")!;
document.querySelector(".disc")!.insertAdjacentHTML("afterbegin", figure(26));

let hovering = false;
let buzzing = false;
/** The buzz count in the last view, to tell a new buzz; null until the first view. */
let lastBuzzCount: number | null = null;

function render(v: ViewState): void {
  setData("mode", v.mode);
  setData("ring", v.showRing);
  // A round cap would draw a dot for an empty ring.
  setData("ringEmpty", v.ringFill < 0.01);
  setData("over", v.overThreshold);
  setVar("--ring-fill", v.ringFill.toFixed(4));
  setVar("--ring-mark", v.ringMark.toFixed(4));
  setVar("--tilt", `${v.tilt.toFixed(1)}deg`);
  bindText("title", v.title);
  bindText("puckDetail", v.puckDetail);
  pill.setAttribute("aria-label", v.puckDetail ? `${v.title}. ${v.puckDetail}` : v.title);

  // A new buzz this session plays the shake; the first view only tells us where the count is.
  if (lastBuzzCount !== null && v.buzzCount > lastBuzzCount) shake();
  lastBuzzCount = v.buzzCount;
  buzzing = v.buzzing;
  syncExpanded();
}

/** The label is out while the pointer is over the puck, or while the Device buzzes. */
function syncExpanded(): void {
  setData("expanded", hovering || buzzing);
}

function shake(): void {
  pill.classList.remove("shake");
  void pill.offsetWidth; // Restart the animation if it's still playing.
  pill.classList.add("shake");
}
pill.addEventListener("animationend", () => pill.classList.remove("shake"));

// The label slides to its text's width. Rust hit-tests the expanded pill, so it needs that too.
let reported = 0;
function measureLabel(): void {
  const label = Math.ceil(labelText.offsetWidth);
  setVar("--label-w", `${label}px`);
  const width = FACE + label;
  if (width === reported) return;
  reported = width;
  void invoke("set_puck_pill_width", { width });
}
new ResizeObserver(measureLabel).observe(labelText);

void listen<boolean>("puck-hover", (e) => {
  hovering = e.payload;
  syncExpanded();
});

// Dragging starts on the press itself, so the puck follows the pointer anywhere; Rust tells a
// click (which opens the flyout) from a drag when the button comes up.
document.addEventListener("mousedown", (e) => {
  if (e.button === 0) void invoke("puck_press");
});

suppressContextMenu();
void onView(render);
