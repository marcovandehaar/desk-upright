# Desk Upright

A small Windows desktop companion for the **Upright GO 2** posture trainer. It shows your posture in a calm, always-visible indicator while you work, so you don't need the phone app at your desk.

- A tray dot and a floating puck, green while you sit upright and red while you slouch.
- Calibration, Vibration on/off and the Vibration delay, straight from the tray.
- Battery and charging at a glance.
- Statistics on request, kept on your own computer.

Desk Upright talks to the Device directly over Bluetooth LE. Only one app can be connected to the Device at a time; **Disconnect** hands it back to the phone app.

> **Not affiliated.** Desk Upright is an independent project. It is not made, endorsed or supported by Upright Technologies or DarioHealth. "Upright GO" is a trademark of Upright Technologies / DarioHealth.

## Running it

You need:

- Rust stable with the MSVC toolchain, and Visual Studio's "Desktop development with C++" workload.
- Node.js 20 or newer.

Then install the packages once:

```sh
npm install
```

**Without a Device**, the simulator runs the whole app, with an emulated GO 2:

```sh
npm run simulate
```

That's short for `npx tauri dev -- -- --simulate`: everything after the second `--` goes to the app itself.

**With a real Device**, run `npm run tauri dev`. Bluetooth must be on, and the phone app must let go of the GO 2 (close it, or Disconnect there) before Desk Upright can connect.

To try first connect again, use **Forget this device…** in Settings (the gear in the flyout) or **Forget the GO 2** in the simulator window, then **Connect** in the flyout. Desk Upright connects to the one simulated GO 2. It shows the picker when **Second GO 2 in range** is on, or Not found after about 10 s while **Phone app holds the GO 2** is on (and the second GO 2 is off).

Desk Upright lives in the tray: left-click the dot to open it, right-click for the menu. Settings and Statistics are stored in `%APPDATA%\Desk Upright\`; the simulator keeps its own in a `Simulator` subfolder.

## Checks

```sh
cargo test           # the core: Posture engine, Connection manager, replays
npm run typecheck    # the UI
```

## Layout

- `core/`: everything that isn't a window, a tray icon or a Bluetooth radio. It has no Tauri dependency.
- `src-tauri/`: the Tauri shell, which provides the windows, the tray and the Device implementations.
- `ui/`: the windows, in plain TypeScript and CSS, built with Vite.
- `docs/SPEC.md`: the build spec. `GLOSSARY.md` holds the vocabulary.
