// The flyout window: renders the view state and keeps the native window as tall as its content.

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

import { bindText, figure, setData, setVar, suppressContextMenu } from "./dom";
import { onView, type ViewState } from "./view";

const panel = document.querySelector<HTMLElement>(".flyout")!;
const battery = document.querySelector<HTMLElement>(".battery")!;
document.getElementById("badge")!.insertAdjacentHTML("afterbegin", figure(24));

function render(v: ViewState): void {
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
}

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
  panel.classList.remove("entering");
  void panel.offsetWidth;
  panel.classList.add("entering");
});

document.addEventListener("keydown", (e) => {
  if (e.key === "Escape") void invoke("hide_flyout");
});

suppressContextMenu();
void onView(render);
