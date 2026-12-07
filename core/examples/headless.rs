//! Runs the runtime against the simulated Device without any UI and prints what the Indicator
//! would show. `cargo run -p desk-upright-core --example headless`
use std::time::Duration;

use desk_upright_core::runtime::{Intent, Runtime, Shell};
use desk_upright_core::sim::{SimControl, SimDevice};
use desk_upright_core::store::Store;
use desk_upright_core::view::ViewState;

struct Print;
impl Shell for Print {
    fn show(&self, v: &ViewState) {
        println!("{:>8} | {:<22} | {:<40} | ring {:.2} batt {:?}", v.conn, v.title, v.detail, v.ring_fill, v.battery);
    }
    fn set_start_with_windows(&self, _on: bool) -> anyhow::Result<()> {
        Ok(())
    }
    fn exit(&self) {
        println!("exit");
    }
}

#[tokio::main]
async fn main() {
    let dir = std::env::temp_dir().join("desk-upright-headless");
    let _ = std::fs::remove_dir_all(&dir);
    let sim = SimDevice::new();
    let (rt, h) = Runtime::new(sim.clone(), Print, Store::new(&dir));
    let task = tokio::spawn(rt.run());
    let step = |d: u64| tokio::time::sleep(Duration::from_secs(d));
    h.send(Intent::Connect);
    step(5).await;
    sim.control(SimControl::Slouch);
    step(8).await;
    h.send(Intent::Calibrate);
    step(7).await;
    sim.control(SimControl::Charger(true));
    step(2).await;
    sim.control(SimControl::Charger(false));
    step(2).await;
    sim.control(SimControl::Drop);
    step(8).await;
    h.send(Intent::Disconnect);
    step(1).await;
    h.send(Intent::Quit);
    let _ = task.await;
    println!("settings: {}", std::fs::read_to_string(dir.join("settings.json")).unwrap_or_default());
}
