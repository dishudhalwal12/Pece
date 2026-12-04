use tauri::{AppHandle, Runtime, command};

use crate::{PeceNativeExt, Result};
use crate::models::{
    DrainAlertsResponse, LaunchUpiRequest, LaunchUpiResponse, NativePlatformInfo,
    NotificationAccessResponse, OpenSettingsResponse, ScanQrResponse,
};

#[command]
pub(crate) async fn scan_upi_qr<R: Runtime>(app: AppHandle<R>) -> Result<ScanQrResponse> {
    app.pece_native().scan_upi_qr()
}

#[command]
pub(crate) async fn launch_upi_intent<R: Runtime>(
    app: AppHandle<R>,
    uri: String,
) -> Result<LaunchUpiResponse> {
    app.pece_native().launch_upi_intent(LaunchUpiRequest { uri })
}

#[command]
pub(crate) async fn is_notification_access_enabled<R: Runtime>(
    app: AppHandle<R>,
) -> Result<NotificationAccessResponse> {
    app.pece_native().is_notification_access_enabled()
}

#[command]
pub(crate) async fn open_notification_access_settings<R: Runtime>(
    app: AppHandle<R>,
) -> Result<OpenSettingsResponse> {
    app.pece_native().open_notification_access_settings()
}

#[command]
pub(crate) async fn drain_pending_native_alerts<R: Runtime>(
    app: AppHandle<R>,
) -> Result<DrainAlertsResponse> {
    app.pece_native().drain_pending_native_alerts()
}

#[command]
pub(crate) async fn native_platform_info<R: Runtime>(
    app: AppHandle<R>,
) -> Result<NativePlatformInfo> {
    app.pece_native().native_platform_info()
}
