# Can Tauri + Rust deliver reliable GO 2 BLE and an always-on-top widget on Windows?

Research for [#2](https://github.com/marcovandehaar/desk-upright/issues/2) (map: [#1](https://github.com/marcovandehaar/desk-upright/issues/1)). Sources were checked on 2026-12-04. Version numbers and dates come from crates.io, PyPI and GitHub releases on that day.

## Answer

**Yes, use Tauri 2 + Rust. Nothing blocks it.** Every item on the checklist has a documented API and an actively maintained crate behind it.

- **Bluetooth:** use **btleplug 0.13.5**. Call it directly from the Rust core. Do not route BLE through the frontend with `tauri-plugin-blec`.
- **Indicator:** use Tauri's own window and tray APIs (**tauri 2.13.0**, `tray-icon` feature).

There is one real risk, and Python + bleak shares a version of it: **Disconnect on Windows**, meaning whether the Device is actually released to the phone app without the process exiting. Under WinRT there is no explicit "disconnect" call. The OS drops the link only after every reference to the device has been released. btleplug has an old Windows report of exactly this failure, closed as stale and not as fixed. The first prototype should check this on real hardware. If btleplug fails it, the fix stays in Rust: call WinRT `GattSession` through the `windows` crate. It does not require switching to Python.

## 1. BLE on Windows (WinRT)

### Candidates

| Crate | Latest | Released | Windows backend | Notes |
|---|---|---|---|---|
| [btleplug](https://crates.io/crates/btleplug) | 0.13.5 | 2026-10-10 | WinRT via `windows ^0.62` | ~2.16 M downloads, 1.2 k stars, 4 releases in Sep–Oct 2026 |
| [tauri-plugin-blec](https://crates.io/crates/tauri-plugin-blec) | 0.20.0 | 2026-11-11 | **btleplug 0.13** ([Cargo.toml](https://github.com/MnlPhlp/tauri-plugin-blec/blob/main/Cargo.toml)) | Its value is its own Android backend; on desktop it is a wrapper ([README](https://github.com/MnlPhlp/tauri-plugin-blec/tree/main/crates/tauri-plugin-blec)) |
| [bluest](https://crates.io/crates/bluest) | 0.7.0 | 2026-12-01 | WinRT, thin | 154 stars; previous release was 0.6.9 in June 2025; has `Device::pair` |

**Choice: btleplug 0.13.5, called directly from `src-tauri`.** Reasons:

- `tauri-plugin-blec` uses btleplug on Windows, macOS and Linux anyway ([blec README](https://github.com/MnlPhlp/tauri-plugin-blec/blob/main/README.md): "On Linux, macOS, Windows and iOS the backend is btleplug").
- Its point is a JS API and an Android backend, and we need neither. The Connection state machine (auto-connect, backoff, watchdog, never reconnecting after a deliberate Disconnect) belongs in Rust. Keeping it there also matches the goal of learning Rust.
- bluest is a credible plan B with a more honest Windows model (see below), but it has a fraction of btleplug's users and only recently resumed releases.

### Checklist against btleplug 0.13.x

| Need | Status | Evidence |
|---|---|---|
| Scan, filter by name `UprightGO2` | Supported. Windows local-name and scan-response handling was fixed in 0.13.0. | [CHANGELOG 0.13.0](https://github.com/deviceplug/btleplug/blob/master/CHANGELOG.md): "Preserve complete local names…", "Fix filtered Windows scans dropping scan-response packets". The older [#267](https://github.com/deviceplug/btleplug/issues/267) (names `None` on Win 11) is still open, but the root cause discussed there (name only in SCAN_RSP) is what #461/0.13.0 fixed. 0.13.4 reverted a Coded-PHY default that broke discovery on some adapters ([#493](https://github.com/deviceplug/btleplug/blob/master/CHANGELOG.md)). |
| Reconnect to the remembered Device without scanning | Supported | 0.13.0: `Central::retrieve_peripherals()` and `add_peripheral()` on Windows. The README feature table has not been updated for this yet. |
| Subscribe to notifications at ~15 Hz | Supported | `Peripheral::subscribe()` + `notifications()` stream. The payloads are 1–2 bytes (`bac3` POSTURE_STATUS, `bac4` SMOOTH_ANGLE int16/10, [PROTOCOL.md](https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/main/docs/PROTOCOL.md)), well below the 20-byte truncation issue [#341](https://github.com/deviceplug/btleplug/issues/341). 15 Hz is trivial for BLE. |
| Concurrent subscribes (posture + angle + vibration status) | Fixed in 0.13.3 | [#481](https://github.com/deviceplug/btleplug/issues/481) "Windows deadlock when GATT operations ran concurrently on characteristics of the same service, e.g. two `subscribe()` calls joined". Duplicate handler and CCCD retry hardening came in 0.13.0 (#326). |
| Write characteristics (calibrate `bac1`, vibration `bab5`, settings `bab3`) | Supported | `Peripheral::write()` |
| Detect a dropped Connection | Supported, with a caveat | WinRT `BluetoothLEDevice.ConnectionStatusChanged` → `CentralEvent::DeviceDisconnected` ([device.rs](https://github.com/deviceplug/btleplug/blob/master/src/winrtble/ble/device.rs)). The HA reference integration found that links can die **half-open** with no event, so it runs a notification watchdog (60 s silence → teardown) and per-operation timeouts ([README "Staying connected"](https://github.com/nhazdun/HA-Upright-Go-2-BLE#staying-connected), `NOTIFY_TIMEOUT`/`GATT_TIMEOUT` in `api.py`). We should copy this pattern whatever the stack. |
| Reconnect after a drop | Fixed in 0.13.3 | [#484](https://github.com/deviceplug/btleplug/issues/484): before 0.13.3, "every GATT operation failing on Windows after reconnecting a device whose connection dropped, until `disconnect()` was called explicitly". |
| Stale or empty GATT cache | Mitigated | btleplug connects with `BluetoothCacheMode::Uncached` and falls back to Cached on timeout ([device.rs](https://github.com/deviceplug/btleplug/blob/master/src/winrtble/ble/device.rs), #325). The HA integration also verifies that the posture characteristics exist after discovery, and rediscovers if they are missing. Do the same. |
| **Release the Device on Disconnect** | **Unverified: highest risk** | See below. |
| Pairing / bonding | Probably not needed | btleplug has **no pairing API**. The reference integration (bleak) never calls `pair()` (no match in [`api.py`](https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/main/custom_components/upright_go2/api.py)), and the protocol doc describes no security. The prototype should confirm this. If the GO 2 does turn out to need bonding: bleak has `pair()`, bluest has `Device::pair`, or pair once through Windows Settings. Pairing in Settings may cause Windows to hold or reconnect the link itself, which works against Disconnect. |

### The Disconnect risk in detail

Microsoft's [GATT client docs](https://learn.microsoft.com/en-us/windows/apps/develop/devices-sensors/gatt-client) (updated 2026-05-27) say: "disposing of all references to a BluetoothLEDevice object for a device (and if no other app on the system has a reference to the device) will trigger an automatic disconnect **after a small timeout period**." The docs also say that a connection is initiated by `GattSession.MaintainConnection = true`, by uncached service discovery, or by a read/write.

How the libraries implement this:

- **btleplug:** `connect()` runs an uncached `GetGattServicesWithCacheModeAsync`, and does **not** set `MaintainConnection` (no occurrence in `src/winrtble`). `disconnect()` clears the service map, drops the `BLEDevice` and emits `DeviceDisconnected` ([peripheral.rs](https://github.com/deviceplug/btleplug/blob/master/src/winrtble/peripheral.rs)). `Drop` closes the services and the device. Issue [#300](https://github.com/deviceplug/btleplug/issues/300) "Windows: disconnect is not working": the connection "still existed until I exit the main process" (Win10/11, 2023). It was confirmed by two other users and **closed as stale on 2026-10-10 without a fix**. [#429](https://github.com/deviceplug/btleplug/issues/429) (open) reports Windows connect/disconnect misbehaving where Linux works.
- **bluest:** makes the OS model explicit. `connect_device`/`disconnect_device` are no-ops on Windows: "the connection will be closed only when the Device and all its child objects are dropped" ([adapter.rs](https://github.com/alexmoon/bluest/blob/main/src/windows/adapter.rs)).
- **bleak:** sets `GattSession.maintain_connection = True` on connect. On disconnect it removes the notification handlers, closes every service, the session and the device, and synthesises the disconnect callback ([winrt/client.py](https://github.com/hbldh/bleak/blob/develop/bleak/backends/winrt/client.py)). This is the most deliberate of the three, but it still depends on the same OS timeout.

**What this means:** a Disconnect that really hands the Device to the phone is achievable from Rust. It needs care, though: hold no stray `Peripheral` clones, unsubscribe before disconnecting, and expect a delay of a few seconds. If btleplug's path proves leaky, own a `GattSession` through the [`windows`](https://crates.io/crates/windows) crate (0.62 is what btleplug pins) and close it explicitly, which is what bleak does. **This is the acceptance test for the BLE prototype:** connect, subscribe, Disconnect, then the phone app connects within ~10 s while the desktop process keeps running.

### Runtime notes

- btleplug is async on **tokio** (`tokio ^1.53`). Tauri's `tauri::async_runtime` is tokio, so run the BLE task there and push Posture to the UI with events. Do not run BLE on the UI thread.
- Throttle UI updates: the Indicator is debounced anyway (map: "colour changes are debounced"). Emit Posture changes and a ~2–5 Hz angle hint to the webview, not every notification.

## 2. Indicator: tray icon + floating widget (Tauri 2.13.0)

| Need | API | Windows caveats (evidence) |
|---|---|---|
| Tray icon | `features = ["tray-icon"]`, `TrayIconBuilder` ([guide](https://v2.tauri.app/learn/system-tray/)) | none |
| Recolour at runtime (green/red/grey/amber) | [`TrayIcon::set_icon(Some(Image))`](https://docs.rs/tauri/latest/tauri/tray/struct.TrayIcon.html). [`Image::new_owned(rgba, w, h)`](https://docs.rs/tauri/latest/tauri/image/struct.Image.html) needs no feature, so the icon (including a lean hint) can be generated in code. `from_bytes` needs `image-png`/`image-ico`. | none found |
| Tooltip with status text | `set_tooltip` | Linux: unsupported unless `linux-ksni` feature |
| Tray click → panel | `on_tray_icon_event` (`TrayIconEvent::Click`), `show_menu_on_left_click(false)` | Linux: **no tray click events**, only the menu ([guide](https://v2.tauri.app/learn/system-tray/)) |
| Frameless | `decorations(false)` | none |
| Transparent | `transparent(true)` | `no_redirection_bitmap` avoids a white flash ([WebviewWindowBuilder](https://docs.rs/tauri/latest/tauri/webview/struct.WebviewWindowBuilder.html)). Open: [#16341](https://github.com/tauri-apps/tauri/issues/16341) (Win 11, long-lived transparent window turns black, unreproduced, custom `SetWindowRgn`) and [#15947](https://github.com/tauri-apps/tauri/issues/15947) (Win 10, transparent always-on-top window, black flashes when toggling `set_ignore_cursor_events`). **Mitigation: make the widget an opaque rounded pill and skip transparency.** Nothing in the spec needs see-through pixels. |
| Shadow / border | `shadow(false)` | Windows: `true` on an undecorated window gives a "1px white border, and on Windows 11 … rounded corners"; Linux unsupported |
| Always on top | `always_on_top(true)` | Fullscreen apps covering it is already accepted in the map |
| No taskbar entry | `skip_taskbar(true)` | macOS: unsupported (use the activation policy instead) |
| No focus stealing | `focused(false)` at creation; `focusable(false)` | [#14386](https://github.com/tauri-apps/tauri/issues/14386): `focusable(false)` on Windows blocks keyboard events in the webview (WebView2 limitation). The widget needs no keyboard, so this is fine; the panel stays focusable. |
| Draggable | `data-tauri-drag-region` or `startDragging()`. Capability `core:window:allow-start-dragging` ([guide](https://v2.tauri.app/learn/window-customization/)) | The attribute applies only to the element that carries it. Use `mousedown` → `startDragging()` so a click can still open the panel. |
| Remember position | [`tauri-plugin-window-state`](https://crates.io/crates/tauri-plugin-window-state) 2.5.1 | none |
| Panel near tray | [`tauri-plugin-positioner`](https://crates.io/crates/tauri-plugin-positioner) 2.4.0 (`TrayCenter`) | none |
| Close → tray | `WindowEvent::CloseRequested` → `api.prevent_close()` + `hide()` | none |
| DPI | Sizes and positions are logical pixels (`inner_size`, `position` docs) | none found |

Two windows: `widget` (≈ 120×36, opaque, frameless, no shadow, on top, skip taskbar, unfocused) and `panel` (normal, hidden by default). Both are declared in `tauri.conf.json` or built in `setup`.

Prerequisites on Windows 11: MSVC "Desktop development with C++" build tools. WebView2 is preinstalled ([prerequisites](https://v2.tauri.app/start/prerequisites/)).

## 3. Cross-platform headroom

| | macOS | Linux |
|---|---|---|
| BLE | CoreBluetooth backend. Needs `NSBluetoothAlwaysUsageDescription` in the bundle's Info.plist ([btleplug README](https://github.com/deviceplug/btleplug#macos)). 0.13.x fixed many CoreBluetooth hangs (#486–#489, #494). No MAC address exposed, so remember the Device by `PeripheralId`. | BlueZ via D-Bus (`bluez-async 0.9`, `dbus`). Scan filters are merged across D-Bus clients, so post-filter by name ([README](https://github.com/deviceplug/btleplug#scan-filtering-on-linux-bluez)). 0.13.5 raised the service-discovery timeout from 5 s to 30 s (#496). |
| Tray | Works. Use template icons (`set_icon_templated`, 2.13.0) only for monochrome; we want colour. | Needs `libayatana-appindicator3`. No click events; tooltip only with `linux-ksni` ([TrayIcon docs](https://docs.rs/tauri/latest/tauri/tray/struct.TrayIcon.html)). Indicator click → panel has to become a menu item. |
| Widget | `skip_taskbar` unsupported. `macOSPrivateApi` is a no-op since 2.12.1, so transparency needs no special config ([config ref](https://v2.tauri.app/reference/config/)). | `shadow` unsupported; webkit2gtk-4.1. Always-on-top under Wayland was **not verified** here. |

Nothing in the design blocks a later macOS/Linux build. The Linux tray-click gap is the only behaviour difference.

## 4. Fallback comparison: Python + bleak

| Need | Python stack | Compared with Tauri + Rust |
|---|---|---|
| BLE library | [bleak](https://pypi.org/project/bleak/) **3.1.0** (2026-11-07), 2.6 k stars, active; [bleak-retry-connector](https://pypi.org/project/bleak-retry-connector/) 4.7.1 | More mature on Windows. It is what the reference integration uses, so the GO 2 is known to work with it. |
| Pairing | `BleakClient.pair()` on WinRT | Better: btleplug has none |
| Disconnect | Explicit `MaintainConnection` + close-everything ([client.py](https://github.com/hbldh/bleak/blob/develop/bleak/backends/winrt/client.py)) | More deliberate, but limited by the same OS timeout |
| Dropped link | Disconnect callback; half-open links still need a watchdog (the HA integration had to build one) | Same |
| GUI: tray + widget | [PySide6](https://pypi.org/project/PySide6/) 6.12.1: `QSystemTrayIcon`, `Qt::Tool \| FramelessWindowHint \| WindowStaysOnTopHint`, `WA_ShowWithoutActivating`; `WindowDoesNotAcceptFocus` "on Windows … prevents the window from appearing in the taskbar"; `WA_TranslucentBackground` needs `FramelessWindowHint` on Windows ([Qt docs](https://doc.qt.io/qt-6/qt.html#WindowType-enum)) | Equivalent capability. `pystray` is stale (0.19.5, 2023-09), so it is not recommended. |
| asyncio + GUI loop | [qasync](https://pypi.org/project/qasync/) 0.28.0 (2025-08) | **Extra gotcha:** bleak on Windows "will hang forever if the current thread is not MTA" unless a Windows message loop integrated with asyncio is running, in which case call `bleak.backends.winrt.util.allow_sta()` ([util.py](https://github.com/hbldh/bleak/blob/develop/bleak/backends/winrt/util.py)). Qt + qasync is exactly that case. Tauri has no equivalent problem: BLE runs on tokio worker threads. |
| Learning goal | none | Fails the "learn Rust" goal |
| Distribution | PyInstaller-style freezing (out of scope for v1) | `cargo tauri build` produces a single exe |

**Verdict:** Python + bleak is the safer BLE bet on Windows by a modest margin (pairing API, explicit session handling, proven against this Device). It is not safer by enough to override the Rust preference, because the remaining gap (Disconnect) can be fixed in Rust through the `windows` crate. Switch to Python only if the prototype shows btleplug **and** a direct-WinRT Disconnect both fail to release the Device, or if the Device turns out to need pairing that cannot be done once through Windows Settings.

## Chosen stack (versions as of 2026-12-04)

```toml
# src-tauri/Cargo.toml
tauri = { version = "2.13", features = ["tray-icon"] }   # add "image-png" only if loading PNG icons
btleplug = "0.13.5"
tokio = { version = "1.54", features = ["sync", "time", "macros"] }  # via tauri::async_runtime
futures = "0.3"
uuid = "1"
tauri-plugin-window-state = "2.5"
tauri-plugin-positioner = { version = "2.4", features = ["tray-icon"] }
tauri-plugin-single-instance = "2.5"
# later, for "Start with Windows": tauri-plugin-autostart = "2.7"
# escape hatch if Disconnect leaks: windows = { version = "0.62", features = ["Devices_Bluetooth_GenericAttributeProfile"] }
```

Not chosen: `tauri-plugin-blec` (desktop = btleplug + JS surface we do not need), `bluest` (plan B if btleplug misbehaves), Tauri 3 alphas (`tauri 3.0.0-alpha.6`, 2026-11-06).

## Open risks to carry into prototype/spec tickets

1. **Disconnect releases the Device** (btleplug [#300](https://github.com/deviceplug/btleplug/issues/300)): acceptance test on real hardware, with a direct-WinRT `GattSession` fallback.
2. **Pairing:** confirm the GO 2 connects and notifies without bonding on Windows. Do not pair it in Windows Settings.
3. **Half-open links:** a notification watchdog plus per-operation timeouts, as in the HA integration. This belongs in the Connection spec.
4. **Transparent always-on-top flakiness on Windows** (tauri [#15947](https://github.com/tauri-apps/tauri/issues/15947), [#16341](https://github.com/tauri-apps/tauri/issues/16341)): avoid it with an opaque widget.
5. **Remembering the Device:** Windows/Linux can use the MAC address; macOS only an opaque `PeripheralId`. Store whatever btleplug gives as `PeripheralId`.
6. **Wayland always-on-top:** not verified. Relevant only for a later Linux build.

## Sources

- btleplug: [repo](https://github.com/deviceplug/btleplug), [CHANGELOG](https://github.com/deviceplug/btleplug/blob/master/CHANGELOG.md), [winrtble/ble/device.rs](https://github.com/deviceplug/btleplug/blob/master/src/winrtble/ble/device.rs), [winrtble/peripheral.rs](https://github.com/deviceplug/btleplug/blob/master/src/winrtble/peripheral.rs), issues [#260](https://github.com/deviceplug/btleplug/issues/260), [#267](https://github.com/deviceplug/btleplug/issues/267), [#300](https://github.com/deviceplug/btleplug/issues/300), [#341](https://github.com/deviceplug/btleplug/issues/341), [#405](https://github.com/deviceplug/btleplug/issues/405), [#429](https://github.com/deviceplug/btleplug/issues/429), [#459](https://github.com/deviceplug/btleplug/issues/459), [#481](https://github.com/deviceplug/btleplug/issues/481), [#484](https://github.com/deviceplug/btleplug/issues/484); [crates.io](https://crates.io/crates/btleplug)
- tauri-plugin-blec: [repo](https://github.com/MnlPhlp/tauri-plugin-blec), [Cargo.toml](https://github.com/MnlPhlp/tauri-plugin-blec/blob/main/Cargo.toml), [bluest discussion #47](https://github.com/MnlPhlp/tauri-plugin-blec/issues/47)
- bluest: [repo](https://github.com/alexmoon/bluest), [windows/adapter.rs](https://github.com/alexmoon/bluest/blob/main/src/windows/adapter.rs)
- Microsoft: [Bluetooth GATT Client](https://learn.microsoft.com/en-us/windows/apps/develop/devices-sensors/gatt-client)
- Tauri: [system tray](https://v2.tauri.app/learn/system-tray/), [window customization](https://v2.tauri.app/learn/window-customization/), [config reference](https://v2.tauri.app/reference/config/), [prerequisites](https://v2.tauri.app/start/prerequisites/), [`TrayIcon`](https://docs.rs/tauri/latest/tauri/tray/struct.TrayIcon.html), [`WebviewWindowBuilder`](https://docs.rs/tauri/latest/tauri/webview/struct.WebviewWindowBuilder.html), [`Image`](https://docs.rs/tauri/latest/tauri/image/struct.Image.html), issues [#10318](https://github.com/tauri-apps/tauri/issues/10318), [#14386](https://github.com/tauri-apps/tauri/issues/14386), [#15947](https://github.com/tauri-apps/tauri/issues/15947), [#16341](https://github.com/tauri-apps/tauri/issues/16341); [releases](https://github.com/tauri-apps/tauri/releases)
- bleak: [CHANGELOG](https://github.com/hbldh/bleak/blob/develop/CHANGELOG.rst), [winrt/client.py](https://github.com/hbldh/bleak/blob/develop/bleak/backends/winrt/client.py), [winrt/util.py](https://github.com/hbldh/bleak/blob/develop/bleak/backends/winrt/util.py); [PyPI](https://pypi.org/project/bleak/)
- Qt: [Qt namespace: WindowType / WidgetAttribute](https://doc.qt.io/qt-6/qt.html#WindowType-enum)
- GO 2 reference: [HA-Upright-Go-2-BLE README](https://github.com/nhazdun/HA-Upright-Go-2-BLE), [PROTOCOL.md](https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/main/docs/PROTOCOL.md), [api.py](https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/main/custom_components/upright_go2/api.py)
