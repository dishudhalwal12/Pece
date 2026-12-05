const COMMANDS: &[&str] = &[
    "scan_upi_qr",
    "launch_upi_intent",
    "is_notification_access_enabled",
    "open_notification_access_settings",
    "open_app_info_settings",
    "open_autostart_settings",
    "is_battery_optimization_ignored",
    "request_battery_optimization",
    "peek_pending_native_alerts",
    "ack_pending_native_alerts",
    "native_platform_info",
    "sync_bank_sms",
    "trigger_haptic",
];

fn main() {
    tauri_plugin::Builder::new(COMMANDS)
        .android_path("android")
        .build();
}
