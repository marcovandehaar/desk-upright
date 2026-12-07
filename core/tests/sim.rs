//! The simulated Device behind the Device seam (spec §3), as `--simulate` drives it.

use desk_upright_core::device::{Device, DeviceCommand, DeviceId};
use desk_upright_core::sim::{SimControl, SimDevice};

#[tokio::test(start_paused = true)]
async fn while_writes_fail_the_device_refuses_commands_and_keeps_its_settings() {
    let device = SimDevice::new();
    let link = device.connect(&DeviceId("SIM-GO2-1".into())).await.unwrap();
    let before = device.status();
    assert!(before.vibration);

    device.control(SimControl::FailWrites(true));
    assert!(device.status().fail_writes);
    assert!(link.send(DeviceCommand::SetVibration(false)).await.is_err());
    assert!(link.send(DeviceCommand::SetDelay(60)).await.is_err());
    assert!(device.status().vibration);
    assert_eq!(device.status().delay, before.delay);

    device.control(SimControl::FailWrites(false));
    assert!(link.send(DeviceCommand::SetVibration(false)).await.is_ok());
    assert!(!device.status().vibration);
}
