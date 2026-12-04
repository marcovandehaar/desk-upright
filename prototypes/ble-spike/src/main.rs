//! PROTOTYPE — throwaway spike for wayfinder ticket #9:
//! "Does Disconnect release the Device on Windows from Rust?"
//!
//! Connects to an Upright GO 2 with btleplug, streams Posture + Posture angle, and lets you
//! Disconnect *while the process keeps running*, timing when Windows reports the link down and
//! when the Device starts advertising again (it only advertises while nothing holds it).
//!
//! Commands (type + Enter):  d = disconnect (stay running)   c = reconnect   q = quit process   h = help

use std::pin::Pin;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use anyhow::{anyhow, Result};
use btleplug::api::{bleuuid::uuid_from_u16, Central, CentralEvent, Manager as _, Peripheral as _, ScanFilter};
use btleplug::platform::{Adapter, Manager, Peripheral, PeripheralId};
use futures::{Stream, StreamExt};
use tokio::sync::mpsc;
use uuid::Uuid;

static T0: OnceLock<Instant> = OnceLock::new();
fn ts() -> String {
    format!("{:>7.2}s", T0.get().unwrap().elapsed().as_secs_f64())
}
macro_rules! log {
    ($($a:tt)*) => { println!("[{}] {}", ts(), format!($($a)*)) };
}

fn posture() -> Uuid { uuid_from_u16(0xbac3) }
fn angle() -> Uuid { uuid_from_u16(0xbac4) }
fn battery() -> Uuid { uuid_from_u16(0xbad1) }
fn charging() -> Uuid { uuid_from_u16(0xbad2) }

fn is_go2(name: &str) -> bool {
    let n = name.to_lowercase();
    (n.starts_with("uprightgo2") || n.starts_with("uprightgos")) && !n.contains("dfu")
}

fn since(t: Option<Instant>) -> String {
    t.map(|t| format!("  (+{:.2}s after disconnect)", t.elapsed().as_secs_f64())).unwrap_or_default()
}

type Events = Pin<Box<dyn Stream<Item = CentralEvent> + Send>>;

async fn find(adapter: &Adapter, events: &mut Events) -> Result<PeripheralId> {
    let deadline = tokio::time::sleep(Duration::from_secs(30));
    tokio::pin!(deadline);
    loop {
        tokio::select! {
            _ = &mut deadline => return Err(anyhow!("no Upright GO 2 found in 30 s: is it switched on, off the charger, and NOT connected to the phone app?")),
            Some(ev) = events.next() => {
                if let CentralEvent::DeviceDiscovered(id) | CentralEvent::DeviceUpdated(id) = ev {
                    let p = adapter.peripheral(&id).await?;
                    if let Some(pr) = p.properties().await? {
                        if let Some(name) = pr.local_name.as_deref() {
                            if is_go2(name) {
                                log!("found '{}'  address {}  rssi {:?}", name, pr.address, pr.rssi);
                                return Ok(id);
                            }
                        }
                    }
                }
            }
        }
    }
}

async fn connect(p: &Peripheral) -> Result<()> {
    let t = Instant::now();
    p.connect().await?;
    log!("connected in {:.2}s", t.elapsed().as_secs_f64());
    p.discover_services().await?;
    let chars = p.characteristics();
    log!("discovered {} characteristics", chars.len());
    for need in [posture(), angle()] {
        if !chars.iter().any(|c| c.uuid == need) {
            log!("WARNING: {} missing after discovery (stale GATT cache?)", need);
        }
    }
    for c in chars.iter().filter(|c| c.uuid == posture() || c.uuid == angle()) {
        p.subscribe(c).await?;
    }
    log!("subscribed to Posture (bac3) + Posture angle (bac4)");
    if let Some(c) = chars.iter().find(|c| c.uuid == battery()) {
        let v = p.read(c).await?;
        let pct = match v.first() { Some(0) | None => "unknown".to_string(), Some(1) => "0%".into(), Some(n) => format!("{}%", (*n as i32 - 2) * 10) };
        log!("battery index {:?} -> {}", v, pct);
    }
    if let Some(c) = chars.iter().find(|c| c.uuid == charging()) {
        let v = p.read(c).await?;
        log!("charging {:?} (0 off charger, 1 charging, 2 full on charger)", v);
    }
    Ok(())
}

