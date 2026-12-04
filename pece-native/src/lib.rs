use tauri::{
    plugin::{Builder, TauriPlugin},
    Manager, Runtime,
};

pub mod models;

#[cfg(target_os = "android")]
mod android_bridge;
#[cfg(not(target_os = "android"))]
mod fallback;

mod commands;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Tauri(#[from] tauri::Error),
    #[cfg(target_os = "android")]
    #[error(transparent)]
    PluginInvoke(#[from] tauri::plugin::mobile::PluginInvokeError),
}

impl serde::Serialize for Error {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::ser::Serializer,
    {
        serializer.serialize_str(self.to_string().as_ref())
    }
}

#[cfg(target_os = "android")]
pub use android_bridge::PeceNative;
#[cfg(not(target_os = "android"))]
pub use fallback::PeceNative;

pub trait PeceNativeExt<R: Runtime> {
    fn pece_native(&self) -> &PeceNative<R>;
}

impl<R: Runtime, T: Manager<R>> PeceNativeExt<R> for T {
    fn pece_native(&self) -> &PeceNative<R> {
        self.state::<PeceNative<R>>().inner()
    }
}

pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("pece-native")
        .invoke_handler(tauri::generate_handler![
            commands::scan_upi_qr,
            commands::launch_upi_intent,
            commands::is_notification_access_enabled,
            commands::open_notification_access_settings,
            commands::open_app_info_settings,
            commands::open_autostart_settings,
            commands::is_battery_optimization_ignored,
            commands::request_battery_optimization,
            commands::peek_pending_native_alerts,
            commands::ack_pending_native_alerts,
            commands::native_platform_info,
            commands::sync_bank_sms,
            commands::trigger_haptic,
        ])
        .setup(|app, api| {
            #[cfg(target_os = "android")]
            let bridge = android_bridge::init(app, api)?;
            #[cfg(not(target_os = "android"))]
            let bridge = fallback::init(app, api)?;
            app.manage(bridge);
            Ok(())
        })
        .build()
}
