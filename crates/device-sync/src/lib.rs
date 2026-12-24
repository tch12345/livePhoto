use std::process::Command;

use livephoto_core::{ConnectedDevice, ImportOutcome};
use serde_json::Value;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum DeviceSyncError {
    #[error("failed to query macOS USB devices: {0}")]
    Command(#[from] std::io::Error),
    #[error("failed to parse USB device tree: {0}")]
    Parse(#[from] serde_json::Error),
    #[error("macOS bridge error: {0}")]
    Bridge(#[from] macos_bridge::BridgeError),
}

/// macOS 26 moved USB devices from `SPUSBDataType` to `SPUSBHostDataType`, with new field names.
/// Whichever type a macOS version does not use comes back empty or missing, so both are read.
const USB_DATA_TYPES: [&str; 2] = ["SPUSBHostDataType", "SPUSBDataType"];

/// Lists iPhones and iPads connected over USB.
pub fn list_connected_iphones() -> Result<Vec<ConnectedDevice>, DeviceSyncError> {
    let mut devices: Vec<ConnectedDevice> = Vec::new();
    for data_type in USB_DATA_TYPES {
        let output = Command::new("/usr/sbin/system_profiler")
            .args([data_type, "-json"])
            .output()?;
        if !output.status.success() || output.stdout.is_empty() {
            continue;
        }
        let report: Value = serde_json::from_slice(&output.stdout)?;
        collect_from_report(&report, &mut devices);
        if !devices.is_empty() {
            break;
        }
    }
    Ok(devices)
}

fn collect_from_report(report: &Value, out: &mut Vec<ConnectedDevice>) {
    for data_type in USB_DATA_TYPES {
        for bus in report.get(data_type).and_then(Value::as_array).into_iter().flatten() {
            collect_ios_devices(bus, out);
        }
    }
}

/// Reads the first of `keys` that the device reports.
fn field<'a>(node: &'a Value, keys: [&str; 2]) -> &'a str {
    keys.iter().find_map(|key| node.get(key)?.as_str()).unwrap_or("")
}

fn collect_ios_devices(node: &Value, out: &mut Vec<ConnectedDevice>) {
    let name = node.get("_name").and_then(Value::as_str).unwrap_or("");
    let vendor = field(node, ["USBDeviceKeyVendorID", "vendor_id"]);
    let product = field(node, ["USBDeviceKeyProductID", "product_id"]);
    let serial = field(node, ["USBDeviceKeySerialNumber", "serial_num"]);

    let vendor_lower = vendor.to_lowercase();
    let is_apple = vendor_lower.contains("0x05ac") || vendor_lower.contains("apple");
    let name_lower = name.to_lowercase();
    let model = ["iPhone", "iPad"]
        .into_iter()
        .find(|model| name_lower.contains(&model.to_lowercase()));

    if let (true, Some(model)) = (is_apple, model) {
        out.push(ConnectedDevice {
            id: if serial.is_empty() { format!("{name}:{product}") } else { serial.to_string() },
            name: name.to_string(),
            model: model.to_string(),
            connection: "USB".to_string(),
            serial: serial.to_string(),
            vendor_id: vendor.to_string(),
            product_id: product.to_string(),
        });
    }

    for child in node.get("_items").and_then(Value::as_array).into_iter().flatten() {
        collect_ios_devices(child, out);
    }
}

/// Imports a generated Live Photo into macOS Photos (auto-syncs losslessly to iPhone via iCloud Photos).
pub fn import_via_photos(image_path: &str, video_path: &str) -> Result<ImportOutcome, DeviceSyncError> {
    Ok(macos_bridge::import_to_macos_photos(image_path, video_path)?)
}

/// Shares a generated Live Photo straight to iPhone via macOS AirDrop.
pub fn send_via_airdrop(
    image_path: &str,
    video_path: &str,
    pvt_path: &str,
) -> Result<ImportOutcome, DeviceSyncError> {
    Ok(macos_bridge::airdrop_live_photo(image_path, video_path, pvt_path)?)
}

/// Opens macOS Photos app so the user can immediately verify the imported Live Photo.
pub fn open_photos_app() -> Result<(), DeviceSyncError> {
    Command::new("open").args(["-a", "Photos"]).spawn()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn devices_in(report: Value) -> Vec<ConnectedDevice> {
        let mut devices = Vec::new();
        collect_from_report(&report, &mut devices);
        devices
    }

    #[test]
    fn detects_iphone_behind_hub_on_older_macos() {
        let devices = devices_in(json!({ "SPUSBDataType": [{ "_name": "USB31Bus", "_items": [{
            "_name": "USB Hub",
            "_items": [
                { "_name": "iPhone", "vendor_id": "0x05ac (Apple Inc.)", "product_id": "0x12a8", "serial_num": "00008130-TEST" },
                { "_name": "External SSD", "vendor_id": "0x0781", "product_id": "0x55af" },
            ],
        }] }] }));
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].id, "00008130-TEST");
        assert_eq!(devices[0].connection, "USB");
    }

    #[test]
    fn detects_iphone_on_newer_macos() {
        let devices = devices_in(json!({ "SPUSBHostDataType": [{ "_name": "USB 3.1 Bus", "_items": [
            {
                "_name": "iPhone",
                "USBDeviceKeyVendorID": "0x05ac",
                "USBDeviceKeyVendorName": "Apple Inc.",
                "USBDeviceKeyProductID": "0x12a8",
                "USBDeviceKeySerialNumber": "00008150TEST",
            },
            { "_name": "USB Storage", "USBDeviceKeyVendorID": "0x05e3" },
        ] }] }));
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].serial, "00008150TEST");
        assert_eq!(devices[0].model, "iPhone");
    }

    /// Needs an unlocked iPhone on a cable: `cargo test -p device-sync -- --ignored`.
    #[test]
    #[ignore = "needs a connected iPhone"]
    fn detects_the_real_connected_iphone() {
        assert!(!list_connected_iphones().expect("query USB").is_empty());
    }
}
