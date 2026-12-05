use serde::de::DeserializeOwned;
use tauri::{plugin::PluginApi, AppHandle, Runtime};

use crate::models::{
    AckAlertsRequest, AckAlertsResponse, BoolFlagResponse, LaunchUpiRequest, LaunchUpiResponse,
    NativePlatformInfo, OpenSettingsResponse, PeekAlertsResponse, ScanQrResponse,
    SyncBankSmsRequest, SyncBankSmsResponse, TriggerHapticRequest, TriggerHapticResponse,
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
                "ios_paste_fallback".into()
            } else {
                "desktop_paste_fallback".into()
            }),
        })
    }

    pub fn launch_upi_intent(&self, _req: LaunchUpiRequest) -> crate::Result<LaunchUpiResponse> {
        Ok(LaunchUpiResponse {
            launched: false,
            mode: if cfg!(target_os = "ios") {
                "ios_fallback".into()
            } else {
                "desktop_fallback".into()
            },
            copied_vpa: None,
            error: Some("UPI app launch requires an Android or iOS UPI handler.".into()),
        })
    }

    pub fn is_notification_access_enabled(&self) -> crate::Result<BoolFlagResponse> {
        Ok(BoolFlagResponse { enabled: false })
    }

    pub fn open_notification_access_settings(&self) -> crate::Result<OpenSettingsResponse> {
        Ok(OpenSettingsResponse { opened: false })
    }

    pub fn open_app_info_settings(&self) -> crate::Result<OpenSettingsResponse> {
        Ok(OpenSettingsResponse { opened: false })
    }

    pub fn open_autostart_settings(&self) -> crate::Result<OpenSettingsResponse> {
        Ok(OpenSettingsResponse { opened: false })
    }

    pub fn is_battery_optimization_ignored(&self) -> crate::Result<BoolFlagResponse> {
        Ok(BoolFlagResponse { enabled: false })
    }

    pub fn request_battery_optimization(&self) -> crate::Result<OpenSettingsResponse> {
        Ok(OpenSettingsResponse { opened: false })
    }

    pub fn peek_pending_native_alerts(&self) -> crate::Result<PeekAlertsResponse> {
        Ok(PeekAlertsResponse { alerts: Vec::new() })
    }

    pub fn ack_pending_native_alerts(
        &self,
        _req: AckAlertsRequest,
    ) -> crate::Result<AckAlertsResponse> {
        Ok(AckAlertsResponse { remaining: 0 })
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
            battery_optimization_ignored: false,
            service_connected: false,
            pending_alert_count: 0,
        })
    }

    pub fn sync_bank_sms(&self, _req: SyncBankSmsRequest) -> crate::Result<SyncBankSmsResponse> {
        Ok(SyncBankSmsResponse {
            granted: false,
            permission_requested: false,
            alerts: Vec::new(),
            scanned_count: 0,
            error: Some("SMS inbox sync is only supported on Android.".into()),
        })
    }

    pub fn trigger_haptic(&self, _req: TriggerHapticRequest) -> crate::Result<TriggerHapticResponse> {
        Ok(TriggerHapticResponse { triggered: false })
    }
}
