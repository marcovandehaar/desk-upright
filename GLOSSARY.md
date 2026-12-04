# Glossary

**Device** — the Upright GO 2 posture trainer worn on the back. Accepts exactly one Bluetooth connection at a time.

**Desktop client** — this application: monitors and configures the Device from the user's computer, as an alternative to the phone app.

**Connection** — the single Bluetooth link between the Device and one client. While the Desktop client holds the Connection it _owns_ the Device; the phone app cannot connect until the user **disconnects**.

**Posture** — whether the wearer is currently **Upright** or **Slouching**, as judged by the Device against its Calibration. Shown green (Upright) or red (Slouching).

**Posture angle** — the Device's live measured tilt. Indicates how close the wearer is to the Slouching threshold; Posture is the verdict, the angle is the evidence.

**Calibration** — telling the Device "this pose is my Upright". Stored on the Device.

**Vibration** — the Device's buzz when the wearer has been Slouching for longer than the **Vibration delay**. Can be switched off, leaving the Device to track only.

**Indicator** — the always-visible display of the current Posture on the desktop.

**Statistics** — time spent Upright vs Slouching per day, kept by the Desktop client. Hidden until asked for.

**Disconnect** — a deliberate release of the Connection by the user, so another client (typically the phone app) can take the Device. The Desktop client keeps running after a Disconnect and does not reconnect by itself. Distinct from a **dropped connection**, which the user did not ask for; after a dropped connection the Desktop client keeps running and tries to reconnect.
