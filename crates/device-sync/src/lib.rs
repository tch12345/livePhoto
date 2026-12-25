#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;
use std::process::Command;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

use livephoto_core::{ConnectedDevice, DeviceVideoItem, ImportOutcome, PulledVideo};
use serde_json::Value;
use thiserror::Error;

#[cfg(target_os = "macos")]
use macos_bridge as bridge;
#[cfg(target_os = "windows")]
use windows_bridge as bridge;

#[derive(Debug, Error)]
pub enum DeviceSyncError {
    #[error("failed to query USB devices: {0}")]
    Command(#[from] std::io::Error),
    #[error("failed to parse USB device tree: {0}")]
    Parse(#[from] serde_json::Error),
    #[error("platform bridge error: {0}")]
    Bridge(#[from] bridge::BridgeError),
}

/// macOS 26 moved USB devices from `SPUSBDataType` to `SPUSBHostDataType`, with new field names.
/// Whichever type a macOS version does not use comes back empty or missing, so both are read.
#[cfg(any(target_os = "macos", test))]
const USB_DATA_TYPES: [&str; 2] = ["SPUSBHostDataType", "SPUSBDataType"];

/// Lists iPhones and iPads connected over USB.
#[cfg(target_os = "macos")]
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
    if !devices.is_empty() {
        enrich_with_devicectl(&mut devices);
    }
    Ok(devices)
}

/// Lists iPhones and iPads connected over USB on Windows via PowerShell PnP query (`VID_05AC`).
#[cfg(target_os = "windows")]
pub fn list_connected_iphones() -> Result<Vec<ConnectedDevice>, DeviceSyncError> {
    let script = "Get-PnpDevice -Status OK | Where-Object { $_.InstanceId -match 'VID_05AC' -and ($_.FriendlyName -match 'iPhone|iPad|Apple Mobile Device') } | Select-Object FriendlyName,InstanceId | ConvertTo-Json -Compress";
    let output = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()?;
    if !output.status.success() || output.stdout.is_empty() {
        return Ok(Vec::new());
    }
    let report: Value = serde_json::from_slice(&output.stdout)?;
    Ok(parse_windows_pnp_report(&report))
}

#[cfg(any(target_os = "windows", test))]
fn parse_windows_pnp_report(report: &Value) -> Vec<ConnectedDevice> {
    let entries: Vec<&Value> = match report {
        Value::Array(arr) => arr.iter().collect(),
        Value::Object(_) => vec![report],
        _ => Vec::new(),
    };
    let mut devices: Vec<ConnectedDevice> = Vec::new();
    for entry in entries {
        let name = entry.get("FriendlyName").and_then(Value::as_str).unwrap_or("Apple iPhone");
        let instance_id = entry.get("InstanceId").and_then(Value::as_str).unwrap_or("");
        let lower = name.to_lowercase();
        let is_composite_driver = lower.contains("apple mobile device");
        let is_child_interface = instance_id.contains("&MI_");
        let model = if lower.contains("ipad") { "iPad" } else { "iPhone" };
        let serial = instance_id.rsplit('\\').next().unwrap_or("").to_string();
        let pid = extract_windows_pid(instance_id).unwrap_or_default();

        // Windows lists the same plugged-in iPhone/iPad twice: once as the parent USBDevice
        // ("Apple Mobile Device USB Composite Device", real hardware serial) and once as the
        // child WPD interface ("Apple iPad" / "Apple iPhone", instance ID containing `&MI_00`).
        // Merge matching PID entries ONLY when pairing a child interface with a composite entry
        // (never merge two distinct hardware serials when multiple iPhones/iPads are plugged in).
        if let Some(existing) = devices.iter_mut().find(|d| {
            let same_serial = !is_child_interface && !serial.is_empty() && d.serial == serial;
            let existing_is_composite = d.name.to_lowercase().contains("apple mobile device");
            let pairs_child_and_parent = !pid.is_empty()
                && d.product_id == pid
                && ((is_child_interface && existing_is_composite)
                    || (is_composite_driver && d.serial.is_empty()));
            same_serial || pairs_child_and_parent
        }) {
            if !is_composite_driver {
                existing.name = name.to_string();
                existing.model = model.to_string();
            }
            if !is_child_interface && !serial.is_empty() {
                existing.serial = serial.clone();
                existing.id = serial;
            }
            continue;
        }

        let clean_serial = if is_child_interface { String::new() } else { serial.clone() };
        devices.push(ConnectedDevice {
            id: if clean_serial.is_empty() {
                if !pid.is_empty() { pid.clone() } else { name.to_string() }
            } else {
                clean_serial.clone()
            },
            name: name.to_string(),
            model: model.to_string(),
            connection: "USB".to_string(),
            serial: clean_serial,
            vendor_id: "0x05ac".to_string(),
            product_id: pid,
            ios_version: None,
            marketing_name: None,
        });
    }
    devices
}

#[cfg(any(target_os = "windows", test))]
fn extract_windows_pid(instance_id: &str) -> Option<String> {
    let start = instance_id.find("PID_")? + 4;
    let hex: String = instance_id[start..]
        .chars()
        .take_while(|c| c.is_ascii_hexdigit())
        .collect();
    (!hex.is_empty()).then(|| format!("0x{}", hex.to_ascii_lowercase()))
}

/// Best-effort enrichment via `xcrun devicectl` to attach marketing model (e.g. "iPhone 16 Pro")
/// and iOS version. Silently skipped if Xcode / devicectl is unavailable.
#[cfg(target_os = "macos")]
fn enrich_with_devicectl(devices: &mut [ConnectedDevice]) {
    let Ok(output) = Command::new("/usr/bin/xcrun")
        .args(["devicectl", "list", "devices", "--json-output", "-"])
        .output()
    else {
        return;
    };
    if !output.status.success() || output.stdout.is_empty() {
        return;
    }
    if let Ok(report) = serde_json::from_slice::<Value>(&output.stdout) {
        apply_devicectl_report(&report, devices);
    }
}

#[cfg(any(target_os = "macos", test))]
fn apply_devicectl_report(report: &Value, devices: &mut [ConnectedDevice]) {
    let Some(entries) = report
        .get("result")
        .and_then(|r| r.get("devices"))
        .and_then(Value::as_array)
    else {
        return;
    };

    for dev in devices.iter_mut() {
        let normalized_serial = dev.serial.replace('-', "").to_lowercase();
        let matched = entries.iter().find(|entry| {
            let udid = entry
                .pointer("/hardwareProperties/udid")
                .and_then(Value::as_str)
                .unwrap_or("")
                .replace('-', "")
                .to_lowercase();
            let hw_serial = entry
                .pointer("/hardwareProperties/serialNumber")
                .and_then(Value::as_str)
                .unwrap_or("")
                .replace('-', "")
                .to_lowercase();
            (!normalized_serial.is_empty() && (udid == normalized_serial || hw_serial == normalized_serial))
                || (entries.len() == 1
                    && entry
                        .pointer("/hardwareProperties/platform")
                        .and_then(Value::as_str)
                        .is_some_and(|p| p.eq_ignore_ascii_case("iOS")))
        });

        if let Some(entry) = matched {
            if let Some(name) = entry.pointer("/deviceProperties/name").and_then(Value::as_str) {
                if !name.is_empty() {
                    dev.name = name.to_string();
                }
            }
            if let Some(marketing) = entry
                .pointer("/hardwareProperties/marketingName")
                .and_then(Value::as_str)
            {
                if !marketing.is_empty() {
                    dev.marketing_name = Some(marketing.to_string());
                }
            }
            if let Some(os_ver) = entry
                .pointer("/deviceProperties/osVersionNumber")
                .and_then(Value::as_str)
            {
                if !os_ver.is_empty() {
                    dev.ios_version = Some(os_ver.to_string());
                }
            }
        }
    }
}

#[cfg(any(target_os = "macos", test))]
fn collect_from_report(report: &Value, out: &mut Vec<ConnectedDevice>) {
    for data_type in USB_DATA_TYPES {
        for bus in report.get(data_type).and_then(Value::as_array).into_iter().flatten() {
            collect_ios_devices(bus, out);
        }
    }
}

/// Reads the first of `keys` that the device reports.
#[cfg(any(target_os = "macos", test))]
fn field<'a>(node: &'a Value, keys: [&str; 2]) -> &'a str {
    keys.iter().find_map(|key| node.get(key)?.as_str()).unwrap_or("")
}

