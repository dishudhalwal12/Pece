use serde::de::DeserializeOwned;
use tauri::{plugin::PluginApi, AppHandle, Runtime};

use crate::models::{
    DrainAlertsResponse, LaunchUpiRequest, LaunchUpiResponse, NativePlatformInfo,
    NotificationAccessResponse, OpenSettingsResponse, ScanQrResponse,
};

pub fn init<R: Runtime, C: DeserializeOwned>(
    app: &AppHandle<R>,
    _api: PluginApi<R, C>,
) -> crate::Result<PeceNative<R>> {
    Ok(PeceNative(app.clone()))
}

pub struct PeceNative<R: Runtime>(#[allow(dead_code)] AppHandle<R>);

impl<R: Runtime> PeceNative<R> {
    pub fn scan_upi_qr(&self) -> crate::Result<ScanQrResponse> {
        Ok(ScanQrResponse {
            raw_value: None,
            cancelled: false,
            unavailable_reason: Some(if cfg!(target_os = "ios") {
                "ios_viewfinder_fallback".into()
            } else {
                "desktop_viewfinder_fallback".into()
            }),
        })
    }

    pub fn launch_upi_intent(&self, _req: LaunchUpiRequest) -> crate::Result<LaunchUpiResponse> {
        Ok(LaunchUpiResponse {
            launched: false,
            mode: if cfg!(target_os = "ios") {
                "ios_sim_fallback".into()
            } else {
                "desktop_fallback".into()
            },
        })
    }

    pub fn is_notification_access_enabled(&self) -> crate::Result<NotificationAccessResponse> {
        Ok(NotificationAccessResponse { enabled: false })
    }

    pub fn open_notification_access_settings(&self) -> crate::Result<OpenSettingsResponse> {
        Ok(OpenSettingsResponse { opened: false })
    }

    pub fn drain_pending_native_alerts(&self) -> crate::Result<DrainAlertsResponse> {
        Ok(DrainAlertsResponse { alerts: Vec::new() })
    }

    pub fn native_platform_info(&self) -> crate::Result<NativePlatformInfo> {
        Ok(NativePlatformInfo {
            platform: if cfg!(target_os = "ios") {
                "ios".into()
            } else {
                "desktop".into()
            },
            has_qr_scanner: false,
            has_notification_listener: false,
            notification_access_enabled: false,
        })
    }
}
