# How does the official app handle Calibration and Vibration delay?

Research for [#4](https://github.com/marcovandehaar/desk-upright/issues/4) (map: [#1](https://github.com/marcovandehaar/desk-upright/issues/1)). Checked on 2026-12-04.

Terms follow [GLOSSARY.md](../GLOSSARY.md). "The app" means the official UPRIGHT phone app, currently **v3.0.19** on iOS (released 2026-06-04, [iTunes lookup][itunes]) and updated 2026-06-02 on Google Play ([listing][play]). That is the same version the HA integration reverse-engineered ([PROTOCOL.md][proto]), so the store screenshots and the protocol enums describe the same app.

## Answer

- **Calibration in the app has no 3-2-1 countdown.** The user taps **Calibrate** on the home screen. The app then shows **"Calibrating… / Please stay upright"** with a progress bar, followed by an **"All set!"** screen during onboarding. Afterwards the home-screen tile reads **"Calibrated"** with a tick. The user is told to "stay upright for another second". There is no documented failure path and no auto-calibrate option. To redo, the user just calibrates again.
- **The Device buzzes when Calibration is started from its own button.** A double-click gives "2 short vibrations" right away, then the user holds still for a second. No source says whether a Calibration started from the app makes the Device buzz.
- **When to recalibrate:** "every time you place it on your back", or whenever Posture seems wrong or the Device vibrates too much. If you don't, "the app will remind you". Support also suggests recalibrating after switching Vibration back on.
- **Vibration delay:** a **Delay** tile on the home screen shows a stopwatch with the current value. **15 s is the default** (every official screenshot shows 15). The choices are **5 / 15 / 30 / 60 s**: the app's enum gives these values and a secondary review of the GO S lists the same set. While the wearer is Slouching, the tile turns red and counts down to 0, and then the Device vibrates.
- **Vibration on/off** is a plain **"Vibration" On/Off toggle** on the home screen, shown **On** in every official screenshot. "Training / Tracking mode" was the wording of the *original* UPRIGHT GO (GO 1) app. The GO 2 app does not use it. On the Device, one click of the power button toggles Vibration, but only after Calibration.
- **Colours:** Upright is **green** and Slouching is **red**. The avatar and the ring around it turn green or red, and the Statistics legend reads "Upright" (green) and "Slouch" (red). Approximate hex values sampled from the current store screenshots: green `#07CB79`, slouch ring/legend `#F16658`, slouch avatar `#D22525`. See [§4](#4-colour-language).

---

## 1. Calibration as the user experiences it

### 1.1 Instructions before calibrating (primary)

From Upright's own help article ["Calibration"][calibration] (updated 2026-03-30):

> Calibration teaches your GO what your own desired posture is. … All feedback the GO gives you is according to this baseline, so it's important you calibrate properly.

> Try to calibrate in the body position where you are expecting to use your GO most often, it will be most accurate for sitting if you calibrate while sitting, for example.
> - Get into a comfortable upright position. Imagine there's a string pulling you up, elongating your spine.
> - Make sure you don't overextend or stiffen up. You should be able to hold this position for a while.
> - Relax and don't forget to breathe.

The onboarding tutorial also has a dedicated "find your upright position" step before calibrating, with its own video ([Revisit the GO 2/S device setup][setup], ["How to Find Your Upright Position" video][yt-find]).

### 1.2 The calibrate action (primary)

**From the app** ([How do I calibrate my device?][how-calib], updated 2026-05-18):

> tap the "Calibrate" button on the app's home screen. Stay upright for another second so your device registers the calibration.

**From the Device** ([Calibration][calibration]; [How to turn on/off your GO][onoff]):

> To calibrate from the GO itself double-click the power button. When calibrating from the device, you'll immediately feel 2 short vibrations, then stay upright for another second.

The ["Can I use the device without the app?"][noapp] article phrases it differently: "You'll feel two short vibrations once your GO is calibrated." Both articles agree that there are two short buzzes. They disagree on whether the buzzes mark the start or the end. The more detailed article says "immediately … then stay upright for another second", which reads as *start*.

### 1.3 What the app screens show (primary, screenshots)

**Current app (v3.x), App Store screenshots** ([iTunes lookup][itunes], screenshot 3):

- The header is "Calibration", with a step progress bar and a **Skip** link. Calibration can be skipped during onboarding.
- The title is **"Calibrating…"**, the subtitle is **"Please stay upright"**, and a horizontal **progress bar** sits beneath them.
- The illustration shows a person sitting upright at a desk.
- There is no numeric countdown and no "3-2-1".

**Current app home screen** (screenshots 4 and 5): a row of three tiles reads **Calibrated** (angle icon with a small tick), **Vibration** (toggle, ticked), and **Delay** (stopwatch showing "15", or a red "8" mid-countdown while Slouching).

**Older app (2020), official onboarding video** ["How to Calibrate Your GO to Your Upright Position"][yt-calib] (32 s, "App Onboarding Process – Part 3"). No captions are available. The sequence below was read from the video's storyboard frames and its three full-resolution thumbnails:

1. A calibrate screen with a green button and a progress bar.
2. A screen with a hand making an "OK" gesture and the text **"All set!"**.
3. An explainer: **"Why is it important to calibrate your GO? Everyone's posture is different. This is how your GO can give you personalized feedback."** with a "More on calibration" link.
4. A screen with two green buttons. Too low-resolution to read.
5. A waving hand and **"You're all set! Tap 'Home' to continue to the Home screen"**.

Upright's help article also has an older home-screen mock-up: **Calibrate** (green), a **Vibration "On"** toggle and a **Delay "15 sec"** stopwatch ([image][img-home] in [Calibration][calibration]).

Steps 1, 4 and the exact wording of step 1 could not be read at storyboard resolution. Treat them as inferred.

### 1.4 How often, reminders, failure, auto-calibrate

- **How often** ([When should I calibrate my device?][when-calib], updated 2026-05-18): "Calibrate your GO every time you place it on your back, or whenever you feel it isn't set properly. But don't worry—if you forget about calibrating your GO, the app will remind you. You can repeat this whenever you feel that your slouch position is not properly identified or if your GO is vibrating too much." No source describes what the reminder looks like.
- **After re-enabling Vibration** ([My UPRIGHT GO doesn't vibrate at all][novib]): "After you turn it on, we recommend calibrating your device again by pressing Calibrate in the app or double-clicking the power button on the device."
- **After moving the Device** ([only vibrates when really bent over][bentover]): "Place the device higher on your upper back and calibrate it again".
- **Failure:** none of the sources describes a failed Calibration, an error message, or a retry flow. A web search for "calibration failed", "please calibrate", "not calibrated" and "auto calibrate" turned up only the articles above. Redoing is just pressing Calibrate again.
- **Auto-calibrate:** no user-facing source mentions one. The protocol has `SILENT_CALIB` (command `2`) alongside `START_CALIB` (`0`) and `CLEAR_CALIB` (`1`) ([PROTOCOL.md L181][proto-181]). That name suggests a Calibration without the buzz, but nothing user-facing exposes it.
- **Device-side gating:** the Vibration toggle on the power button works only "after the device is calibrated" ([How to turn on/off][onoff]). Separately, the protocol lists a shutdown reason `fw_uncalibrated` ([PROTOCOL.md L388][proto-388]). The Device therefore tracks whether it is calibrated, but no characteristic is known that exposes this.

## 2. Vibration delay

### 2.1 What the user sees (primary)

[Why doesn't my GO vibrate right away when I slouch?][delay-why] (updated 2026-05-18):

> Your GO is equipped with a feature called Delay. With Delay activated, there is a short pause between when you slouch and when your GO nudges you … The purpose of this feature is to give you time to notice and identify that you've been slouching and self-correct. … The Delay feature also prevents your GO from vibrating and disturbing you every time you change or adjust your position. … The Delay time is adjustable.

[My UPRIGHT GO doesn't vibrate at all][novib] (updated 2026-05-18):

> Change your device's delay by tapping Delay on the main screen (You'll see that when you slouch, the timer will start to count down; once it reaches zero, your device should vibrate)

The screenshots match this. The idle Delay tile is green and shows "15". Mid-slouch it is red and shows the remaining seconds: "8" in the v3 store screenshot ([iTunes][itunes], screenshot 5), and "2 sec" in the 2020 app video, where a caption reads "15 second slouch" (partly clipped; [video][yt-app], thumbnail frame 2).

### 2.2 Values and default

| Claim | Evidence | Strength |
|---|---|---|
| Choices are 5, 15, 30, 60 s | App enum `GoDelay` = 5/15/30/60 ([PROTOCOL.md L238][proto-238], decompiled v3.0.19). iMore's GO S review: "You can set 5-, 15-, 30-, and one-minute vibration delays." ([iMore, 2022-03-24][imore]) | Enum is primary (code). The user-facing list comes only from a **secondary** review, and that review is of the GO S, which uses the same app. No official page lists the values. |
| Default is 15 s | Every official screenshot shows "15": the help-article home mock-up ([image][img-home]), v3 store screenshot 4 ([iTunes][itunes]) and the 2020 app video. EFTM review: "a defined period which is by default 15 seconds" ([EFTM, 2020-08-13][eftm], **secondary**) | Strong, but no official page states "default". |
| How it is presented | A tap on the Delay tile changes the value. No source shows the picker itself, so whether it is a cycle-on-tap or a list is unknown. | Gap |

**Do not use the "0–30 s" range** that some search results quote. It comes from the help centre of the *original* UPRIGHT GO (`intercom.help/upright-go/…`), not from the GO 2 app.

## 3. Vibration on/off ("training" vs "tracking")

- **GO 2 app:** the home screen has a toggle labelled **"Vibration"**, showing On/Off in the old UI and a tick in v3 ([Calibration][calibration] image; [iTunes][itunes] screenshots 4–5). The support text says "Go to the Home screen and make sure the vibration is turned on" ([novib][novib]). Vibration strength and pattern are under Settings → Vibration ([My vibration is too soft][soft]). Both are out of scope for us.
- **On the Device:** "After the device is calibrated, click the power button once to switch between vibration on and vibration off." ([How to turn on/off][onoff]; [without the app][noapp])
- **"Training / Tracking"** is the original-GO wording. The archived GO 1 help article ([Wayback, 2020-09-19][go1-modes]) defines Training as "the GO will vibrate every time you slouch" and Tracking as "the GO won't vibrate, but still track your posture". It switched with "SWITCH TO TRACKING" / "SWITCH TO TRAINING" buttons. The GO 2 help pages and screens never use these words.
- **Default:** On. Every official screenshot shows it On, and the product's pitch is that it "vibrates gently" when you slouch ([store listing][itunes]). No page states the default explicitly, so this is **inferred**.

## 4. Colour language

| Meaning | Where | Approx. colour | Source |
|---|---|---|---|
| Upright | avatar body, progress ring, "Upright" legend dot | green `#07CB79` (v3); `#64BD45` in the older UI | sampled from [iTunes][itunes] screenshots 4 and 6; [calibrate icon][img-icon] |
| Slouching | ring, "Slouch" legend dot, Delay tile mid-countdown | coral red `#F16658` (v3); `#E3435F` in the 2020 UI | sampled from [iTunes][itunes] screenshots 5–6; [yt-app][yt-app] thumbnail |
| Slouching | avatar body | dark red `#D22525` (v3) | [iTunes][itunes] screenshot 5 |

The colour language is stated visually, not in text. The v3 Statistics card is titled "Upright vs. slouch", says "Aim for 70–95% upright", and has a legend with **Upright** (green) and **Slouch** (red). Hex values were sampled from the store's marketing PNGs and are approximate. They match the brand green used across the listing.

The Device's **LED** also uses green and red, but these have nothing to do with Posture ([LED Indicators][led]). Blinking blue means searching, blinking green means connected, blinking red means low battery, solid red means charging and solid green means fully charged. The Indicator should not borrow LED semantics.

## 5. Implications for our design

**Calibration flow (map: "one button → sit upright 3-2-1 countdown → command sent → confirmation").** To feel familiar it would become:

1. **Button "Calibrate"** in the panel. The panel can also show a one-line hint: "Sit in your usual upright desk posture. Don't overextend."
2. **Send `START_CALIB` immediately.** Show **"Calibrating… Please stay upright"** with a short progress bar of about 1–2 s, matching "stay upright for another second".
3. **Confirmation "All set!"**, then the control reads **"Calibrated ✓"**.

The official app has no 3-2-1 countdown before the command. A pre-countdown is harmless, but it is our own invention. If we keep one, keep it short.

Whether the Device buzzes on an app-initiated `START_CALIB` is still unknown. The button path gives 2 short buzzes. The confirmation step can be driven by the write response, by `bac2` CALIBRATION_ACK if that turns out to carry something, or simply by a timer.

**Recalibration nudge.** The app reminds users who haven't calibrated. A desktop equivalent could show "Not calibrated" or a muted Indicator after each fresh Connection until the user calibrates. That needs a way to know the state: either track it client-side per Connection, or find a calibrated flag on the Device (see open questions).

**Vibration delay control.** Offer exactly **5 / 15 / 30 / 60 s**, default **15 s**, labelled **"Delay"**.

**Vibration control.** Label it **"Vibration"** with On/Off, default On. Avoid "Training/Tracking" wording.

**Indicator prototype (#5):**

- Use **green for Upright and red for Slouching**. A green close to `#07CB79` and a coral red close to `#F16658` would match the app.
- The app's **Delay countdown** is a familiar affordance: while Slouching, the remaining seconds count down to the buzz. The Indicator or panel could show it, for example "Slouching · buzz in 8 s". It is only meaningful when Vibration is on.
- The countdown must be computed client-side from the Posture change time plus the configured delay. It would drift from the Device's own timer and interacts with our 3 s debounce, so treat it as optional.

## 6. Open questions

1. **Does an app-initiated `START_CALIB` make the Device buzz?** Is `SILENT_CALIB` the quiet variant? This is already Q1 in the protocol research; it goes to the hardware probe.
2. **How long does Calibration take on the Device?** The app's progress bar suggests about a second.
3. **Can the client read whether the Device is calibrated?** `fw_uncalibrated` hints that the Device knows. Without it, the "remind to calibrate" nudge must be tracked client-side.
4. **How is the delay picked in the app?** Tapping cycles through the values, or a list opens. This is cosmetic. No source shows it.
5. **The four unreadable onboarding frames** (the two-button screen, possibly "Did you feel the vibration?"). Watching [the video][yt-calib] at full resolution would settle this; automated playback was not possible here.

## Sources

Primary (Upright Technologies):

- [calibration]: Calibration, help article, updated 2026-03-30
- [how-calib]: How do I calibrate my device?, updated 2026-05-18
- [when-calib]: When should I calibrate my device?, updated 2026-05-18
- [onoff]: How to turn on/off your GO, updated 2026-05-18
- [noapp]: Can I use the device without the app?, updated 2026-05-18
- [novib]: My UPRIGHT GO doesn't vibrate at all, updated 2026-05-18
- [bentover]: My device only vibrates when I'm really bent over, updated 2026-05-18
- [delay-why]: Why doesn't my GO vibrate right away when I slouch?, updated 2026-05-18
- [soft]: My vibration is too soft, updated 2026-05-18
- [led]: LED Indicators, updated 2026-03-30
- [setup]: Revisit the GO 2/S device setup, with onboarding videos
- [itunes]: App Store listing (v3.0.19) and screenshots
- [play]: Google Play listing
- [yt-calib], [yt-app], [yt-find]: official Upright YouTube onboarding videos (2020)
- [go1-modes]: original-GO help article, archived 2020

Protocol (decompiled app, via the HA integration): [proto]

Secondary: [imore] (GO S review, 2022), [eftm] (GO 2 review, 2020).

[calibration]: https://www.uprightpose.com/blog/calibration/
[how-calib]: https://www.uprightpose.com/blog/how-do-i-calibrate-my-device/
[when-calib]: https://www.uprightpose.com/blog/when-should-i-calibrate-my-device/
[onoff]: https://www.uprightpose.com/blog/how-to-turn-on-off-your-go-2/
[noapp]: https://www.uprightpose.com/blog/can-i-use-the-device-without-the-app/
[novib]: https://www.uprightpose.com/blog/my-upright-go-doesnt-vibrate-at-all-what-should-i-do/
[bentover]: https://www.uprightpose.com/blog/my-device-only-vibrates-when-im-really-bent-over-slouched-what-can-i-do/
[delay-why]: https://www.uprightpose.com/blog/why-doesnt-my-go-vibrate-right-away-when-i-slouch/
[soft]: https://www.uprightpose.com/blog/my-vibration-is-too-soft/
[led]: https://www.uprightpose.com/blog/led-indicators/
[setup]: https://www.uprightpose.com/blog/revisit-the-go-2-s-device-setup/
[img-home]: https://res.cloudinary.com/uprightpose/image/upload/v1739264926/calibrate_home_vnm1hk.png
[img-icon]: https://res.cloudinary.com/uprightpose/image/upload/v1739264957/calibrate_boyyqd.png
[itunes]: https://apps.apple.com/us/app/upright-go-2/id1481438778
[play]: https://play.google.com/store/apps/details?id=com.uprightpose.upright_go2
[yt-calib]: https://www.youtube.com/watch?v=oBfc1tVFYiI
[yt-app]: https://www.youtube.com/watch?v=Iq_f4-WfDr8
[yt-find]: https://www.youtube.com/watch?v=ujse7D5Balo
[go1-modes]: http://web.archive.org/web/20200919085135/https://intercom.help/upright-go/en/articles/1977352-training-tracking-modes
[proto]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/docs/PROTOCOL.md
[proto-181]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/docs/PROTOCOL.md?plain=1#L181
[proto-238]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/docs/PROTOCOL.md?plain=1#L238
[proto-388]: https://github.com/nhazdun/HA-Upright-Go-2-BLE/blob/3bdf0bbe33886513f6462581adaa4263114f4156/docs/PROTOCOL.md?plain=1#L388
[imore]: https://imore.com/upright-go-s-review
[eftm]: https://eftm.com/2020/08/upright-go-2-review-stand-up-straight-80559
