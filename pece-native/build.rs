const COMMANDS: &[&str] = &[
    "scan_upi_qr",
    "launch_upi_intent",
    "is_notification_access_enabled",
    "open_notification_access_settings",
    "drain_pending_native_alerts",
    "native_platform_info",
];

fn main() {
    tauri_plugin::Builder::new(COMMANDS)
        .android_path("android")
        .build();
}
