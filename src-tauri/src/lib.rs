//! Pece native shell + SQLite core store.
//!
//! Static semantic HTML + Rust/WASM frontend in `../dist` pairs with bundled
//! SQLite persistence (`pece.db`) across iOS, Android, macOS, and Windows.

mod core;

use std::sync::Mutex;

use core::db::Database;
use pece_core::types::CopilotState;
use tauri::Manager;

struct AppDbState(Mutex<Database>);

#[tauri::command]
fn load_copilot_state(db: tauri::State<'_, AppDbState>) -> Result<CopilotState, String> {
    let guard = db.0.lock().map_err(|_| "db lock poisoned".to_string())?;
    guard.load_state().map_err(|e| e.to_string())
}

#[tauri::command]
fn save_copilot_state(
    state: CopilotState,
    db: tauri::State<'_, AppDbState>,
) -> Result<(), String> {
    let mut guard = db.0.lock().map_err(|_| "db lock poisoned".to_string())?;
    guard.save_state(&state).map_err(|e| e.to_string())
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct StatementExtractResult {
    extracted_text: String,
    is_pdf: bool,
}

fn decode_base64_bytes(input: &str) -> Result<Vec<u8>, String> {
    let clean: Vec<u8> = input
        .bytes()
        .filter(|b| !b.is_ascii_whitespace())
        .collect();
    if clean.len() % 4 != 0 {
        return Err("Invalid base64 length".into());
    }
    let decode_char = |b: u8| -> Option<u8> {
        match b {
            b'A'..=b'Z' => Some(b - b'A'),
            b'a'..=b'z' => Some(b - b'a' + 26),
            b'0'..=b'9' => Some(b - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    };
    let mut out = Vec::with_capacity((clean.len() / 4) * 3);
    for chunk in clean.chunks_exact(4) {
        let a = decode_char(chunk[0]).ok_or_else(|| "Invalid base64".to_string())?;
        let b = decode_char(chunk[1]).ok_or_else(|| "Invalid base64".to_string())?;
        out.push((a << 2) | (b >> 4));
        if chunk[2] != b'=' {
            let c = decode_char(chunk[2]).ok_or_else(|| "Invalid base64".to_string())?;
            out.push((b << 4) | (c >> 2));
            if chunk[3] != b'=' {
                let d = decode_char(chunk[3]).ok_or_else(|| "Invalid base64".to_string())?;
                out.push((c << 6) | d);
            }
        }
    }
    Ok(out)
}

#[tauri::command]
fn import_statement_bytes(
    filename: String,
    bytes_base64: String,
) -> Result<StatementExtractResult, String> {
    let raw = decode_base64_bytes(&bytes_base64)?;
    let lower = filename.trim().to_ascii_lowercase();
    let is_pdf = lower.ends_with(".pdf") || raw.starts_with(b"%PDF");
    let extracted_text = if is_pdf {
        pdf_extract::extract_text_from_mem(&raw)
            .map_err(|e| format!("Unable to extract PDF text locally: {e}"))?
    } else {
        String::from_utf8_lossy(&raw).into_owned()
    };
    Ok(StatementExtractResult {
        extracted_text,
        is_pdf,
    })
}

#[tauri::command]
fn reset_copilot_state(db: tauri::State<'_, AppDbState>) -> Result<CopilotState, String> {
    let mut guard = db.0.lock().map_err(|_| "db lock poisoned".to_string())?;
    guard.reset_to_seed().map_err(|e| e.to_string())
}

#[cfg(target_os = "ios")]
static NATIVE_SPLASH_DISMISSED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

#[cfg(target_os = "ios")]
fn configure_ios_webview(window: &tauri::WebviewWindow) {
    let _ = window.with_webview(|webview| unsafe {
        #[repr(C)]
        #[derive(Copy, Clone)]
        struct CGPoint {
            x: f64,
            y: f64,
        }
        #[repr(C)]
        #[derive(Copy, Clone)]
        struct UIEdgeInsets {
            top: f64,
            left: f64,
            bottom: f64,
            right: f64,
        }

        unsafe impl objc2::Encode for CGPoint {
            const ENCODING: objc2::Encoding = objc2::Encoding::Struct(
                "CGPoint",
                &[f64::ENCODING, f64::ENCODING],
            );
        }
        unsafe impl objc2::Encode for UIEdgeInsets {
            const ENCODING: objc2::Encoding = objc2::Encoding::Struct(
                "UIEdgeInsets",
                &[f64::ENCODING, f64::ENCODING, f64::ENCODING, f64::ENCODING],
            );
        }

        let wk: *mut objc2::runtime::AnyObject = webview.inner().cast();
        let vc: *mut objc2::runtime::AnyObject = webview.view_controller().cast();
        if wk.is_null() {
            return;
        }

        let scroll_view: *mut objc2::runtime::AnyObject = objc2::msg_send![wk, scrollView];
        if !scroll_view.is_null() {
            let _: () = objc2::msg_send![scroll_view, setContentInsetAdjustmentBehavior: 2isize];
            let _: () = objc2::msg_send![scroll_view, setBounces: false];
            let zero = UIEdgeInsets {
                top: 0.0,
                left: 0.0,
                bottom: 0.0,
                right: 0.0,
            };
            let _: () = objc2::msg_send![scroll_view, setContentInset: zero];
            let _: () = objc2::msg_send![scroll_view, setScrollIndicatorInsets: zero];
            let origin = CGPoint { x: 0.0, y: 0.0 };
            let _: () = objc2::msg_send![scroll_view, setContentOffset: origin];

            // Disable iOS 26+ UIScrollEdgeEffect pockets so top aurora and bottom tray
            // render edge-to-edge without an artificial top/bottom fade band.
            for sel in [
                objc2::sel!(topEdgeEffect),
                objc2::sel!(bottomEdgeEffect),
                objc2::sel!(leftEdgeEffect),
                objc2::sel!(rightEdgeEffect),
            ] {
                let has_edge: bool = objc2::msg_send![scroll_view, respondsToSelector: sel];
                if has_edge {
                    let effect: *mut objc2::runtime::AnyObject =
                        objc2::msg_send![scroll_view, performSelector: sel];
                    if !effect.is_null() {
                        let _: () = objc2::msg_send![effect, setHidden: true];
                    }
                }
            }

            let has_obscured: bool =
                objc2::msg_send![wk, respondsToSelector: objc2::sel!(setObscuredContentInsets:)];
            if has_obscured {
                let _: () = objc2::msg_send![wk, setObscuredContentInsets: zero];
            }
            let has_vp: bool = objc2::msg_send![
                wk,
                respondsToSelector: objc2::sel!(setMinimumViewportInset:maximumViewportInset:)
            ];
            if has_vp {
                let _: () =
                    objc2::msg_send![wk, setMinimumViewportInset: zero, maximumViewportInset: zero];
            }
        }

        if !vc.is_null() {
            // UIRectEdgeAll = 15
            let _: () = objc2::msg_send![vc, setEdgesForExtendedLayout: 15usize];
            let _: () = objc2::msg_send![vc, setExtendedLayoutIncludesOpaqueBars: true];
            let view: *mut objc2::runtime::AnyObject = objc2::msg_send![vc, view];
            if !view.is_null() {
                let black: *mut objc2::runtime::AnyObject =
                    objc2::msg_send![objc2::class!(UIColor), blackColor];
                let clear: *mut objc2::runtime::AnyObject =
                    objc2::msg_send![objc2::class!(UIColor), clearColor];
                let _: () = objc2::msg_send![view, setBackgroundColor: black];
                let _: () = objc2::msg_send![wk, setOpaque: false];
                let _: () = objc2::msg_send![wk, setBackgroundColor: clear];
                if !scroll_view.is_null() {
                    let _: () = objc2::msg_send![scroll_view, setBackgroundColor: clear];
                }

                // Native splash overlay on top of WKWebView until index.html first paint,
                // guaranteeing 0ms continuity from LaunchScreen SplashLogo -> #pece-splash.
                if !NATIVE_SPLASH_DISMISSED.load(std::sync::atomic::Ordering::Acquire) {
                    let existing: *mut objc2::runtime::AnyObject =
                        objc2::msg_send![view, viewWithTag: 9090isize];
                    if existing.is_null() {
                        let name: *mut objc2::runtime::AnyObject = objc2::msg_send![
                            objc2::class!(NSString),
                            stringWithUTF8String: c"SplashLogo".as_ptr()
                        ];
                        let img: *mut objc2::runtime::AnyObject =
                            objc2::msg_send![objc2::class!(UIImage), imageNamed: name];
                        if !img.is_null() {
                            let ov_alloc: *mut objc2::runtime::AnyObject =
                                objc2::msg_send![objc2::class!(UIView), alloc];
                            let overlay: *mut objc2::runtime::AnyObject =
                                objc2::msg_send![ov_alloc, init];
                            if !overlay.is_null() {
                                let _: () = objc2::msg_send![overlay, setTag: 9090isize];
                                let _: () = objc2::msg_send![overlay, setBackgroundColor: black];
                                let _: () = objc2::msg_send![
                                    overlay,
                                    setTranslatesAutoresizingMaskIntoConstraints: false
                                ];
                                let _: () = objc2::msg_send![view, addSubview: overlay];

                                let o_top: *mut objc2::runtime::AnyObject =
                                    objc2::msg_send![overlay, topAnchor];
                                let v_top: *mut objc2::runtime::AnyObject =
                                    objc2::msg_send![view, topAnchor];
                                let ct: *mut objc2::runtime::AnyObject =
                                    objc2::msg_send![o_top, constraintEqualToAnchor: v_top];
                                let _: () = objc2::msg_send![ct, setActive: true];

                                let o_bot: *mut objc2::runtime::AnyObject =
                                    objc2::msg_send![overlay, bottomAnchor];
                                let v_bot: *mut objc2::runtime::AnyObject =
                                    objc2::msg_send![view, bottomAnchor];
                                let cb: *mut objc2::runtime::AnyObject =
                                    objc2::msg_send![o_bot, constraintEqualToAnchor: v_bot];
                                let _: () = objc2::msg_send![cb, setActive: true];

                                let o_lead: *mut objc2::runtime::AnyObject =
                                    objc2::msg_send![overlay, leadingAnchor];
                                let v_lead: *mut objc2::runtime::AnyObject =
                                    objc2::msg_send![view, leadingAnchor];
                                let cl: *mut objc2::runtime::AnyObject =
                                    objc2::msg_send![o_lead, constraintEqualToAnchor: v_lead];
                                let _: () = objc2::msg_send![cl, setActive: true];

                                let o_trail: *mut objc2::runtime::AnyObject =
                                    objc2::msg_send![overlay, trailingAnchor];
                                let v_trail: *mut objc2::runtime::AnyObject =
                                    objc2::msg_send![view, trailingAnchor];
                                let cr: *mut objc2::runtime::AnyObject =
                                    objc2::msg_send![o_trail, constraintEqualToAnchor: v_trail];
                                let _: () = objc2::msg_send![cr, setActive: true];

                                let iv_alloc: *mut objc2::runtime::AnyObject =
                                    objc2::msg_send![objc2::class!(UIImageView), alloc];
                                let iv: *mut objc2::runtime::AnyObject =
                                    objc2::msg_send![iv_alloc, initWithImage: img];
                                if !iv.is_null() {
                                    // UIViewContentModeScaleAspectFit = 1
                                    let _: () = objc2::msg_send![iv, setContentMode: 1isize];
                                    let _: () = objc2::msg_send![
                                        iv,
                                        setTranslatesAutoresizingMaskIntoConstraints: false
                                    ];
                                    let _: () = objc2::msg_send![overlay, addSubview: iv];

                                    let iv_cx: *mut objc2::runtime::AnyObject =
                                        objc2::msg_send![iv, centerXAnchor];
                                    let o_cx: *mut objc2::runtime::AnyObject =
                                        objc2::msg_send![overlay, centerXAnchor];
                                    let c1: *mut objc2::runtime::AnyObject =
                                        objc2::msg_send![iv_cx, constraintEqualToAnchor: o_cx];
                                    let _: () = objc2::msg_send![c1, setActive: true];

                                    let iv_cy: *mut objc2::runtime::AnyObject =
                                        objc2::msg_send![iv, centerYAnchor];
                                    let o_cy: *mut objc2::runtime::AnyObject =
                                        objc2::msg_send![overlay, centerYAnchor];
                                    let c2: *mut objc2::runtime::AnyObject =
                                        objc2::msg_send![iv_cy, constraintEqualToAnchor: o_cy];
                                    let _: () = objc2::msg_send![c2, setActive: true];

                                    let iv_w: *mut objc2::runtime::AnyObject =
                                        objc2::msg_send![iv, widthAnchor];
                                    let c3: *mut objc2::runtime::AnyObject = objc2::msg_send![
                                        iv_w,
                                        constraintEqualToConstant: 64.0f64
                                    ];
                                    let _: () = objc2::msg_send![c3, setActive: true];

                                    let iv_h: *mut objc2::runtime::AnyObject =
                                        objc2::msg_send![iv, heightAnchor];
                                    let c4: *mut objc2::runtime::AnyObject = objc2::msg_send![
                                        iv_h,
                                        constraintEqualToConstant: 64.0f64
                                    ];
                                    let _: () = objc2::msg_send![c4, setActive: true];
                                }
                                let _: () = objc2::msg_send![view, bringSubviewToFront: overlay];
                            }
                        }
                    }
                }
            }
        }
    });
}

#[tauri::command]
fn dismiss_native_splash(window: tauri::WebviewWindow) {
    #[cfg(target_os = "ios")]
    {
        NATIVE_SPLASH_DISMISSED.store(true, std::sync::atomic::Ordering::Release);
        let win_clone = window.clone();
        let _ = window.run_on_main_thread(move || {
            let _ = win_clone.with_webview(|webview| unsafe {
                let vc: *mut objc2::runtime::AnyObject = webview.view_controller().cast();
                if vc.is_null() {
                    return;
                }
                let view: *mut objc2::runtime::AnyObject = objc2::msg_send![vc, view];
                if view.is_null() {
                    return;
                }
                let overlay: *mut objc2::runtime::AnyObject =
                    objc2::msg_send![view, viewWithTag: 9090isize];
                if !overlay.is_null() {
                    let _: () = objc2::msg_send![overlay, removeFromSuperview];
                }
            });
        });
    }
    #[cfg(not(target_os = "ios"))]
    let _ = window;
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_haptics::init())
        .plugin(tauri_plugin_pece_native::init())
        .invoke_handler(tauri::generate_handler![
            dismiss_native_splash,
            load_copilot_state,
            save_copilot_state,
            reset_copilot_state,
            import_statement_bytes
        ])
        .setup(|app| {
            let db_path = app
                .path()
                .app_data_dir()
                .unwrap_or_else(|_| std::env::temp_dir().join("pece"))
                .join("pece.db");
            let db = Database::open_at(&db_path)
                .or_else(|_| Database::open_in_memory())
                .expect("failed to initialize Pece SQLite store");
            app.manage(AppDbState(Mutex::new(db)));

            #[cfg(target_os = "ios")]
            {
                if let Some(window) = app.get_webview_window("main") {
                    configure_ios_webview(&window);
                }
            }
            Ok(())
        })
        .on_page_load(|webview, _| {
            #[cfg(target_os = "ios")]
            {
                use tauri::Manager;
                if let Some(window) = webview.app_handle().get_webview_window("main") {
                    configure_ios_webview(&window);
                }
            }
            let _ = webview;
        })
        .run(tauri::generate_context!())
        .expect("error while running Pece");
}
