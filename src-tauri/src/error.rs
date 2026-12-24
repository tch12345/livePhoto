use device_sync::DeviceSyncError;
use livephoto_core::StorageError;
use serde::Serialize;

use crate::platform::BridgeError;

/// What the UI receives when a command fails. It shows `problem.<code>` from
/// `ui/i18n/locales`, so no user-facing text is written in Rust or Swift.
#[derive(Debug, Serialize)]
pub struct CommandError {
    code: String,
    detail: String,
}

impl CommandError {
    pub fn new(code: &str, detail: impl ToString) -> Self {
        Self { code: code.to_string(), detail: detail.to_string() }
    }

    pub fn internal(error: impl ToString) -> Self {
        Self::new("internal", error)
    }

    pub fn storage(error: impl ToString) -> Self {
        Self::new("storage_failed", error)
    }
}

impl From<BridgeError> for CommandError {
    fn from(error: BridgeError) -> Self {
        match error {
            BridgeError::Native { code, detail } => Self { code, detail },
            #[allow(unreachable_patterns)]
            other => Self::internal(other),
        }
    }
}

impl From<DeviceSyncError> for CommandError {
    fn from(error: DeviceSyncError) -> Self {
        match error {
            DeviceSyncError::Bridge(inner) => inner.into(),
            other => Self::new("usb_failed", other),
        }
    }
}

impl From<StorageError> for CommandError {
    fn from(error: StorageError) -> Self {
        match error {
            StorageError::HistoryDamaged { backup } => Self::new("history_damaged", backup.display()),
            StorageError::SettingsDamaged { backup } => Self::new("settings_damaged", backup.display()),
            other => Self::storage(other),
        }
    }
}
