use serde::de::DeserializeOwned;
use tauri::{
    plugin::{PluginApi, PluginHandle},
    AppHandle, Runtime,
};

use crate::models::{
    AckAlertsRequest, AckAlertsResponse, BoolFlagResponse, LaunchUpiRequest, LaunchUpiResponse,
    NativePlatformInfo, OpenSettingsResponse, PeekAlertsResponse, ScanQrResponse,
    SyncBankSmsRequest, SyncBankSmsResponse, TriggerHapticRequest, TriggerHapticResponse,
};

const PLUGIN_IDENTIFIER: &str = "com.pece.nativebridge";

pub fn init<R: Runtime, C: DeserializeOwned>(
    _app: &AppHandle<R>,
    api: PluginApi<R, C>,
) -> crate::Result<PeceNative<R>> {
    let handle = api.register_android_plugin(PLUGIN_IDENTIFIER, "PeceNativePlugin")?;
    Ok(PeceNative(handle))
}

pub struct PeceNative<R: Runtime>(PluginHandle<R>);

impl<R: Runtime> PeceNative<R> {
    pub fn scan_upi_qr(&self) -> crate::Result<ScanQrResponse> {
        self.0.run_mobile_plugin("scanUpiQr", ()).map_err(Into::into)
    }

    pub fn launch_upi_intent(&self, req: LaunchUpiRequest) -> crate::Result<LaunchUpiResponse> {
        self.0
            .run_mobile_plugin("launchUpiIntent", req)
            .map_err(Into::into)
    }

    pub fn is_notification_access_enabled(&self) -> crate::Result<BoolFlagResponse> {
        self.0
            .run_mobile_plugin("isNotificationAccessEnabled", ())
            .map_err(Into::into)
    }

    pub fn open_notification_access_settings(&self) -> crate::Result<OpenSettingsResponse> {
        self.0
            .run_mobile_plugin("openNotificationAccessSettings", ())
            .map_err(Into::into)
    }

    pub fn open_app_info_settings(&self) -> crate::Result<OpenSettingsResponse> {
        self.0
            .run_mobile_plugin("openAppInfoSettings", ())
            .map_err(Into::into)
    }

    pub fn open_autostart_settings(&self) -> crate::Result<OpenSettingsResponse> {
        self.0
            .run_mobile_plugin("openAutostartSettings", ())
            .map_err(Into::into)
    }

    pub fn is_battery_optimization_ignored(&self) -> crate::Result<BoolFlagResponse> {
        self.0
            .run_mobile_plugin("isBatteryOptimizationIgnored", ())
            .map_err(Into::into)
    }

    pub fn request_battery_optimization(&self) -> crate::Result<OpenSettingsResponse> {
        self.0
            .run_mobile_plugin("requestBatteryOptimization", ())
            .map_err(Into::into)
    }

    pub fn peek_pending_native_alerts(&self) -> crate::Result<PeekAlertsResponse> {
        self.0
            .run_mobile_plugin("peekPendingNativeAlerts", ())
            .map_err(Into::into)
    }

    pub fn ack_pending_native_alerts(
        &self,
        req: AckAlertsRequest,
    ) -> crate::Result<AckAlertsResponse> {
        self.0
            .run_mobile_plugin("ackPendingNativeAlerts", req)
            .map_err(Into::into)
    }

    pub fn native_platform_info(&self) -> crate::Result<NativePlatformInfo> {
        self.0
            .run_mobile_plugin("nativePlatformInfo", ())
            .map_err(Into::into)
    }

    pub fn sync_bank_sms(&self, req: SyncBankSmsRequest) -> crate::Result<SyncBankSmsResponse> {
        self.0
            .run_mobile_plugin("syncBankSms", req)
            .map_err(Into::into)
    }

    pub fn trigger_haptic(&self, req: TriggerHapticRequest) -> crate::Result<TriggerHapticResponse> {
        self.0
            .run_mobile_plugin("triggerHaptic", req)
            .map_err(Into::into)
    }
}
