// The puck window: a disc in the Posture colour. Rust owns the window: it hit-tests the cursor,
// makes the rest of the window click-through and tells us when the pointer enters or leaves.

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

import { setData, suppressContextMenu } from "./dom";
import { onView, type ViewState } from "./view";

const pill = document.querySelector<HTMLElement>(".pill")!;

function render(v: ViewState): void {
  setData("mode", v.mode);
}

// Rust hit-tests the pill while the pointer is over it, so it needs the pill's expanded width.
let reported = 0;
function reportPill(): void {
  const width = Math.ceil(pill.scrollWidth);
  if (width === reported) return;
  reported = width;
  void invoke("set_puck_pill_width", { width });
}
new ResizeObserver(reportPill).observe(pill);

void listen<boolean>("puck-hover", (e) => setData("hover", e.payload));

// Dragging starts on the press itself, so the puck follows the pointer anywhere; Rust tells a
// click (which opens the flyout) from a drag when the button comes up.
document.addEventListener("mousedown", (e) => {
  if (e.button === 0) void invoke("puck_press");
});

suppressContextMenu();
void onView(render);
