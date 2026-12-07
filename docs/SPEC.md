# Desk Upright — build spec (v1)

Desk Upright is a small Windows desktop companion for the **Upright GO 2** posture trainer. It shows your posture in a calm, always-visible indicator while you work, so you don't need the phone app at your desk.

This spec is the outcome of the planning map [Upright GO 2 desktop client](https://github.com/marcovandehaar/desk-upright/issues/1). Each section links the ticket that holds the reasoning. Vocabulary follows [GLOSSARY.md](../GLOSSARY.md): Device, Connection, Disconnect, Remembered Device, Looking, Posture, Posture angle, Calibration, Vibration, Vibration delay, Indicator, Statistics, Not worn.

---

## 1. Scope

**In v1**
- Connect to the GO 2, Disconnect from it, and reconnect automatically.
- An always-visible red/green posture **Indicator**: a floating puck plus a tray icon.
- **Calibration**, **Vibration** on/off, and **Vibration delay**.
- Battery and charging display.
- **Statistics** on request.
- A small **Settings** view.
- A per-user **installer** (NSIS, no administrator rights) that upgrades in place (§10).

**Out of scope** (see the map for the reasoning)
- Desktop notifications. The Device's Vibration is the alert.
- Vibration pattern and strength, posture sensitivity, MSK mode, deep sleep, clearing history. These stay with the phone app.
- Device offline-history sync. Statistics cover only what Desk Upright saw live.
- Code signing and distribution.
- Non-Windows builds. They are not precluded: no Windows-only assumptions in the core.

**Quality bar:** every piece of UI must feel like a **first-party Apple app**, visually and in how it behaves, even on Windows. That means restraint, precise typography and spacing, short purposeful motion, no flicker, and no rough state (connecting, errors, empty statistics).

**Naming:** the app is **Desk Upright**. "Upright GO 2" refers only to the Device. The README carries a non-affiliation notice: "Upright GO" is a trademark of Upright Technologies / DarioHealth.

## 2. Stack

| Layer | Choice | Source |
|---|---|---|
| App shell | **Tauri 2.13** (Rust core + WebView2 UI) | [#2](https://github.com/marcovandehaar/desk-upright/issues/2) |
| Bluetooth LE | **btleplug 0.13.5** on tokio (`tauri::async_runtime`), called from the Rust core, **not** `tauri-plugin-blec` | [#2](https://github.com/marcovandehaar/desk-upright/issues/2), verified in [#9](https://github.com/marcovandehaar/desk-upright/issues/9) |
| UI | **Plain TypeScript + Vite, no framework.** Views render one view-state object pushed from Rust; state goes into `data-*` attributes and CSS variables, as in the prototype | Q38 |
| Toolchain | Rust stable (MSVC), VS 2026 "Desktop development with C++" | [#9](https://github.com/marcovandehaar/desk-upright/issues/9) |

Python + bleak was the fallback. It isn't needed: in-process Disconnect works with btleplug.

## 3. Architecture

The Rust core owns all logic. The UI only renders and sends user intents.

```
            ┌──────────────── Rust core ────────────────────────────────┐
 Device ◄──►│ Device seam ─► Connection manager ─► Posture engine ─┐    │
  (BLE)     │  (real | sim |    (lifecycle §5)      (§6)           ├─► View state ──► UI (puck, flyout, settings)
            │   replay)                                            │    │            tray icon
            │                     Statistics store (§9) ◄──────────┘    │
            │                     Settings store (§10)                  │
            └───────────────────────────────────────────────────────────┘
```

- **Device seam** (Q37): one interface for connect/disconnect, an event stream (Posture, Posture angle, buzz, battery, charging, Calibration state), and commands (calibrate, set Vibration, set delay). It has three implementations:
  - **Real**: btleplug, per §4.
  - **Simulated**: started with `--simulate`. A random walk plus a small dev control surface for slouch, sit, charger, drop, phone-holds-the-Device and not worn. It mimics 1.7 s Calibration and threshold changes.
  - **Replay**: feeds recorded probe logs ([prototype/ble-spike `probe-logs/`](https://github.com/marcovandehaar/desk-upright/tree/prototype/ble-spike/prototypes/ble-spike/probe-logs)) for automated tests.
- **Connection manager**: the lifecycle state machine in §5.
- **Posture engine**: debounce, Not worn, the Calibration flow, buzz detection, lean progress and Statistics accounting (§6, §9). It is pure logic over the event stream and fully testable with replay and simulated Devices.
- **View state**: one serialisable object (mode, texts, progress, battery, settings, statistics) emitted to the UI whenever it changes. Posture-angle-driven fields are throttled to **≤ 30 Hz**; the Device sends 64 Hz.

Port knowledge from the HA integration [nhazdun/HA-Upright-Go-2-BLE](https://github.com/nhazdun/HA-Upright-Go-2-BLE) (MIT). Keep its copyright notice with any substantially ported code.

## 4. Device protocol (the subset we use)

Sources: [#3 protocol research](https://github.com/marcovandehaar/desk-upright/blob/research/go2-protocol-subset/research/go2-protocol-subset.md), corrected by observations on a real Device in [#10](https://github.com/marcovandehaar/desk-upright/issues/10) (firmware `B 2.6.7`). All UUIDs are 16-bit on the base `0000XXXX-0000-1000-8000-00805f9b34fb`. All writes are with response. Multi-byte values are little-endian. Angles are int16 in **tenths of a degree**.

| Char | Use | Props | Payload |
|---|---|---|---|
| — | **Find** | — | Advertised local name starts with `UprightGO2` (also accept `UprightGOS`; skip `…DFU`). A connected Device does **not** advertise. No pairing needed. |
| `bac3` | **Posture** | R, N | 3 bytes. Byte 0: `0` Upright, `1` Slouching, **`2` buzzing**. `[02,01,01]` arrives exactly at slouch start + delay. Chatters near the threshold. |
| `bac4` | **Posture angle** | R, N | 3 × int16 at ~**64 Hz**. **[0] absolute forward tilt**: Posture is judged on this alone; it increases leaning forward. [1] and [2] are sideways/twist, relative to Calibration. Leaning back or sideways never counts as Slouching. |
| `bac1` | **Calibrate** | W | Write `[0x00]`. The Device does **not** buzz. |
| `bac2` | **Calibration state** | R, N | 12 bytes. Byte 0: `00` not calibrated (also while charging), `01` calibrating, `02` calibrated. When `02`: int16 @1 **upright angle**, @3 **Slouching threshold** (= upright + 15.0°), @5 **lower bound** (= upright − 18.0°), byte 7 = 0, int16 @8/@10 = angles [1]/[2] at Calibration. Goes `00 → 01 → 02` about 1.7 s after the write. |
| `bab5` | **Vibration** | R, W, N | Write `[m, m]` with `m = 0` **On**, `1` Off. It must be 2 bytes. |
| `bab2` | **Vibration delay** | R, W | **15-byte** block. Read it, change bytes 1–2 (uint16 = seconds × 10), write all 15 back. Offer only **5 / 15 / 30 / 60 s**; the default is 15. |
| `bad1` | **Battery** | R, N | Byte 0 index: `0` unknown, `1` 0 %, `n` → (n − 2) × 10 %. A full battery reads 12. Ignore a `0` right after connecting. |
| `bad2` | **Charging** | R, N | Byte 0: `0` off the charger, `1` charging, `2` full but docked. Treat 1 and 2 as **on the charger**. It notifies instantly; ignore bytes 3–5. |
| `bab3` | General settings | R | Byte 3 = mode (`01` Posture). Read only, for diagnostics. |

**On the charger** the link stays up and the angle keeps streaming. The Device reports Upright, and `bac2` drops to `00` until it is removed, then returns to `02` with the same values.

**Reliability rules**
- After discovery, require `bac2`, `bac3`, `bac4`, `bad1` and `bad2`; if any is missing, disconnect and reconnect once. btleplug already discovers services uncached.
- Every GATT operation gets a **10 s deadline**.
- **10 s with no notification** while Connected and off the charger is treated as a dropped Connection (§5).

## 5. Connection lifecycle

Decided in [What is the Connection lifecycle?](https://github.com/marcovandehaar/desk-upright/issues/6) and hardware-verified in [#9](https://github.com/marcovandehaar/desk-upright/issues/9).

| State | Entered when | Puck | Tray dot | Flyout offers |
|---|---|---|---|---|
| **Not connected** | first run, or after **Disconnect** or **Stop looking** | **hidden** | hollow grey | **Connect** |
| **Looking** | at startup (if Connect automatically is on), or when Reconnecting fails | grey, hollow | hollow, breathing | "Looking for your GO 2", **Stop looking** |
| **Connecting** | the Remembered Device advertises: connect → discover → subscribe (~2–4 s) | spinning arc | breathing | **Cancel** |
| **Connected** | sub-states in §7 | coloured | coloured | everything |
| **Reconnecting** | link dropped, PC resumed from sleep, or 10 s of silence; one immediate attempt | spinning arc | breathing | **Cancel** |

- **First connect:** take the first GO 2 found. Show a picker (name plus signal strength) only if several are in range. It becomes the **Remembered Device**, stored by its btleplug `PeripheralId` (the Bluetooth address on Windows; the serial is unprogrammed). **Forget this device…** (Settings) returns to first run.
- **Looking has no time limit.** A Device that is switched off, out of range or held by the phone app does not advertise, and all three look the same. Connect as soon as it advertises. Only Disconnect or Stop looking ends Looking, and nothing reconnects until the user presses Connect.
- **Disconnect** releases the Device in-process: btleplug `disconnect()`. The link drops in ~0.01 s and the Device is free ~4 s later. The app keeps running.
- **Dropped connection:** Reconnecting (one attempt), then Looking. There is no backoff loop.
- **Statistics** never count Reconnecting or Looking gaps.
- **Quit** disconnects cleanly, then exits. Only one copy of the app runs at a time.

## 6. Posture engine

- **Debounce:** a raw `bac3` Posture change must hold **3 s** before the shown Posture changes. Back-date the change to when the raw change began, for Statistics.
- **Not worn** ([#7](https://github.com/marcovandehaar/desk-upright/issues/7)): angle [0] more than **35° past the threshold**, or below the **lower bound**, both from `bac2`. Then the Device is neither Upright nor Slouching. This needs `bac2` = `02`.
- **Lean progress** for the ring: `clamp((angle0 − upright) / (threshold − upright), 0, 4/3)` from `bac2`: 1 at the threshold, where the ring's tick sits (¾ of the circle), and a third of the span again past it. The ring follows the **raw** angle (instant); the disc colour follows the **debounced** Posture.
- **Buzz:** when `bac3` byte 0 becomes `2`, show "Buzzing" briefly, play the puck shake and count one buzz. The "Buzz in N s" countdown before it is computed as raw slouch start + delay, and only shown while Vibration is on.
- **Calibration flow** (Q8, Q18, [#10](https://github.com/marcovandehaar/desk-upright/issues/10)):
  1. Calibrate (or Recalibrate) is pressed.
  2. A **3-2-1 countdown**, "Sit upright… 3".
  3. Write `bac1`.
  4. While `bac2` = `01`: "Calibrating…" with a progress bar (~1.7 s).
  5. When `bac2` = `02`: "✓ Calibrated", then back to normal.
  - The Indicator **holds still** during steps 3–5, because the angle reads garbage while calibrating.
  - If `02` hasn't arrived 5 s after the write, show "Calibration didn't finish. Try again." *(spec default)*.
  - Available when Connected and off the charger, **including when Not worn**, so a bad Calibration can always be fixed.
- **Recalibrate reminder** (Q26): after the Device **comes off the charger**, show a subtle "Recalibrate?" on the puck label and the flyout until the user recalibrates, or dismisses it with one click. Show **Not calibrated** only when `bac2` = `00` while off the charger.

## 7. Indicator and flyout

Variant A from [What do the Indicator and panel look like?](https://github.com/marcovandehaar/desk-upright/issues/5). The prototype (`indicator-prototype.html?variant=A` on branch [prototype/indicator-panel](https://github.com/marcovandehaar/desk-upright/blob/prototype/indicator-panel/prototypes/indicator/indicator-prototype.html)) is the visual reference. Rebuild it properly rather than copying it.

### 7.1 Puck (floating indicator)
- **Size and placement:** 56 px, always on top, no taskbar entry, never takes focus. Draggable anywhere: `mousedown` → `start_dragging()` (from Rust), and a press that didn't move the window is a click, which opens the flyout. The default position is top-right; the position is remembered in physical pixels, saved when a drag ends.
- **Disc:** in the Posture colour, with a seated-figure glyph whose torso leans by angle [0] relative to the upright angle.
- **Ring:** the **proximity ring** fills by lean progress (§6). A small tick marks the threshold. It turns red the moment the raw angle crosses the threshold.
- **Hover:** a label slides out to the left with status and detail, e.g. "Upright / For 12 min", "Slouching / Buzz in 8 s", "Recalibrate?".
- **Buzz:** a short shake, and the label shows.
- **Visibility:** hidden while Not connected. Hideable from the tray ("Hide floating indicator"). Fullscreen apps may cover it.
- **Rendering** ([#11](https://github.com/marcovandehaar/desk-upright/issues/11)):
  - **Window:** a **fixed-size transparent window** (≈ 280 × 80, room for the expanded pill plus shadow): frameless, `shadow(false)`, always on top, `skip_taskbar`, unfocused.
  - **Shape and motion:** the circle, ring, shadow and slide-out are all CSS. **The window never resizes**, because resizing per frame shakes on Windows.
  - **Click-through:** outside the visible shape the window is click-through. Rust polls the global cursor (~30 ms), hit-tests the circle (or the pill while expanded), toggles `WS_EX_TRANSPARENT` through Win32, and emits hover in/out to the page. Showing (`SW_SHOWNOACTIVATE`) and click-through bypass tao, whose `show()` and style changes re-show the window with `SW_SHOW` and activate it. If the puck is activated anyway (its webview takes focus on a click while the flyout is in front), focus goes straight back to the previous window.
  - **Residual risk:** tauri #16341 (a long-lived transparent window turning black) wasn't seen in a 30-minute soak. If it appears, re-create the puck window on session unlock, on resume, or on a timer.
  - Any window smaller than ~129 px needs Windows' minimum track size lifted (subclass `WM_GETMINMAXINFO`).

### 7.2 States

| State | Disc | Ring | Label / title | Detail |
|---|---|---|---|---|
| Upright | green | lean progress | Upright | For 12 min |
| Slouching | red | lean progress | Slouching | Buzz in 8 s / Buzzing / For 0:23 |
| Not worn | neutral grey, figure grey | none | Not worn | Put your GO 2 on to track posture. |
| Charging | amber, figure straight | none | Charging | Battery at 60%. Posture pauses while on the charger. |
| Calibrating | blue | none | Sit upright / Calibrating… / Calibrated | Hold still in your upright posture. / This is your new upright. |
| Not calibrated | hollow outline, grey figure | none | Not calibrated | Sit upright, then calibrate. |
| Looking | hollow grey | none | Looking for your GO 2 | It connects as soon as your GO 2 is free. |
| Connecting / Reconnecting | hollow + spinning arc | none | Connecting… / Reconnecting… | Looking for your Upright GO 2. / The connection dropped. Trying again. |
| Not connected | (puck hidden) | | Not connected | Connect to see your posture here. |
| Searching (first connect, scanning) | (puck hidden) | | Connecting… | Looking for your Upright GO 2. |
| Picker (first connect, several in range) | (puck hidden) | | Choose your GO 2 | N GO 2s are in range. Pick the one you wear. |
| Not found (first connect, nothing in range) | (puck hidden) | | Not found | Your Upright GO 2 may be connected to the phone app. Close the app and try again. |

### 7.3 Tray icon
- **Dot:** 14 px in the state colour. Hollow when not connected or not calibrated; breathing while Looking, Connecting or Reconnecting. The tooltip is "Desk Upright: ⟨status⟩".
- **Left-click** toggles the flyout.
- **Right-click** opens a menu: Hide/Show floating indicator, Open Desk Upright, Connect / Disconnect / Stop looking, Quit Desk Upright.

### 7.4 Flyout
A Windows-style flyout above the tray, 360 px wide, with a **Mica** material (transparent frameless window, `windowEffects: mica`; Mica tints only while focused, so the flyout hides on blur). Top to bottom:
1. **Header:** figure badge, status, detail line, battery (10 % steps), and a **gear** → Settings.
2. **Calibrate:** filled blue "Calibrate" when not calibrated, otherwise grey "Recalibrate". The flow is in §6. A one-line hint sits underneath.
3. **Vibration tile:** a switch with the note "Buzzes after 15 s of slouching" (or "Tracking only, no buzz"), and **Delay** as a segmented control 5 / 15 / 30 / 60 s, dimmed while Vibration is off.
4. **Statistics:** a disclosure row, collapsed by default (§9).
5. **Footer:** Hide floating indicator, **Disconnect**.

When not Connected, the flyout shows only the state message and its single action (Connect, Stop looking or Cancel; **Try again** after Not found). The picker lists each GO 2 by name with signal bars, strongest first, above Cancel.

**Settings view** (gear, Q36): **Start with Windows** (default off), **Connect automatically** (default on) and **Forget this device…** with a confirmation. A back chevron returns to the flyout.

### 7.5 Visual system
- **Colours:** Upright `#07CB79`, Slouching `#F16658` (darker `#D22525`), charging `#F0A133`, neutral `#8E8E93`. **Controls use blue `#0A7CFF`**; posture colours mean posture only.
- **Type:** Segoe UI Variable (Display for titles, Text for body), with tabular figures.
- **Theme:** light and dark follow the Windows theme.
- **Motion:** short, purposeful transitions (colour 0.5 s, panels 0.2–0.3 s), springy switches, no flicker. Respect the Windows reduced-motion setting.

## 8. Device settings in the flyout
- **Vibration on/off:** write `bab5` (§4). Reflect `bab5` notifications.
- **Delay:** read-modify-write `bab2` (§4) with 5 / 15 / 30 / 60 s. If the Device holds another value, show it as unselected and write only on user choice.
- If a write fails, revert the control and show the reason in the detail line, e.g. "Couldn't change Vibration. Try again." *(spec default)*.

## 9. Statistics

Decided in [What do Statistics count, keep, and show?](https://github.com/marcovandehaar/desk-upright/issues/7).

- **What counts:** debounced Upright and Slouching seconds, and the **buzz count**.
- **When it counts:** only while Connected, `bac2` = `02`, off the charger, worn, and not calibrating.
- **Day boundary:** the local calendar day (midnight); a session that crosses midnight is split at midnight.
- **Storage:** one record per day, `{date, upright_s, slouch_s, buzzes}`, kept **forever**, written every minute and on quit.
- **Shown on request**, in the flyout disclosure:
  - "You sat upright **N%** of the time today."
  - An upright/slouch ratio bar with times.
  - "Buzzed once" / "Buzzed N times" / "No buzzes".
  - 7-day stacked bars, with today updating live. They are scaled to an 8-hour day, or to the week's busiest day if that was longer.
  - On an empty day: "No posture recorded yet today. Wear your GO 2 while connected to start."

## 10. Settings and files
- **Folder:** `%APPDATA%\Desk Upright\`. Use the platform config directory via Tauri's path API, so other OSes work later.
  - `settings.json`: start with Windows, connect automatically, floating indicator shown, puck position, Remembered Device id. Read at startup, written on change. No file watching.
  - `statistics.json`: daily records (§9).
- **Start with Windows** adds or removes the per-user login entry (the registry `Run` key, never machine-wide) when toggled. The simulator has its own entry, "Desk Upright (Simulator)", which starts it with `--simulate`.
- **Installer:** NSIS, per user, into `%LOCALAPPDATA%\Desk Upright`. A higher version upgrades in place and keeps the folder above. Uninstalling removes the "Desk Upright" login entry (not during an upgrade) and keeps the folder unless the user ticks deleting app data.
- **Fixed in v1, not settings:** debounce 3 s, Not-worn margin 35°, silence watchdog 10 s, UI angle throttle 30 Hz.

## 11. Development and testing
- **TDD the posture engine and connection manager** against the Device seam:
  - replay the probe logs (debounce chatter, a buzz at 15 s, Calibration 00 → 01 → 02, charger on/off);
  - simulated scenarios (drop, phone-holds-the-Device, Not worn, midnight split).
- **`--simulate`** runs the whole app without hardware; use it for UI work.
- The **real Device** is only needed to check the btleplug layer: connect, Disconnect releases, writes.
- The prototypes and spike live on throwaway branches (`prototype/indicator-panel`, `prototype/ble-spike`); never merge them.
