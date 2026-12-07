# Desk Upright

A small Windows desktop companion for the **Upright GO 2** posture trainer. It shows your posture in a calm, always-visible indicator while you work, so you don't need the phone app at your desk.

![Desk Upright in use: the floating puck on the desktop, green while sitting upright](docs/images/desk-upright.gif)

- A tray dot and a floating puck, green while you sit upright and red while you slouch.
- Calibration, Vibration on/off and the Vibration delay, straight from the tray.
- Battery and charging at a glance.
- Statistics on request, kept on your own computer.

Desk Upright talks to the Device directly over Bluetooth LE. Only one app can be connected to the Device at a time; **Disconnect** hands it back to the phone app.

> **Not affiliated.** Desk Upright is an independent project. It is not made, endorsed or supported by Upright Technologies or DarioHealth. "Upright GO" is a trademark of Upright Technologies / DarioHealth.

## Install Desk Upright

Desk Upright installs like any Windows app, for your user account only: no administrator rights needed. You build the installer yourself from this repository.

### Build the installer

1. Once per computer, install:
   - Rust stable with the MSVC toolchain, and Visual Studio's "Desktop development with C++" workload.
   - Node.js 20 or newer.
2. Once per checkout, install the packages:

   ```sh
   npm install
   ```

3. Build:

   ```sh
   npm run package
   ```

   The first build takes FIRST_BUILD; later ones are much quicker.
4. The installer is at `target\release\bundle\nsis\Desk Upright_<version>_x64-setup.exe`, for example `Desk Upright_1.0.0_x64-setup.exe`.

### Install

1. Run the setup and follow it. It installs into `%LOCALAPPDATA%\Desk Upright` and adds Desk Upright to the Start menu.
2. Start **Desk Upright** from the Start menu. It lives in the tray: left-click the dot to open it, right-click for the menu.
3. Make sure Bluetooth is on and the phone app has let go of the GO 2 (close it, or Disconnect there), then press **Connect**.
4. To have it start when you sign in, open Settings (the gear in the flyout) and turn on **Start with Windows**.

### Update after a change

1. Raise the version, so the new setup counts as newer:

   ```sh
   npm run bump -- patch      # or minor, or major
   ```

   This updates `package.json`, `package-lock.json` and `Cargo.toml` together. Without a higher version, setup offers to reinstall instead of upgrading.
2. Build the new installer: `npm run package`.
3. Run the new setup. It upgrades Desk Upright in place, offers to close it if it's running, and keeps your settings, Remembered Device and Statistics.
4. Commit the version bump, and tag it if it's a release (`git tag v1.0.1`).

### Uninstall

1. Open Windows Settings → Apps → Installed apps, find **Desk Upright** and choose Uninstall.
2. Your Settings and Statistics in `%APPDATA%\Desk Upright\` stay unless you tick **Delete the application data**. The Start with Windows entry is always removed.

### Good to know

- Built on your own computer, the setup runs without a SmartScreen warning. Copied to another computer by download, Windows warns about an unknown publisher, because the installer isn't code-signed.
- Desk Upright needs Microsoft Edge WebView2, which comes with Windows 11. On a computer without it, setup downloads it.

## Running from source

For working on Desk Upright itself. You need the same tools and `npm install` as for building the installer.

**Quit an installed Desk Upright first** (right-click the tray dot → Quit). Only one copy runs at a time, so starting from source would just open the installed copy. Both use the same Settings and Statistics.

**Without a Device**, the simulator runs the whole app, with an emulated GO 2:

```sh
npm run simulate
```

That's short for `npx tauri dev -- -- --simulate`: everything after the second `--` goes to the app itself.

**With a real Device**, run `npm run tauri dev`. Bluetooth must be on, and the phone app must let go of the GO 2 (close it, or Disconnect there) before Desk Upright can connect.

To try first connect again, use **Forget this device…** in Settings (the gear in the flyout) or **Forget the GO 2** in the simulator window, then **Connect** in the flyout. Desk Upright connects to the one simulated GO 2. It shows the picker when **Second GO 2 in range** is on, or Not found after about 10 s while **Phone app holds the GO 2** is on (and the second GO 2 is off).

Settings and Statistics are stored in `%APPDATA%\Desk Upright\`; the simulator keeps its own in a `Simulator` subfolder. If you turned on **Start with Windows** while running from source, it points at the development build: turn it off and on again once in the installed app.

## Checks

```sh
cargo test           # the core: Posture engine, Connection manager, replays
npm run typecheck    # the UI
```

## Layout

- `core/`: everything that isn't a window, a tray icon or a Bluetooth radio. It has no Tauri dependency.
- `src-tauri/`: the Tauri shell, which provides the windows, the tray, the Bluetooth radio and the installer settings (`tauri.conf.json`, `windows/hooks.nsh`).
- `scripts/bump.mjs`: raises the version everywhere at once.
- `ui/`: the windows, in plain TypeScript and CSS, built with Vite.
- `docs/SPEC.md`: the build spec. `GLOSSARY.md` holds the vocabulary.
