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

/// Detects connected iPhones / iPads over USB using macOS `system_profiler SPUSBDataType -json`.
pub fn list_connected_iphones() -> Result<Vec<ConnectedDevice>, DeviceSyncError> {
    let output = Command::new("/usr/sbin/system_profiler")
        .args(["SPUSBDataType", "-json"])
        .output()?;

    if !output.status.success() {
        return Ok(Vec::new());
    }

    let root: Value = serde_json::from_slice(&output.stdout)?;
    let mut devices = Vec::new();
    if let Some(buses) = root.get("SPUSBDataType").and_then(|v| v.as_array()) {
        for bus in buses {
            collect_ios_devices(bus, &mut devices);
        }
    }
    Ok(devices)
}

fn collect_ios_devices(node: &Value, out: &mut Vec<ConnectedDevice>) {
    if let Some(obj) = node.as_object() {
        let name = obj.get("_name").and_then(|v| v.as_str()).unwrap_or("");
        let vendor = obj.get("vendor_id").and_then(|v| v.as_str()).unwrap_or("");
        let product = obj.get("product_id").and_then(|v| v.as_str()).unwrap_or("");
        let serial = obj.get("serial_num").and_then(|v| v.as_str()).unwrap_or("");

        let is_apple = vendor.to_lowercase().contains("0x05ac")
            || vendor.to_lowercase().contains("apple");
        let lower_name = name.to_lowercase();
        let is_ios = lower_name.contains("iphone") || lower_name.contains("ipad");

        if is_apple && is_ios {
            let id = if serial.is_empty() {
                format!("{}:{}", name, product)
            } else {
                serial.to_string()
            };
            out.push(ConnectedDevice {
                id,
                name: name.to_string(),
                model: if lower_name.contains("iphone") {
                    "iPhone (USB 已连接)".to_string()
                } else {
                    "iPad (USB 已连接)".to_string()
                },
                connection: "USB".to_string(),
                serial: serial.to_string(),
                vendor_id: vendor.to_string(),
                product_id: product.to_string(),
            });
        }

        if let Some(children) = obj.get("_items").and_then(|v| v.as_array()) {
            for child in children {
                collect_ios_devices(child, out);
            }
        }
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

    #[test]
    fn detects_nested_apple_iphone_in_usb_tree() {
        let tree = json!({
            "_name": "USB31Bus",
            "_items": [
                {
                    "_name": "USB Hub",
                    "_items": [
                        {
                            "_name": "iPhone",
                            "vendor_id": "0x05ac (Apple Inc.)",
                            "product_id": "0x12a8",
                            "serial_num": "00008130-TEST"
                        },
                        {
                            "_name": "External SSD",
                            "vendor_id": "0x0781",
                            "product_id": "0x55af"
                        }
                    ]
                }
            ]
        });

        let mut devices = Vec::new();
        collect_ios_devices(&tree, &mut devices);
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].id, "00008130-TEST");
        assert_eq!(devices[0].connection, "USB");
    }
}