#[cfg(any(target_os = "macos", test))]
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
            ios_version: None,
            marketing_name: None,
        });
    }

    for child in node.get("_items").and_then(Value::as_array).into_iter().flatten() {
        collect_ios_devices(child, out);
    }
}

/// Imports a generated Live Photo into macOS Photos (auto-syncs losslessly to iPhone via iCloud Photos).
pub fn import_via_photos(image_path: &str, video_path: &str) -> Result<ImportOutcome, DeviceSyncError> {
    Ok(bridge::import_to_macos_photos(image_path, video_path)?)
}

/// Shares a generated Live Photo straight to iPhone via macOS AirDrop.
pub fn send_via_airdrop(
    image_path: &str,
    video_path: &str,
    pvt_path: &str,
) -> Result<ImportOutcome, DeviceSyncError> {
    Ok(bridge::airdrop_live_photo(image_path, video_path, pvt_path)?)
}

/// Opens macOS Photos app (or Windows Photos on Windows).
pub fn open_photos_app() -> Result<(), DeviceSyncError> {
    #[cfg(target_os = "macos")]
    {
        Command::new("open").args(["-a", "Photos"]).spawn()?;
    }
    #[cfg(target_os = "windows")]
    {
        Command::new("cmd")
            .args(["/C", "start", "", "ms-photos:"])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()?;
    }
    Ok(())
}

