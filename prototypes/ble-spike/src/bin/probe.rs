//! PROTOTYPE — throwaway hardware probe for wayfinder ticket #10:
//! "What does a real GO 2 do where the protocol is unclear?"
//!
//! Connects to the GO 2, dumps every characteristic with its real property flags, reads the info and
//! settings characteristics, then logs (to stdout):
//!   A  ...   angle + posture twice a second
//!   RATE ... notifications per characteristic every 5 s
//!   PWR  ... battery / charging whenever bad1/bad2 change (polled every 1 s, plus notify if offered)
//!   N    ... any notification from a characteristic other than bac3/bac4
//! Commands: cal = START_CALIB (watch bac2)   scal = SILENT_CALIB   r XXXX = read   s XXXX = subscribe
//!           dump = list characteristics again   q = quit

use std::collections::BTreeMap;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use anyhow::{anyhow, Result};
use btleplug::api::{bleuuid::uuid_from_u16, Central, CentralEvent, CharPropFlags, Characteristic, Manager as _, Peripheral as _, ScanFilter, WriteType};
use btleplug::platform::{Manager, Peripheral};
use futures::StreamExt;
use tokio::sync::mpsc;
use uuid::Uuid;

static T0: OnceLock<Instant> = OnceLock::new();
fn ts() -> String { format!("{:>7.2}s", T0.get().unwrap().elapsed().as_secs_f64()) }
macro_rules! log { ($($a:tt)*) => { println!("[{}] {}", ts(), format!($($a)*)) }; }

fn short(u: &Uuid) -> String {
    let s = u.to_string();
    if s.ends_with("-0000-1000-8000-00805f9b34fb") && s.starts_with("0000") { s[4..8].to_string() } else { s }
}
fn find(chars: &[Characteristic], x: u16) -> Option<Characteristic> {
    let u = uuid_from_u16(x);
    chars.iter().find(|c| c.uuid == u).cloned()
}
fn ascii(v: &[u8]) -> String { v.iter().map(|b| if b.is_ascii_graphic() || *b == b' ' { *b as char } else { '.' }).collect() }
fn battery_pct(v: &[u8]) -> String {
    match v.first() { Some(0) | None => "unknown".into(), Some(1) => "0%".into(), Some(n) => format!("{}%", (*n as i32 - 2) * 10) }
}

async fn read(p: &Peripheral, chars: &[Characteristic], x: u16) -> Option<Vec<u8>> {
    let c = find(chars, x)?;
    match tokio::time::timeout(Duration::from_secs(10), p.read(&c)).await {
        Ok(Ok(v)) => Some(v),
        Ok(Err(e)) => { log!("read {:04x} failed: {}", x, e); None }
        Err(_) => { log!("read {:04x} timed out", x); None }
    }
}

async fn subscribe(p: &Peripheral, chars: &[Characteristic], x: u16) {
    match find(chars, x) {
        Some(c) if c.properties.intersects(CharPropFlags::NOTIFY | CharPropFlags::INDICATE) => {
            match p.subscribe(&c).await { Ok(_) => log!("subscribed to {:04x}", x), Err(e) => log!("subscribe {:04x} failed: {}", x, e) }
        }
        Some(c) => log!("{:04x} has no notify/indicate ({:?}); not subscribing", x, c.properties),
        None => log!("{:04x} not found", x),
    }
}

