//! Linux desktop audio access is determined by whether the input device can open.

use cpal::traits::{DeviceTrait, HostTrait};
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PermissionStatus {
    NotDetermined,
    Granted,
    Denied,
    Restricted,
}

impl PermissionStatus {
    pub fn is_granted(self) -> bool {
        matches!(self, Self::Granted)
    }
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionSnapshot {
    pub microphone: PermissionStatus,
    pub accessibility: PermissionStatus,
    pub speech_recognition: PermissionStatus,
}

impl PermissionSnapshot {
    pub fn can_capture(&self) -> bool {
        self.microphone.is_granted()
    }

    pub fn can_insert(&self) -> bool {
        // The Linux delivery path is the clipboard and does not require Accessibility.
        true
    }
}

pub fn is_ad_hoc() -> bool {
    false
}

pub fn snapshot() -> PermissionSnapshot {
    let microphone = if cpal::default_host()
        .default_input_device()
        .and_then(|device| device.default_input_config().ok())
        .is_some()
    {
        PermissionStatus::Granted
    } else {
        PermissionStatus::Denied
    };

    PermissionSnapshot {
        microphone,
        accessibility: PermissionStatus::Restricted,
        speech_recognition: PermissionStatus::Restricted,
    }
}

pub fn request_microphone_access() -> PermissionStatus {
    match crate::audio::recorder::open_input_for_permission_check() {
        Ok(()) => PermissionStatus::Granted,
        Err(error) => {
            tracing::warn!(%error, "microphone check failed");
            PermissionStatus::Denied
        }
    }
}

pub fn request_speech_access() -> PermissionStatus {
    PermissionStatus::Restricted
}

pub fn request_accessibility_access() -> PermissionStatus {
    PermissionStatus::Restricted
}

pub fn repair_accessibility_access(_: &str) -> Result<PermissionStatus, String> {
    Ok(PermissionStatus::Restricted)
}

pub fn open_accessibility_settings() {}

pub fn open_microphone_settings() {}
