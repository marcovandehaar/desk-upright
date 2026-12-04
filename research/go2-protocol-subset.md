# Which GO 2 protocol pieces does our feature set need?

Research for [#3](https://github.com/marcovandehaar/desk-upright/issues/3) (map: [#1](https://github.com/marcovandehaar/desk-upright/issues/1)). Checked on 2026-12-04.

All sources are from [nhazdun/HA-Upright-Go-2-BLE](https://github.com/nhazdun/HA-Upright-Go-2-BLE), pinned at commit [`3bdf0bb`][pin] (integration version 2.5.1). That repo reverse-engineered the protocol from the official Android app `com.uprightpose.upright_go2` v3.0.19 ([PROTOCOL.md L3][doc-3]). Citations below link to the exact lines.

- **Doc** means `docs/PROTOCOL.md`. It was last changed on 2026-07-31.
- **Code** means `custom_components/upright_go2/*`. `api.py` was last changed on 2026-08-05.

Where the doc and the code disagree, the code is newer and was fixed against real hardware, so it wins unless stated otherwise. All disagreements are listed in [§9](#9-doc-vs-code-disagreements).

## Answer

The subset is small. There is no handshake, no pairing, no authentication and no application-level keep-alive.

1. **Find the Device** by its advertised local name. It must start with `UprightGO2` (also accept `UprightGOS`, skip `UprightGo2DFU`).
2. **Connect, then check that service discovery returned `bac3` and `bac4`.** If they are missing, clear the cached GATT table and rediscover.
3. **Subscribe to these notifications:**
   - `bac3` Posture (1 byte: `0` Upright, `1` Slouching). Sent only when it changes.
   - `bac4` Posture angle (signed 16-bit little-endian, tenths of a degree). About 15 per second.
   - `bab5` Vibration status.
   - Optionally `baa5` live interval records.

   The Device only streams Posture and Posture angle while a client is subscribed. That stream is also the liveness signal.
4. **Poll battery and charging state.** They are read-only:
   - `bad1` byte 0 is a level index. Convert it with `0` → unknown, `1` → 0 %, `2` → 5 %, `n` → (n−2)×10 %. A full battery reads 12.
   - `bad2` byte 0: `0` not on the charger, `1` charging, `2` full but still on the charger.
5. **Writes.** Use write-with-response for all of them.
   - **Calibration:** write `[0x00]` to `bac1`.
   - **Vibration:** write `[m, m]` to `bab5`, where `m` is `0` for ON and `1` for OFF. The value is inverted, and it must be two bytes: one byte is silently ignored.
   - **Vibration delay:** read-modify-write the 11-byte `bab2` block. Bytes 1–2 hold `delay_seconds × 10` as an unsigned 16-bit little-endian value. The app offers exactly 5, 15, 30 and 60 s.
6. **Statistics** are counted by the Desktop client from the debounced Posture. The Device does not provide live totals.
   - Credit the elapsed wall time to the previous Posture.
   - Pause while on the charger (`bad2` ∈ {1, 2}), while the link is down, and across gaps longer than one hour.

The integration encodes three reliability lessons. Copy all three:

- **Incomplete service table:** clear the cache and rediscover.
- **Silent half-open links:** run a 60 s notification-silence watchdog, put a deadline on every GATT operation, resubscribe first, then tear down.
- **Posture-bit chatter:** a new Posture must hold for 3 s before it counts.

**Biggest open questions:**

- What `bac2` CALIBRATION_ACK carries. It is our candidate for the Calibration confirmation.
- Whether `bac4` is an absolute tilt or relative to Calibration. This affects the lean hint.
- Whether `bad2` can notify. If not, charging is detected by polling, which delays it.
- Whether the Device takes Vibration delay values other than 5/15/30/60.

**Licence:** MIT. Porting the code or the knowledge to Rust is fine if we keep the copyright and permission notice with any substantial ported portion.

---

## 1. UUIDs

All custom UUIDs are 16-bit short UUIDs on the Bluetooth base UUID `0000XXXX-0000-1000-8000-00805f9b34fb` ([doc L16–20][doc-16]; [const.py L52–54][const-52]).

Only the rows marked ✅ are needed for our feature set.

| Service | Char | Name | Doc properties | Need | Use |
|---|---|---|---|---|---|
| `bac0` CALIBRATION | `bac1` | START_CALIBRATION | write, 1 byte | ✅ | Calibration |
| | `bac2` | CALIBRATION_ACK | **not documented** | ❓ | Possibly the Calibration confirmation; see §5 |
| | `bac3` | POSTURE_STATUS | read / notify | ✅ | Posture |
| | `bac4` | SMOOTH_ANGLE | read / notify | ✅ | Posture angle |
| | `bac6` | FW_MSS_STATE | not documented | – | |
| `bab0` SETTING | `bab2` | FREESTYLE_SETTING | read / write, 11 bytes | ✅ | Vibration delay |
| | `bab3` | GENERAL_SETTING | read / write | (optional) | Byte 3 = programme mode (Posture/MSK), read-only for us |
| | `bab5` | VIBRATION_STATUS | read / write / notify | ✅ | Vibration on/off |
| `bad0` POWER | `bad1` | POWER_DATA_FIRST | read | ✅ | Battery level |
| | `bad2` | POWER_DATA_SECOND | read | ✅ | Charging state |
| | `bad3` | ERRORS | read | – | Diagnostics only |
| | `bad4` | HAL_CONTROL | write | ✗ | Deep sleep and DFU. Out of scope; never write it |
| `baa0` DATA | `baa5` | ONLINE_DATA | notify (per code; not in doc) | optional | Live one-byte interval record |
| | `baa1`–`baa4`, `baa6` | history | | fog | See §8 |
| `180a` INFO | `2a25`/`2a26`/`2a27` | serial / FW / HW | read | optional | Display or diagnostics |

Sources: [doc L22–64][doc-22], [const.py L57–93][const-57].

Not needed: `aac0` TRAIN, `bae0` TEST, `baf0` BOOTLOADER. The bootloader has its own `baf1`/`baf2` battery and charging characteristics, which apply only in DFU mode ([doc L60–61][doc-60]).

The doc gives properties only for some characteristics, and the code warns that "not every firmware exposes all four as notifiable" ([api.py L410–416][api-410]). **The first prototype should dump the real property flags from discovery.**

## 2. Discovery: identifying the Device

- **Advertised local names** are `UprightGO2` (GO 2), `UprightGOS` (GO S) and `UprightGo2DFU` (bootloader) ([doc L66–72][doc-66]; [const.py L45–49][const-45]).
  - HA's manifest matches the first two by `local_name` ([manifest.json][manifest]).
  - The config flow accepts any name that **starts with** one of them ([config_flow.py L45–48][cf-45]).
  - Never connect to `UprightGo2DFU`.
- **Advertised service UUIDs are not documented.** Nothing in the doc or the code filters on them, so filter by name. On Windows the name may arrive only in the scan response. btleplug 0.13.0 fixed that (see `research/tauri-rust-ble-widget.md` on its branch).
- **A connected Device stops advertising** ([coordinator.py L221–226][coord-221]). This has two consequences:
  - While the phone app holds the Connection, the Device does not show up in a scan.
  - While we hold it, a scan will not see it either, so the Connection state must never depend on scan results.
- **Identity.** HA keys on the address ([config_flow.py L62][cf-62]). Per the map, we cannot assume a MAC address on macOS. The serial number (`2a25`) is not a reliable alternative: some units ship with it unprogrammed (`0xFF` filler, sometimes arriving as UTF-8 `C3 BF`). Treat those as absent ([api.py L544–569][api-544]).

## 3. Connection setup

**No handshake is needed.** No pairing, bonding, authentication, MTU negotiation or start command appears anywhere in the doc or the code. HA connects, subscribes and reads ([api.py L322–350][api-322], [L401–416][api-401]).

The sequence the integration uses:

1. Connect, with a 20 s timeout (`CONNECT_TIMEOUT`, [api.py L84][api-84]).
2. **Check for the required characteristics.** `REQUIRED_CHARS = (bac3, bac4)` ([api.py L97–101][api-97]).
   - If either is missing, clear the service cache, disconnect, reconnect *uncached* and check again.
   - If they are still missing, fail the connect ([api.py L330–345][api-330]).
3. Reset the watchdog timestamp and the backoff ([api.py L347–349][api-347]).
4. Subscribe in this order: `bac3`, `bac4`, `bab5`, `baa5`. Subscription failures are logged and tolerated, because the required pair was already checked ([api.py L401–416][api-401]).
5. Read the non-notifying values on the first poll, and seed Posture and angle with a one-off read if no notification has arrived yet ([api.py L626–637][api-626]).

**Keep-alive:** there is none at the protocol level. "The device only reports posture and angle while a subscriber is attached", so the subscription itself keeps the stream alive ([api.py L230–236][api-230]).

**Rates:**

- Posture angle arrives about 15 Hz ([coordinator.py L47][coord-47], [L187][coord-187]). This is an observation, not a spec.
- Posture notifies **only on change** ([coordinator.py L267–268][coord-267]).
- Near the threshold, Posture flips "several times a second" ([const.py L20–22][const-20]).
- HA's simulation logged 15,956 raw Posture transitions a day before debounce and 49 after ([commit "Debounce posture…"][commits]).

**Writes:** HA uses `response=True` (write-with-response) everywhere ([api.py L714][api-714]).

**Single Connection:** the Device "allows one connection". HA had to disconnect explicitly on unload, or a reload could not reconnect ([commit "Fix battery percentage, vibration write, and connection release on unload"][commits]; [`__init__.py` L158–159][init-158]).

## 4. Payloads we read

### Posture: `bac3`, byte 0

| Value | Meaning | Glossary |
|---|---|---|
| `0` | STRAIGHT | Upright |
| `1` | SLOUCH | Slouching |

Sources: [doc L183–185][doc-183], [const.py L175–179][const-175]. Ignore any other value ([api.py L462–466][api-462]).

### Posture angle: `bac4`

- Signed 16-bit **little-endian** at offset 0, in **tenths of a degree**: `i16::from_le_bytes([b0, b1]) as f32 / 10.0`.
- Ignore payloads shorter than 2 bytes.

Sources: [doc L83–85, L187–189][doc-83], [api.py L178–182][api-178].

The doc does not say whether this is absolute tilt or relative to Calibration, or which sign means forward. The HA card treats it as a **raw sensor angle whose usable range depends on how the unit sits on the back** ([card L18–23][card-17]). See §6.

### Battery: `bad1`, byte 0

| Raw | Percent |
|---|---|
| `0` | unknown (null) |
| `1` | 0 % |
| `2` | 5 % |
| `n ≥ 3` | `(n − 2) × 10` %, clamped to 100 in code |

A full battery reads `12`. Sources: [doc L99–117][doc-99], [api.py L163–175][api-163].

- **After a reconnect** the Device reports `0` for the first read or two. Keep the last real value instead of blanking it ([api.py L608–613][api-608]).
- `LOW_BATTERY_VALUE = 10` is compared against the *percentage* ([doc L116–117][doc-116]).
- Byte 4 is `TILE_FLAGS`, which is not explained anywhere.
- No notify is documented, so the value is polled.

### Charging state: `bad2`, byte 0

| Raw | App name | Meaning |
|---|---|---|
| `0` | disconnected | not on the charger |
| `1` | connectedNotFinished | charging |
| `2` | connectedFinished | full, **still on the charger** |

Sources: [doc L119–126][doc-119], [const.py L118–123][const-118].

**Treat both `1` and `2` as "on charger".** HA originally tested only `1`, so a unit sitting full on its dock read as worn ([api.py L145–155][api-145]; [commit "Report charging while the unit sits on a full charger"][commits]). No notify is documented, so this is polled too.

### Vibration status: `bab5`, byte 0

`ON = 0`, `OFF = 1`. The value is inverted. Sources: [doc L250–258][doc-250], [api.py L521–527][api-521].

The app subscribes to this characteristic, so a change made by the phone app or by the Device arrives as a notification ([doc L257–258][doc-257]).

### Vibration delay: `bab2` bytes 1–2 (read)

`(b[1] | b[2] << 8) / 10` gives seconds. HA uses integer division ([api.py L659–666][api-659]).

## 5. Payloads we write

All writes are write-with-response, with a 10 s deadline ([api.py L705–716][api-705]).

### Calibration: `bac1` ← `[0x00]`

`CalibrationCommand` values ([doc L179–181][doc-179], [const.py L189–194][const-189]):

| Value | Name | Our use |
|---|---|---|
| `0` | START_CALIB | **ours** |
| `1` | CLEAR_CALIB | not exposed |
| `2` | SILENT_CALIB | unclear |

HA sends `START_CALIB` and treats the write's response as success ([api.py L718–722][api-718]). It does not read or subscribe to anything afterwards.

Unknown:

- **`bac2` CALIBRATION_ACK:** its payload, properties and timing are not documented, and HA never touches it. It is the natural candidate for the map's "→ confirmation" step.
- Whether START_CALIB makes the Device buzz, and whether SILENT_CALIB is the same without the buzz. The name suggests so; this is unverified.
- How long calibration takes, and whether Posture or angle notifications pause meanwhile.

Calibration is stored on the Device (Glossary). The calibrated reference appears as `angleStraight` in the history session headers ([doc L345–356][doc-345]). No live characteristic for it is documented.

### Vibration on/off: `bab5` ← `[m, m]`

- `m = 0x00` turns Vibration on and `m = 0x01` turns it off.
- **The payload must be two bytes.** The app calls `setVibrationState(new Uint8Array([v, v]))`, and a single byte is silently ignored ([doc L252–255][doc-252], [api.py L730–738][api-730]). HA found this on hardware ([commit "Fix battery percentage, vibration write…"][commits]).

### Vibration delay: `bab2` read-modify-write (11 bytes)

FREESTYLE_SETTING layout, all unsigned ([doc L220–234][doc-220], [const.py L104–112][const-104]):

| Off | Field | Ours? |
|---|---|---|
| 0 | `range`: posture sensitivity, 1–6, default 5 | no, preserve |
| 1 | `(delay × 10) % 256` | **yes** |
| 2 | `(delay × 10) / 256` | **yes** |
| 3 | `vibPattern` | no, preserve |
| 4 | `vibStrength` | no, preserve |
| 5 | `stopPeriods` | no, preserve |
| 6–7 | `stopSeconds × 10`, little-endian | no, preserve |
| 8–9 | `ledStopSeconds × 10`, little-endian | no, preserve |
| 10 | `backwardsSlouchRange` | no, preserve |

**The block is written whole.** Read it first, change only bytes 1–2, and write all 11 back. A partial buffer would clear the other settings ([api.py L912–951][api-912]). HA refuses to write if the read returns fewer than 11 bytes ([api.py L925–927][api-925]).

**Units and allowed values:**

- The wire unit is **tenths of a second** (`DELAY_MULTIPLIER = 10`, [doc L94][doc-94]). As an unsigned 16-bit value it could encode 0–6553.5 s.
- The app's `GoDelay` enum is **5, 15, 30, 60 seconds** ([doc L238][doc-238]). That is the only set the official app offers.
- HA's number entity accepts **0–255 s in 1 s steps** with no validation ([number.py `delay`][number]). This contradicts the enum, and nothing records the Device accepting other values.

**Recommendation:** offer exactly 5/15/30/60. If the Device reports any other value (for example one set by HA), display it as is.

## 6. The lean hint (Indicator)

The HA card maps the angle to a lean as follows ([card L17–24, L321–336][card-17]):

```
ratio = clamp((angle − upright_angle) / (slouch_angle − upright_angle), 0, 1)
upright_angle = 35   slouch_angle = 75   max_tilt = 32  (figure rotation, degrees)
```

Both ends are user-configurable, because "the usable range depends on how the unit sits on the back". These are tuning defaults from one setup, not protocol facts.

The card also:

- **greys out** the figure when the Device is offline;
- shows it **upright and amber** when it is on the charger;
- disables Calibration while resting or charging ([card L302–319, L383][card-302]).

**Implication for us:** a lean hint relative to the wearer's own Calibration needs a reference angle. No live characteristic for it is documented. Options:

- (a) Capture `bac4` at the moment we send Calibration.
- (b) Use fixed 35/75 defaults like HA.
- (c) Find out whether `bac2` or another characteristic exposes it.

The Device's actual Slouching threshold depends on the sensitivity `range` (1–6). Its mapping to degrees is undocumented. `backwardsSlouchRange` suggests that leaning *backwards* past a limit also counts as Slouching, so a single-direction lean bar may mislead.

The angle needs its own filter for display. HA publishes only when the angle moves at least 3°, at most every 0.5 s, with a 300 s heartbeat ([const.py L27–35][const-27], [coordinator.py L47–52, L200–211][coord-47]). HA did this for recorder load; for us it is a UI smoothing choice.

## 7. Counting Statistics live

The Device does not provide live totals. Its on-board recording is written to flash **only while nothing is connected** ([coordinator.py L297–298][coord-297], [api.py L744–752][api-744], [history.py `PostureClock` L244–250][hist-244]; [commit "Count posture time live…"][commits]). So while the Desktop client holds the Connection, it is the only source of Statistics.

HA's model, which we should follow:

- **The input is the debounced Posture.** A new raw value becomes `pending`. It is committed once it has held `posture_debounce` seconds (default **3.0 s**, max 60) ([const.py L20–25][const-20], [api.py L468–491][api-468]).
  - `settle_posture()` is called from Posture notifications, *and* from angle notifications, *and* from the poll.
  - This is needed because Posture notifies only on change: a value that stops chattering still lands without another Posture notification ([api.py L478–499][api-478]).
- **`PostureClock`** credits `now − since` to the *previous* Posture on every tick ([history.py L244–285][hist-244]). Ticks are every notification plus every poll ([coordinator.py L198, L267–269][coord-198]). Elapsed time is kept as floats, because rounding each sub-second credit "threw the whole lot away" ([history.py L268–270][hist-244]).
- **Gaps of 0 or less, or over `MAX_LIVE_GAP = 3600 s`, are dropped.** This covers a suspended host or a long disconnect ([history.py L241, L276–283][hist-241]).
- **On the charger** (`bad2` ∈ {1, 2}) the clock is paused and time still owed is **discarded, not banked**. The stretch that ends on the charger is the one in which the Device came off the back ([coordinator.py L143–158][coord-143]).
- **Link errors or poll timeouts** pause the clock, so an outage is never banked ([coordinator.py L257–265][coord-257]).
- A poll where *no* read succeeded counts as a dead link, not a success. Otherwise the clock "kept crediting upright time against a device that had stopped answering" ([api.py L688–695][api-688]).
- Counters are persisted, debounced at 30 s and written through on shutdown ([coordinator.py L45–46, L120–131, L324–340][coord-120]).

HA stores two cumulative counters and lets its recorder derive per-day totals. **We need daily buckets, so split a credited span at local midnight.** An earlier HA version split spans at hour boundaries ([commit "Count posture time live…"][commits]).

**Charging detection latency is a gap.** HA polls `bad2` every `DEFAULT_SCAN_INTERVAL = 300 s` (minimum 60) ([const.py L15–18][const-15]). Up to 5 minutes on the charger can therefore be credited as Posture before charging is seen.

- We should poll `bad2` much more often (every 10–30 s is cheap).
- Or subscribe to it, if the real property flags turn out to include notify.
- Unknown: whether `bac3`/`bac4` keep notifying while on the charger.

**`baa5` ONLINE_DATA** carries the same one-byte record as stored history, live ([api.py L502–519][api-502]):

| Bits | Field |
|---|---|
| 7 | Posture |
| 6 | vibrating |
| 5–4 | movement |
| 2–0 | vibration count |

HA uses only the movement bits. Its rate is undocumented; it is probably one per recording interval (10 s by default). It could cross-check or replace the debounced count, but this is unverified.

## 8. History protocol (fog: Device offline history sync)

This is only a sketch, to scope a later ticket.

- **`baa1` DATA_AMOUNT**
  - Bytes 0–2: a 24-bit little-endian count.
  - Byte 3: the session count.
  - The code says the count is **bytes**; the doc says **records**. See §9.
- **`baa6` CURRENT_TIMESTAMP** is the Device clock. HA anchors it against wall time and does not guess the epoch ([api.py L760–766][api-760]).
- **Download** ([api.py L744–871][api-744]):
  1. Subscribe to `baa4` OFFLINE_DATA.
  2. Write `[0x01]` (START_TRANSFER_NO_APPROVAL) to `baa2`.
  3. The Device streams 20-byte packets **unprompted**. Stop when the byte count is reached, when it has been idle for 8 s, or after 90 s overall. **Do not send SEND_NEXT.**
  4. Writing `[0x02]` DELETE_DATA erases the history, and is out of scope.
- **Stream format** ([doc L291–356][doc-291], [history.py][hist]):
  - Session header, 10 bytes:
    - byte 0: high nibble is the interval code; low nibble is `7` (clean) or `F` (dirty)
    - bytes 1–4: timestamp
    - bytes 5–6: delay, signed 16-bit little-endian, tenths
    - byte 7: pattern and range
    - bytes 8–9: `angleStraight`, signed 16-bit little-endian, tenths
  - Then one byte per interval (bit 7 = Slouching), each covering the `GENERAL_SETTING` byte 0 interval: 1/5/7/10/11 → 1/5/10/30/60 s, default 10 s.
  - `0xFF` ends the stream, but only in an interval slot.
- **Unknowns:**
  - The header nibble cannot be read off the wire. HA tries all 16 values and keeps the framing that best matches the expected count ([history.py `detect_frequency` L196–][hist-196]).
  - The timestamp epoch is unknown.
  - The app's timestamp formula skips 2²⁴ ([doc L364–368][doc-364]).
  - **Charger edge cases:** HA walks a "counted-until" watermark through a charge so that a later sync cannot re-credit it ([coordinator.py L165–173][coord-165]).
- `GENERAL_SETTING` byte 1 is `saveWhileConnected` ([doc L198][doc-198]). It might let the Device record while connected. Nothing tests this.

## 9. Doc vs code disagreements

| # | Topic | PROTOCOL.md says | Code says | Trust |
|---|---|---|---|---|
| 1 | History download pacing | Acknowledge every packet with `SEND_NEXT`; `0xFF` ends the stream ([L286–288][doc-286]) | The Device streams unprompted. SEND_NEXT "appears nowhere in the app outside its enum" and stalled the stream. Drive by size ([api.py L791–796][api-791]) | Code |
| 2 | DATA_AMOUNT bytes 0–2 | Record count; dump = records + 10 × sessions ([L317–324][doc-317]) | **Byte** count ([history.py L179–184][hist-176]) | Code. The doc is internally inconsistent |
| 3 | Timestamp decode | App: `b1 + b2·2⁸ + b3·2¹⁶ + b4·2³²` ([L364][doc-364]) | Plain little-endian u32 of bytes 1–4, anchored to the Device clock ([history.py L76–89][hist-76]) | Unresolved; only matters for history |
| 4 | Vibration delay values | `GoDelay` = 5/15/30/60 s ([L238][doc-238]) | Number entity 0–255 s ([number.py][number]) | Doc, for what the app offers |
| 5 | Notify support | `bab5` read/write/notify; `baa5` has no properties listed | "Not every firmware exposes all four as notifiable" ([api.py L413–416][api-410]) | Verify on hardware |
| 6 | Battery | `(n−2)×10`, no upper bound | Clamped to 100, and a transient `0` after reconnect is ignored ([api.py L175, L608–613][api-163]) | Code |
| 7 | "On charger" | `2` = connectedFinished | Both `1` and `2` mean on the charger ([api.py L145–155][api-145]) | Code (semantics; values agree) |
| 8 | Certainty claim | "Nothing here is guessed" ([L11–12][doc-11]) | The doc itself later says the header nibble is "not decidable" ([L302–307][doc-302]) | Read the doc as high quality, not infallible |

## 10. Reliability lessons to port

| Lesson | Integration mechanism | Constants | Relevance |
|---|---|---|---|
| **Discovery can return an incomplete service table**, and a cached table makes every reconnect equally broken. The link comes up and is silent, with no error. | After connect, check `bac3`/`bac4`. If missing: `clear_cache()`, disconnect, reconnect uncached, then fail ([api.py L330–345][api-330]; [commit "Reconnect through an incomplete service table"][commits]) | n/a | #6, #9. We need the btleplug/WinRT equivalent of an uncached rediscovery; see question Q2 |
| **Half-open links:** the stack says connected but nothing arrives, and the disconnect callback never fires | Notification-silence watchdog (`NOTIFY_TIMEOUT = 60 s`). On a stall, resubscribe up to `MAX_RESUBSCRIBES = 2` times, then force a reconnect (drop with cache clear, and start the reconnect loop *without* waiting for the callback) ([api.py L85–87, L441–455, L571–596][api-441]) | 60 s, 2 | #6 |
| **One GATT op with no deadline can hang everything**, including the watchdog | Every read, write, disconnect and cache clear gets a 10 s timeout. The whole poll has a 45 s timeout. A poll timeout forces a reconnect ([api.py L90–96][api-90]; [coordinator.py L53–55, L250–260][coord-53]) | `GATT_TIMEOUT = 10`, `POLL_TIMEOUT = 45`, `CONNECT_TIMEOUT = 20` | #6 |
| **"Successful" polls with zero data** | A poll where no read succeeded is an error: force a reconnect and pause the clock ([api.py L688–695][api-688]) | n/a | #6, #7 |
| **The reconnect loop died on an unexpected exception** | Catch *everything* inside the loop. Exponential backoff ([api.py L301–320][api-301]) | 5 s → ×2 → max 120 s | #6 (the map already says backoff) |
| **A deliberate Disconnect must not reconnect** | A `_closing` flag gates the callback and the loop, and the reconnect task is cancelled before disconnecting ([api.py L272–278, L418–431][api-272]) | n/a | #6, #9 |
| **Posture-bit chatter** | 3 s hold-before-commit debounce, also settled on angle and poll ticks ([api.py L468–491][api-468]) | 3.0 s (max 60) | Indicator, #7 |
| **Battery reads `0` after a reconnect** | Keep the last real reading ([api.py L608–613][api-608]) | n/a | battery UI |

## 11. Licence

The HA repo is **MIT**, Copyright (c) 2026 nhazdun ([LICENSE][license]; GitHub API reports `mit`).

- Porting its logic or constants to Rust is permitted.
- The condition is that "the above copyright notice and this permission notice shall be included in all copies or substantial portions". A `THIRD_PARTY_NOTICES` entry, or a header comment on the ported protocol module, satisfies it.
- Plain protocol facts (UUIDs, enum values) were recovered from the official app. Attribution is cheap either way.
- The repo disclaims any affiliation with Upright Technologies / DarioHealth and notes that "Upright GO" is their trademark ([README "Disclaimer"][readme]). Our client should carry a similar disclaimer and should not use their branding.

## 12. Open questions

- **Q1. Calibration confirmation.** What does `bac2` CALIBRATION_ACK carry, and is it notify or read? Does START_CALIB buzz? How does the official app confirm Calibration? This blocks the "→ confirmation" step of the Calibration flow on the map. Verify on hardware with a GATT dump and by subscribing to `bac2` during a Calibration.
- **Q2. Uncached rediscovery on Windows.** Can btleplug force an uncached GATT rediscovery on Windows (WinRT `BluetoothCacheMode.Uncached`), or does that need the `windows` crate directly? It affects #6 and #9, and the latter already owns the "drop to the `windows` crate" fallback.
- **Q3. Real characteristic properties.** Specifically: notify on `bad1`/`bad2`, notify on `bab5`/`baa5`, and the rate of `baa5`. It affects charging-detection latency for Statistics (#7) and how often to poll.
- **Q4. Behaviour on the charger.** Do Posture and angle notifications continue on the charger? Does the Device drop the Connection? It affects #6 (is "on charger" a dropped connection?) and #7.
- **Q5. Angle semantics.** Is `bac4` absolute or relative to Calibration, and which sign is forward? Is there a live calibrated reference? This feeds into the Indicator's lean hint design.
- **Q6. Off-enum Vibration delay.** Does the Device accept delays outside {5, 15, 30, 60}? Low priority if we offer only the enum.
- **Q7. Programme mode.** If the Device is in MSK mode (`bab3` byte 3 = `3`), are Posture semantics still meaningful? The integration exposes the mode but says nothing about Posture under MSK. We could show a warning, which would be cheap.

[pin]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/tree/3bdf0bbe33886513f6462581adaa4263114f4156
[commits]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/commits/3bdf0bbe33886513f6462581adaa4263114f4156
[license]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/LICENSE
[readme]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/README.md#disclaimer
[manifest]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/manifest.json
[number]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/number.py#L43-L54
[hist]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/history.py
[hist-76]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/history.py#L76-L89
[hist-176]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/history.py#L176-L188
[hist-196]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/history.py#L196-L238
[hist-241]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/history.py#L241-L284
[hist-244]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/history.py#L244-L284
[doc-3]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/docs/PROTOCOL.md?plain=1#L3
[doc-11]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/docs/PROTOCOL.md?plain=1#L11-L12
[doc-16]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/docs/PROTOCOL.md?plain=1#L16-L20
[doc-22]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/docs/PROTOCOL.md?plain=1#L22-L64
[doc-60]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/docs/PROTOCOL.md?plain=1#L60-L61
[doc-66]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/docs/PROTOCOL.md?plain=1#L66-L72
[doc-83]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/docs/PROTOCOL.md?plain=1#L83-L85
[doc-94]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/docs/PROTOCOL.md?plain=1#L94
[doc-99]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/docs/PROTOCOL.md?plain=1#L99-L117
[doc-116]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/docs/PROTOCOL.md?plain=1#L116-L117
[doc-119]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/docs/PROTOCOL.md?plain=1#L119-L126
[doc-179]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/docs/PROTOCOL.md?plain=1#L179-L181
[doc-183]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/docs/PROTOCOL.md?plain=1#L183-L189
[doc-198]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/docs/PROTOCOL.md?plain=1#L193-L212
[doc-220]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/docs/PROTOCOL.md?plain=1#L220-L234
[doc-238]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/docs/PROTOCOL.md?plain=1#L238
[doc-250]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/docs/PROTOCOL.md?plain=1#L250-L258
[doc-252]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/docs/PROTOCOL.md?plain=1#L252-L255
[doc-257]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/docs/PROTOCOL.md?plain=1#L257-L258
[doc-286]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/docs/PROTOCOL.md?plain=1#L286-L289
[doc-291]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/docs/PROTOCOL.md?plain=1#L291-L359
[doc-302]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/docs/PROTOCOL.md?plain=1#L302-L307
[doc-317]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/docs/PROTOCOL.md?plain=1#L315-L325
[doc-345]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/docs/PROTOCOL.md?plain=1#L345-L356
[doc-364]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/docs/PROTOCOL.md?plain=1#L361-L368
[const-15]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/const.py#L15-L18
[const-20]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/const.py#L20-L25
[const-27]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/const.py#L27-L35
[const-45]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/const.py#L45-L49
[const-52]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/const.py#L52-L54
[const-57]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/const.py#L57-L93
[const-104]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/const.py#L104-L115
[const-118]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/const.py#L118-L123
[const-175]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/const.py#L175-L186
[const-189]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/const.py#L189-L194
[api-84]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/api.py#L84-L109
[api-90]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/api.py#L90-L96
[api-97]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/api.py#L97-L104
[api-145]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/api.py#L145-L155
[api-163]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/api.py#L163-L175
[api-178]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/api.py#L178-L182
[api-230]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/api.py#L227-L236
[api-272]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/api.py#L272-L431
[api-301]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/api.py#L301-L320
[api-322]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/api.py#L322-L350
[api-330]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/api.py#L330-L345
[api-347]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/api.py#L347-L350
[api-401]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/api.py#L401-L416
[api-410]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/api.py#L410-L416
[api-441]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/api.py#L441-L455
[api-462]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/api.py#L457-L466
[api-468]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/api.py#L468-L491
[api-478]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/api.py#L478-L500
[api-502]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/api.py#L502-L519
[api-521]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/api.py#L521-L527
[api-544]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/api.py#L544-L569
[api-608]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/api.py#L605-L613
[api-626]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/api.py#L626-L637
[api-659]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/api.py#L659-L666
[api-688]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/api.py#L688-L695
[api-705]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/api.py#L705-L716
[api-714]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/api.py#L714
[api-718]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/api.py#L718-L728
[api-730]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/api.py#L730-L738
[api-744]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/api.py#L744-L871
[api-760]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/api.py#L760-L766
[api-791]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/api.py#L791-L796
[api-912]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/api.py#L912-L951
[api-925]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/api.py#L925-L927
[coord-47]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/coordinator.py#L47-L52
[coord-53]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/coordinator.py#L250-L265
[coord-120]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/coordinator.py#L120-L131
[coord-143]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/coordinator.py#L143-L158
[coord-165]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/coordinator.py#L165-L173
[coord-187]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/coordinator.py#L185-L211
[coord-198]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/coordinator.py#L197-L198
[coord-221]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/coordinator.py#L218-L228
[coord-257]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/coordinator.py#L257-L265
[coord-267]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/coordinator.py#L267-L269
[coord-297]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/coordinator.py#L297-L302
[init-158]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/__init__.py#L158-L163
[cf-45]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/config_flow.py#L45-L48
[cf-62]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/config_flow.py#L58-L63
[card-17]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/www/upright-go2-card.js#L17-L24
[card-302]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/custom_components/upright_go2/www/upright-go2-card.js#L302-L384