fn help() {
    println!("\n  commands:  d = disconnect (process keeps running)   c = reconnect   q = quit process   h = help\n");
}

#[tokio::main]
async fn main() -> Result<()> {
    T0.set(Instant::now()).ok();

    let (tx, mut rx) = mpsc::unbounded_channel::<String>();
    std::thread::spawn(move || {
        let stdin = std::io::stdin();
        let mut line = String::new();
        loop {
            line.clear();
            if stdin.read_line(&mut line).unwrap_or(0) == 0 { break; }
            if tx.send(line.trim().to_string()).is_err() { break; }
        }
    });

    let manager = Manager::new().await?;
    let adapter = manager.adapters().await?.into_iter().next().ok_or(anyhow!("no Bluetooth adapter"))?;
    log!("adapter: {}", adapter.adapter_info().await?);
    let mut events = adapter.events().await?;
    adapter.start_scan(ScanFilter::default()).await?;
    log!("scanning for an Upright GO 2 (phone app must be closed)...");

    let id = find(&adapter, &mut events).await?;
    let p = adapter.peripheral(&id).await?;
    connect(&p).await?;
    help();

    let mut notifs = p.notifications().await?;
    let mut last_angle: Option<f32> = None;
    let mut angle_count = 0u32;
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    let mut disconnected_at: Option<Instant> = None;
    let mut seen_adv = false;

    loop {
        tokio::select! {
            Some(n) = notifs.next() => {
                if n.uuid == posture() {
                    let s = match n.value.first() { Some(0) => "UPRIGHT", Some(1) => "SLOUCHING", _ => "?" };
                    log!("posture -> {}  {:02x?}", s, n.value);
                } else if n.uuid == angle() && n.value.len() >= 2 {
                    last_angle = Some(i16::from_le_bytes([n.value[0], n.value[1]]) as f32 / 10.0);
                    angle_count += 1;
                } else {
                    log!("notify {} {:02x?}", n.uuid, n.value);
                }
            }
            Some(ev) = events.next() => {
                match ev {
                    CentralEvent::DeviceDisconnected(d) if d == id => log!("Windows reports link DOWN{}", since(disconnected_at)),
                    CentralEvent::DeviceConnected(d) if d == id => log!("Windows reports link UP"),
                    CentralEvent::DeviceUpdated(d) | CentralEvent::DeviceDiscovered(d)
                        if d == id && disconnected_at.is_some() && !seen_adv => {
                        seen_adv = true;
                        log!("Device is ADVERTISING again -> released{}", since(disconnected_at));
                        log!(">>> now open the phone app and connect; note how long it takes <<<");
                    }
                    _ => {}
                }
            }
            _ = tick.tick() => {
                if let Some(a) = last_angle.take() {
                    log!("angle {:+6.1} deg   ({} notifications/s)", a, angle_count);
                }
                angle_count = 0;
            }
            Some(cmd) = rx.recv() => {
                match cmd.as_str() {
                    "d" => {
                        disconnected_at = Some(Instant::now());
                        seen_adv = false;
                        p.disconnect().await?;
                        log!("btleplug disconnect() returned; is_connected = {}", p.is_connected().await?);
                        log!("process keeps running; waiting for the Device to advertise again...");
                    }
                    "c" => {
                        connect(&p).await?;
                        notifs = p.notifications().await?;
                        disconnected_at = None;
                    }
                    "q" => {
                        log!("quitting the process now");
                        return Ok(());
                    }
                    _ => help(),
                }
            }
            else => break,
        }
    }
    Ok(())
}
