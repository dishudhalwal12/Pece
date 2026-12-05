use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanQrResponse {
    pub raw_value: Option<String>,
    #[serde(default)]
    pub cancelled: bool,
    #[serde(default)]
    pub unavailable_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchUpiRequest {
    pub uri: String,
    #[serde(default)]
    pub preferred_app: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchUpiResponse {
    pub launched: bool,
    #[serde(default)]
    pub mode: String,
    #[serde(default)]
    pub copied_vpa: Option<String>,
    #[serde(default)]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BoolFlagResponse {
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenSettingsResponse {
    pub opened: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeAlertPayload {
    #[serde(default)]
    pub alert_id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub body: String,
    pub raw_text: String,
    #[serde(default)]
    pub source_app: String,
    #[serde(default)]
    pub package_name: String,
    #[serde(default)]
    pub timestamp: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeekAlertsResponse {
    #[serde(default)]
    pub alerts: Vec<NativeAlertPayload>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AckAlertsRequest {
    pub alert_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AckAlertsResponse {
    pub remaining: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativePlatformInfo {
    pub platform: String,
    pub has_qr_scanner: bool,
    pub has_notification_listener: bool,
    pub notification_access_enabled: bool,
    #[serde(default)]
    pub battery_optimization_ignored: bool,
    #[serde(default)]
    pub service_connected: bool,
    #[serde(default)]
    pub pending_alert_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncBankSmsRequest {
    #[serde(default)]
    pub days: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncBankSmsResponse {
    #[serde(default)]
    pub granted: bool,
    #[serde(default)]
    pub permission_requested: bool,
    #[serde(default)]
    pub alerts: Vec<NativeAlertPayload>,
    #[serde(default)]
    pub scanned_count: usize,
    #[serde(default)]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TriggerHapticRequest {
    pub style: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TriggerHapticResponse {
    pub triggered: bool,
}
