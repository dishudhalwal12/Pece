use tauri::{AppHandle, Runtime, command};

use crate::{PeceNativeExt, Result};
use crate::models::{
    AckAlertsRequest, AckAlertsResponse, BoolFlagResponse, LaunchUpiRequest, LaunchUpiResponse,
    NativePlatformInfo, OpenSettingsResponse, PeekAlertsResponse, ScanQrResponse,
    SyncBankSmsRequest, SyncBankSmsResponse, TriggerHapticRequest, TriggerHapticResponse,
};

#[command]
pub(crate) async fn scan_upi_qr<R: Runtime>(app: AppHandle<R>) -> Result<ScanQrResponse> {
    app.pece_native().scan_upi_qr()
}

#[command]
pub(crate) async fn launch_upi_intent<R: Runtime>(
    app: AppHandle<R>,
    uri: String,
    preferred_app: Option<String>,
) -> Result<LaunchUpiResponse> {
    app.pece_native()
        .launch_upi_intent(LaunchUpiRequest { uri, preferred_app })
}

#[command]
pub(crate) async fn is_notification_access_enabled<R: Runtime>(
    app: AppHandle<R>,
) -> Result<BoolFlagResponse> {
    app.pece_native().is_notification_access_enabled()
}

#[command]
pub(crate) async fn open_notification_access_settings<R: Runtime>(
    app: AppHandle<R>,
) -> Result<OpenSettingsResponse> {
    app.pece_native().open_notification_access_settings()
}

#[command]
pub(crate) async fn open_app_info_settings<R: Runtime>(
    app: AppHandle<R>,
) -> Result<OpenSettingsResponse> {
    app.pece_native().open_app_info_settings()
}

#[command]
pub(crate) async fn open_autostart_settings<R: Runtime>(
    app: AppHandle<R>,
) -> Result<OpenSettingsResponse> {
    app.pece_native().open_autostart_settings()
}

#[command]
pub(crate) async fn is_battery_optimization_ignored<R: Runtime>(
    app: AppHandle<R>,
) -> Result<BoolFlagResponse> {
    app.pece_native().is_battery_optimization_ignored()
}

#[command]
pub(crate) async fn request_battery_optimization<R: Runtime>(
    app: AppHandle<R>,
) -> Result<OpenSettingsResponse> {
    app.pece_native().request_battery_optimization()
}

#[command]
pub(crate) async fn peek_pending_native_alerts<R: Runtime>(
    app: AppHandle<R>,
) -> Result<PeekAlertsResponse> {
    app.pece_native().peek_pending_native_alerts()
}

#[command]
pub(crate) async fn ack_pending_native_alerts<R: Runtime>(
    app: AppHandle<R>,
    alert_ids: Vec<String>,
) -> Result<AckAlertsResponse> {
    app.pece_native()
        .ack_pending_native_alerts(AckAlertsRequest { alert_ids })
}

#[command]
pub(crate) async fn native_platform_info<R: Runtime>(
    app: AppHandle<R>,
) -> Result<NativePlatformInfo> {
    app.pece_native().native_platform_info()
}

#[command]
pub(crate) async fn sync_bank_sms<R: Runtime>(
    app: AppHandle<R>,
    days: Option<u32>,
) -> Result<SyncBankSmsResponse> {
    app.pece_native().sync_bank_sms(SyncBankSmsRequest { days })
}

#[command]
pub(crate) async fn trigger_haptic<R: Runtime>(
    app: AppHandle<R>,
    style: String,
) -> Result<TriggerHapticResponse> {
    app.pece_native()
        .trigger_haptic(TriggerHapticRequest { style })
}
