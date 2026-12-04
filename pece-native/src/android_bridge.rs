use serde::de::DeserializeOwned;
use tauri::{
    plugin::{PluginApi, PluginHandle},
    AppHandle, Runtime,
};

use crate::models::{
    DrainAlertsResponse, LaunchUpiRequest, LaunchUpiResponse, NativePlatformInfo,
    NotificationAccessResponse, OpenSettingsResponse, ScanQrResponse,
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

    pub fn is_notification_access_enabled(&self) -> crate::Result<NotificationAccessResponse> {
        self.0
            .run_mobile_plugin("isNotificationAccessEnabled", ())
            .map_err(Into::into)
    }

    pub fn open_notification_access_settings(&self) -> crate::Result<OpenSettingsResponse> {
        self.0
            .run_mobile_plugin("openNotificationAccessSettings", ())
            .map_err(Into::into)
    }

    pub fn drain_pending_native_alerts(&self) -> crate::Result<DrainAlertsResponse> {
        self.0
            .run_mobile_plugin("drainPendingNativeAlerts", ())
            .map_err(Into::into)
    }

    pub fn native_platform_info(&self) -> crate::Result<NativePlatformInfo> {
        self.0
            .run_mobile_plugin("nativePlatformInfo", ())
            .map_err(Into::into)
    }
}