/// Opens macOS Image Capture (or Windows "This PC" in Explorer to browse iPhone DCIM).
pub fn open_image_capture_app() -> Result<(), DeviceSyncError> {
    #[cfg(target_os = "macos")]
    {
        Command::new("open").args(["-a", "Image Capture"]).spawn()?;
    }
    #[cfg(target_os = "windows")]
    {
        Command::new("explorer.exe").arg("shell:MyComputerFolder").spawn()?;
    }
    Ok(())
}

/// Lists videos stored on the connected iPhone via macOS ImageCaptureCore (read-only).
pub fn list_iphone_videos() -> Result<Vec<DeviceVideoItem>, DeviceSyncError> {
    Ok(bridge::list_iphone_videos()?)
}

/// Downloads a video from the connected iPhone into `dest_dir` without erasing it from the phone.
pub fn pull_iphone_video(item_name: &str, dest_dir: &str) -> Result<PulledVideo, DeviceSyncError> {
    Ok(bridge::pull_iphone_video(item_name, dest_dir)?)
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

    #[test]
    fn enriches_device_with_devicectl_report() {
        let mut devices = devices_in(json!({ "SPUSBHostDataType": [{ "_name": "USB 3.1 Bus", "_items": [
            {
                "_name": "iPhone",
                "USBDeviceKeyVendorID": "0x05ac",
                "USBDeviceKeyProductID": "0x12a8",
                "USBDeviceKeySerialNumber": "00008140001A45283C84001C",
            },
        ] }] }));
        apply_devicectl_report(
            &json!({
                "result": {
                    "devices": [{
                        "deviceProperties": {
                            "name": "Alex's iPhone",
                            "osVersionNumber": "18.3"
                        },
                        "hardwareProperties": {
                            "platform": "iOS",
                            "udid": "00008140-001A45283C84001C",
                            "marketingName": "iPhone 16 Pro"
                        }
                    }]
                }
            }),
            &mut devices,
        );
        assert_eq!(devices[0].name, "Alex's iPhone");
        assert_eq!(devices[0].marketing_name.as_deref(), Some("iPhone 16 Pro"));
        assert_eq!(devices[0].ios_version.as_deref(), Some("18.3"));
    }

    #[test]
    fn detects_iphone_on_windows_pnp_json() {
        let devices = parse_windows_pnp_report(&json!({
            "FriendlyName": "Apple iPhone",
            "InstanceId": "USB\\VID_05AC&PID_12A8\\00008140WIN1234"
        }));
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].model, "iPhone");
        assert_eq!(devices[0].serial, "00008140WIN1234");
    }

    #[test]
    fn merges_windows_wpd_and_composite_entries_for_same_ipad() {
        let devices = parse_windows_pnp_report(&json!([
            {
                "FriendlyName": "Apple iPad",
                "InstanceId": "USB\\VID_05AC&PID_12AB&MI_00\\7&381AC7BE&0&0000"
            },
            {
                "FriendlyName": "Apple Mobile Device USB Composite Device",
                "InstanceId": "USB\\VID_05AC&PID_12AB\\00008103000548440EFA201E"
            }
        ]));
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].name, "Apple iPad");
        assert_eq!(devices[0].model, "iPad");
        assert_eq!(devices[0].serial, "00008103000548440EFA201E");
    }

    #[test]
    fn keeps_two_distinct_iphones_separate_on_windows() {
        let devices = parse_windows_pnp_report(&json!([
            {
                "FriendlyName": "Apple Mobile Device USB Composite Device",
                "InstanceId": "USB\\VID_05AC&PID_12A8\\SERIAL_ONE"
            },
            {
                "FriendlyName": "Apple Mobile Device USB Composite Device",
                "InstanceId": "USB\\VID_05AC&PID_12A8\\SERIAL_TWO"
            }
        ]));
        assert_eq!(devices.len(), 2);
        assert_eq!(devices[0].serial, "SERIAL_ONE");
        assert_eq!(devices[1].serial, "SERIAL_TWO");
    }

    /// Needs an unlocked iPhone on a cable: `cargo test -p device-sync -- --ignored`.
    #[test]
    #[ignore = "needs a connected iPhone"]
    fn detects_the_real_connected_iphone() {
        assert!(!list_connected_iphones().expect("query USB").is_empty());
    }
}