fn dump(chars: &[Characteristic]) {
    log!("---- {} characteristics ----", chars.len());
    for c in chars {
        log!("  svc {:<6} chr {:<6} {:?}", short(&c.service_uuid), short(&c.uuid), c.properties);
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    T0.set(Instant::now()).ok();
    let (tx, mut rx) = mpsc::unbounded_channel::<String>();
    std::thread::spawn(move || {
        let stdin = std::io::stdin();
        let mut line = String::new();
        loop { line.clear(); if stdin.read_line(&mut line).unwrap_or(0) == 0 { break; } if tx.send(line.trim().to_string()).is_err() { break; } }
    });

    let manager = Manager::new().await?;
    let adapter = manager.adapters().await?.into_iter().next().ok_or(anyhow!("no Bluetooth adapter"))?;
    let mut events = adapter.events().await?;
    adapter.start_scan(ScanFilter::default()).await?;
    log!("scanning...");
    let id = loop {
        let ev = tokio::time::timeout(Duration::from_secs(30), events.next()).await
            .map_err(|_| anyhow!("no Upright GO 2 found in 30 s"))?.ok_or(anyhow!("event stream ended"))?;
        if let CentralEvent::DeviceDiscovered(id) | CentralEvent::DeviceUpdated(id) = ev {
            let p = adapter.peripheral(&id).await?;
            if let Some(pr) = p.properties().await? {
                if let Some(n) = pr.local_name.as_deref() {
                    let l = n.to_lowercase();
                    if (l.starts_with("uprightgo2") || l.starts_with("uprightgos")) && !l.contains("dfu") {
                        log!("found '{}' {} rssi {:?}", n, pr.address, pr.rssi);
                        break id;
                    }
                }
            }
        }
    };
    let p = adapter.peripheral(&id).await?;
    p.connect().await?;
    p.discover_services().await?;
    let chars: Vec<Characteristic> = p.characteristics().into_iter().collect();
    log!("connected");
    dump(&chars);

    for (x, what) in [(0x2a25u16, "serial"), (0x2a26, "firmware"), (0x2a27, "hardware"), (0x2a29, "manufacturer")] {
        if let Some(v) = read(&p, &chars, x).await { log!("INFO {} ({:04x}) = {:02x?} '{}'", what, x, v, ascii(&v)); }
    }
    for (x, what) in [(0xbab3u16, "GENERAL_SETTING (byte3 = mode)"), (0xbab5, "VIBRATION_STATUS"), (0xbab2, "delay block"), (0xbac2, "CALIBRATION_ACK"), (0xbac6, "FW_MSS_STATE"), (0xbac3, "POSTURE"), (0xbac4, "ANGLE")] {
        if let Some(v) = read(&p, &chars, x).await { log!("READ {} ({:04x}) = {:02x?}", what, x, v); }
    }

    for x in [0xbac3u16, 0xbac4, 0xbac2, 0xbad1, 0xbad2, 0xbab5, 0xbac5] { subscribe(&p, &chars, x).await; }
    println!("\n  commands: cal | scal | r XXXX | s XXXX | dump | q\n");

    let mut notifs = p.notifications().await?;
    let mut counts: BTreeMap<String, u32> = BTreeMap::new();
    let mut angle: Option<f32> = None;
    let mut angle3: Vec<f32> = vec![];
    let mut post = "?";
    let mut last_pwr: (Vec<u8>, Vec<u8>) = (vec![], vec![]);
    let mut t_angle = tokio::time::interval(Duration::from_millis(500));
    let mut t_rate = tokio::time::interval(Duration::from_secs(5));
    let mut t_pwr = tokio::time::interval(Duration::from_secs(1));
    let mut cal_at: Option<Instant> = None;
    let mut cal_checks: Vec<u64> = vec![];

    loop {
        tokio::select! {
            Some(n) = notifs.next() => {
                *counts.entry(short(&n.uuid)).or_default() += 1;
                let s = short(&n.uuid);
                match s.as_str() {
                    "bac4" if n.value.len() >= 2 => { angle = Some(i16::from_le_bytes([n.value[0], n.value[1]]) as f32 / 10.0); angle3 = n.value.chunks(2).filter(|c| c.len()==2).map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 10.0).collect(); }
                    "bac3" => {
                        let new = match n.value.first() { Some(0) => "U", Some(1) => "S", _ => "?" };
                        if new != post { log!("POSTURE -> {} {:02x?}", if new == "S" { "SLOUCHING" } else { "UPRIGHT" }, n.value); post = new; }
                    }
                    _ => {
                        let dt = cal_at.map(|t| format!(" (+{:.2}s after cal write)", t.elapsed().as_secs_f64())).unwrap_or_default();
                        log!("N {} {:02x?}{}", s, n.value, dt);
                    }
                }
            }
            Some(ev) = events.next() => {
                match ev {
                    CentralEvent::DeviceDisconnected(d) if d == id => log!("LINK DOWN"),
                    CentralEvent::DeviceConnected(d) if d == id => log!("LINK UP"),
                    _ => {}
                }
            }
            _ = t_angle.tick() => {
                if angle.is_some() { log!("A {}  posture {}", angle3.iter().map(|a| format!("{:+7.1}", a)).collect::<Vec<_>>().join(" "), post); }
                if let Some(t) = cal_at {
                    while cal_checks.first().is_some_and(|ms| t.elapsed() >= Duration::from_millis(*ms)) {
                        let ms = cal_checks.remove(0);
                        log!("CAL +{}ms: angles {:?}, posture {}, bac2 = {:02x?}", ms, angle3, post, read(&p, &chars, 0xbac2).await);
                    }
                }
            }
            _ = t_rate.tick() => {
                if !counts.is_empty() { log!("RATE/5s {:?}", counts); counts.clear(); } else { log!("RATE/5s none"); }
            }
            _ = t_pwr.tick() => {
                let b = read(&p, &chars, 0xbad1).await.unwrap_or_default();
                let c = read(&p, &chars, 0xbad2).await.unwrap_or_default();
                if (b.clone(), c.clone()) != last_pwr {
                    let state = match c.first() { Some(0) => "off charger", Some(1) => "CHARGING", Some(2) => "FULL on charger", _ => "?" };
                    log!("PWR battery {:02x?} ({}) charging {:02x?} ({})", b, battery_pct(&b), c, state);
                    last_pwr = (b, c);
                }
            }
            Some(cmd) = rx.recv() => {
                let parts: Vec<&str> = cmd.split_whitespace().collect();
                match parts.as_slice() {
                    ["cal"] | ["scal"] => {
                        let val = if parts[0] == "cal" { 0u8 } else { 2u8 };
                        log!("CAL angles before = {:?}; bac2 before = {:02x?}", angle3, read(&p, &chars, 0xbac2).await);
                        if let Some(c) = find(&chars, 0xbac1) {
                            cal_at = Some(Instant::now());
                            match p.write(&c, &[val], WriteType::WithResponse).await {
                                Ok(_) => log!("CAL wrote [{:02x}] to bac1 ({}), write acknowledged", val, if val == 0 { "START_CALIB" } else { "SILENT_CALIB" }),
                                Err(e) => log!("CAL write failed: {}", e),
                            }
                            cal_checks = vec![500, 1000, 2000, 4000, 8000];
                        }
                    }
                    ["r", x] => match u16::from_str_radix(x, 16) { Ok(x) => log!("READ {:04x} = {:02x?}", x, read(&p, &chars, x).await), Err(_) => log!("bad uuid") },
                    ["s", x] => match u16::from_str_radix(x, 16) { Ok(x) => subscribe(&p, &chars, x).await, Err(_) => log!("bad uuid") },
                    ["dump"] => dump(&chars),
                    ["q"] => { log!("quitting"); let _ = p.disconnect().await; return Ok(()); }
                    _ => println!("  commands: cal | scal | r XXXX | s XXXX | dump | q"),
                }
            }
            else => break,
        }
    }
    Ok(())
}
