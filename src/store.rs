use std::cell::{Cell, RefCell};

use serde::Deserialize;
use pece_core::seed::default_seed_state;
use pece_core::types::{AgentRunResult, CopilotState, PendingApproval, PeriodWindow};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::{spawn_local, JsFuture};
use web_sys::{Headers, Request, RequestInit, RequestMode, Response};

const STORAGE_KEY: &str = "pece_copilot_state_v2";

thread_local! {
    pub static COPILOT_STATE: RefCell<CopilotState> = RefCell::new(default_seed_state());
    pub static PENDING_APPROVAL: RefCell<Option<PendingApproval>> = const { RefCell::new(None) };
    pub static LAST_RUN: RefCell<Option<AgentRunResult>> = const { RefCell::new(None) };
    pub static ACTIVE_PERIOD: Cell<PeriodWindow> = const { Cell::new(PeriodWindow::Month) };
}

pub fn with_state<R>(f: impl FnOnce(&CopilotState) -> R) -> R {
    COPILOT_STATE.with(|cell| f(&cell.borrow()))
}

pub fn mutate_state<R>(f: impl FnOnce(&mut CopilotState) -> R) -> R {
    let out = COPILOT_STATE.with(|cell| f(&mut cell.borrow_mut()));
    persist_state();
    out
}

pub fn set_pending_approval(approval: Option<PendingApproval>) {
    PENDING_APPROVAL.with(|cell| *cell.borrow_mut() = approval);
}

pub fn take_pending_approval() -> Option<PendingApproval> {
    PENDING_APPROVAL.with(|cell| cell.borrow_mut().take())
}

pub fn get_period() -> PeriodWindow {
    ACTIVE_PERIOD.with(|c| c.get())
}

pub fn cycle_period() -> PeriodWindow {
    let next = match get_period() {
        PeriodWindow::Month => PeriodWindow::Week,
        PeriodWindow::Week => PeriodWindow::Day,
        PeriodWindow::Day => PeriodWindow::Month,
    };
    ACTIVE_PERIOD.with(|c| c.set(next));
    next
}

pub fn has_tauri_internals() -> bool {
    let Some(win) = web_sys::window() else {
        return false;
    };
    js_sys::Reflect::get(win.as_ref(), &JsValue::from_str("__TAURI_INTERNALS__"))
        .map(|v| !v.is_undefined() && !v.is_null())
        .unwrap_or(false)
}

async fn invoke_tauri_async(cmd: &str, args: JsValue) -> Result<JsValue, JsValue> {
    let win = web_sys::window().ok_or_else(|| JsValue::from_str("no window"))?;
    let internals = js_sys::Reflect::get(win.as_ref(), &JsValue::from_str("__TAURI_INTERNALS__"))?;
    if internals.is_undefined() || internals.is_null() {
        return Err(JsValue::from_str("not in tauri"));
    }
    let invoke_val = js_sys::Reflect::get(&internals, &JsValue::from_str("invoke"))?;
    let invoke_fn = invoke_val
        .dyn_into::<js_sys::Function>()
        .map_err(|_| JsValue::from_str("invoke not callable"))?;
    let ret = invoke_fn.call2(&internals, &JsValue::from_str(cmd), &args)?;
    let promise = ret
        .dyn_into::<js_sys::Promise>()
        .map_err(|_| JsValue::from_str("invoke did not return promise"))?;
    JsFuture::from(promise).await
}

fn save_to_local_storage(json: &str) {
    if let Some(win) = web_sys::window() {
        if let Ok(Some(storage)) = win.local_storage() {
            let _ = storage.set_item(STORAGE_KEY, json);
        }
    }
}

fn load_from_local_storage() -> Option<CopilotState> {
    let win = web_sys::window()?;
    let storage = win.local_storage().ok().flatten()?;
    let raw = storage.get_item(STORAGE_KEY).ok().flatten()?;
    serde_json::from_str::<CopilotState>(&raw).ok()
}

pub fn persist_state() {
    let state_clone = with_state(|s| s.clone());
    if let Ok(json) = serde_json::to_string(&state_clone) {
        save_to_local_storage(&json);
    }

    if has_tauri_internals() {
        spawn_local(async move {
            let payload = serde_json::json!({ "state": state_clone });
            if let Ok(js_str) = serde_json::to_string(&payload) {
                if let Ok(js_val) = js_sys::JSON::parse(&js_str) {
                    let _ = invoke_tauri_async("save_copilot_state", js_val).await;
                }
            }
        });
    }
}

pub async fn persist_state_confirmed() -> bool {
    let state_clone = with_state(|s| s.clone());
    if let Ok(json) = serde_json::to_string(&state_clone) {
        save_to_local_storage(&json);
    }

    if !has_tauri_internals() {
        return true;
    }

    let payload = serde_json::json!({ "state": state_clone });
    let Ok(js_str) = serde_json::to_string(&payload) else {
        return false;
    };
    let Ok(js_val) = js_sys::JSON::parse(&js_str) else {
        return false;
    };
    invoke_tauri_async("save_copilot_state", js_val).await.is_ok()
}

pub fn hydrate_state_async(on_hydrated: fn()) {
    if has_tauri_internals() {
        spawn_local(async move {
            let empty_args = js_sys::Object::new();
            if let Some(res) = invoke_tauri_async("load_copilot_state", empty_args.into()).await.ok() {
                if let Ok(json_str) = js_sys::JSON::stringify(&res) {
                    if let Some(raw) = json_str.as_string() {
                        if let Ok(mut loaded) = serde_json::from_str::<CopilotState>(&raw) {
                            let repaired = loaded.repair_legacy_alert_titles();
                            COPILOT_STATE.with(|c| *c.borrow_mut() = loaded);
                            if repaired {
                                persist_state();
                            }
                            on_hydrated();
                            return;
                        }
                    }
                }
            }
            if let Some(mut local) = load_from_local_storage() {
                local.repair_legacy_alert_titles();
                COPILOT_STATE.with(|c| *c.borrow_mut() = local);
            }
            on_hydrated();
        });
    } else {
        if let Some(mut local) = load_from_local_storage() {
            let repaired = local.repair_legacy_alert_titles();
            COPILOT_STATE.with(|c| *c.borrow_mut() = local);
            if repaired {
                persist_state();
            }
        } else {
            persist_state();
        }
        on_hydrated();
    }
}

pub fn reset_state_to_seed(on_reset: fn()) {
    let seed = default_seed_state();
    COPILOT_STATE.with(|c| *c.borrow_mut() = seed.clone());
    set_pending_approval(None);
    persist_state();
    on_reset();
}

pub fn polish_answer_with_gemini_if_configured(
    api_key: String,
    anonymized_prompt: String,
    expected_run_id: String,
    on_polished: fn(&str, &str),
) {
    let key = api_key.trim().to_string();
    if key.is_empty() || anonymized_prompt.trim().is_empty() {
        return;
    }

    spawn_local(async move {
        let Some(win) = web_sys::window() else {
            return;
        };
        let url = format!(
            "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-flash:generateContent?key={key}"
        );
        let body = serde_json::json!({
            "contents": [{ "parts": [{ "text": anonymized_prompt }] }],
            "generationConfig": { "temperature": 0.2, "maxOutputTokens": 180 }
        });
        let Ok(body_str) = serde_json::to_string(&body) else {
            return;
        };

        let opts = RequestInit::new();
        opts.set_method("POST");
        opts.set_mode(RequestMode::Cors);
        opts.set_body(&JsValue::from_str(&body_str));
        if let Ok(headers) = Headers::new() {
            let _ = headers.set("Content-Type", "application/json");
            opts.set_headers(&headers);
        }

        let Ok(req) = Request::new_with_str_and_init(&url, &opts) else {
            return;
        };
        let Ok(resp_val) = JsFuture::from(win.fetch_with_request(&req)).await else {
            return;
        };
        let Ok(resp) = resp_val.dyn_into::<Response>() else {
            return;
        };
        if !resp.ok() {
            return;
        }
        let Ok(text_promise) = resp.text() else {
            return;
        };
        let Ok(text_js) = JsFuture::from(text_promise).await else {
            return;
        };
        let Some(raw) = text_js.as_string() else {
            return;
        };
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
                if let Some(polished) = val
                .pointer("/candidates/0/content/parts/0/text")
                .and_then(|v| v.as_str())
            {
                let clean = polished.trim();
                if !clean.is_empty() {
                    on_polished(&expected_run_id, clean);
                }
            }
        }
    });
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeScanQrResponse {
    pub raw_value: Option<String>,
    #[serde(default)]
    pub cancelled: bool,
    #[serde(default)]
    pub unavailable_reason: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeLaunchUpiResponse {
    #[serde(default)]
    pub launched: bool,
    #[serde(default)]
    pub mode: String,
    #[serde(default)]
    pub copied_vpa: Option<String>,
    #[serde(default)]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code)]
pub struct NativePlatformInfo {
    #[serde(default)]
    pub platform: String,
    #[serde(default)]
    pub has_qr_scanner: bool,
    #[serde(default)]
    pub has_notification_listener: bool,
    #[serde(default)]
    pub notification_access_enabled: bool,
    #[serde(default)]
    pub battery_optimization_ignored: bool,
    #[serde(default)]
    pub service_connected: bool,
    #[serde(default)]
    pub pending_alert_count: usize,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct NativeAlertPayload {
    #[serde(default)]
    alert_id: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    body: String,
    raw_text: String,
    #[serde(default)]
    source_app: String,
    #[serde(default)]
    timestamp: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PeekAlertsResponse {
    #[serde(default)]
    alerts: Vec<NativeAlertPayload>,
}

fn parse_js_value<T: for<'de> Deserialize<'de>>(val: JsValue) -> Option<T> {
    let json_str = js_sys::JSON::stringify(&val).ok()?.as_string()?;
    serde_json::from_str::<T>(&json_str).ok()
}

pub fn invoke_native_scan_qr(
    on_result: impl FnOnce(Option<String>, bool, Option<String>) + 'static,
) {
    if !has_tauri_internals() {
        on_result(None, false, Some("web_preview".into()));
        return;
    }
    spawn_local(async move {
        let empty = js_sys::Object::new();
        match invoke_tauri_async("plugin:pece-native|scan_upi_qr", empty.into()).await {
            Ok(val) => {
                if let Some(parsed) = parse_js_value::<NativeScanQrResponse>(val) {
                    on_result(parsed.raw_value, parsed.cancelled, parsed.unavailable_reason);
                } else {
                    on_result(None, false, Some("parse_error".into()));
                }
            }
            Err(err) => {
                let msg = err.as_string().unwrap_or_else(|| "scanner_unavailable".into());
                on_result(None, false, Some(msg));
            }
        }
    });
}

pub fn invoke_native_launch_upi(
    uri: String,
    preferred_app: String,
    on_done: impl FnOnce(bool, String, Option<String>, Option<String>) + 'static,
) {
    if !has_tauri_internals() {
        on_done(false, "web_preview".into(), None, None);
        return;
    }
    spawn_local(async move {
        let payload = serde_json::json!({
            "uri": uri,
            "preferredApp": preferred_app,
        });
        let Ok(js_str) = serde_json::to_string(&payload) else {
            on_done(false, "serialize_error".into(), None, None);
            return;
        };
        let Ok(js_val) = js_sys::JSON::parse(&js_str) else {
            on_done(false, "json_error".into(), None, None);
            return;
        };
        match invoke_tauri_async("plugin:pece-native|launch_upi_intent", js_val).await {
            Ok(val) => {
                if let Some(parsed) = parse_js_value::<NativeLaunchUpiResponse>(val) {
                    on_done(parsed.launched, parsed.mode, parsed.copied_vpa, parsed.error);
                } else {
                    on_done(false, "parse_error".into(), None, None);
                }
            }
            Err(err) => on_done(
                false,
                "error".into(),
                None,
                err.as_string(),
            ),
        }
    });
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StatementExtractResult {
    extracted_text: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SyncBankSmsResponse {
    #[serde(default)]
    granted: bool,
    #[serde(default)]
    permission_requested: bool,
    #[serde(default)]
    alerts: Vec<NativeAlertPayload>,
    #[serde(default)]
    scanned_count: usize,
    #[serde(default)]
    error: Option<String>,
}

fn encode_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as usize;
        let b1 = *chunk.get(1).unwrap_or(&0) as usize;
        let b2 = *chunk.get(2).unwrap_or(&0) as usize;
        out.push(TABLE[b0 >> 2] as char);
        out.push(TABLE[((b0 & 0x03) << 4) | (b1 >> 4)] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((b1 & 0x0f) << 2) | (b2 >> 6)] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[b2 & 0x3f] as char);
        } else {
            out.push('=');
        }
    }
    out
}

pub fn invoke_import_statement_bytes(
    filename: String,
    bytes: Vec<u8>,
    on_done: impl FnOnce(Result<String, String>) + 'static,
) {
    if !has_tauri_internals() {
        on_done(Err(
            "Native PDF decoding requires the Pece mobile or desktop app.".into(),
        ));
        return;
    }
    spawn_local(async move {
        let encoded = encode_base64(&bytes);
        let payload = serde_json::json!({
            "filename": filename,
            "bytesBase64": encoded,
        });
        let Ok(js_str) = serde_json::to_string(&payload) else {
            on_done(Err("Failed to encode statement bytes.".into()));
            return;
        };
        let Ok(js_val) = js_sys::JSON::parse(&js_str) else {
            on_done(Err("Failed to parse statement JSON.".into()));
            return;
        };
        match invoke_tauri_async("import_statement_bytes", js_val).await {
            Ok(val) => {
                if let Some(parsed) = parse_js_value::<StatementExtractResult>(val) {
                    on_done(Ok(parsed.extracted_text));
                } else {
                    on_done(Err("Unexpected PDF extraction payload.".into()));
                }
            }
            Err(err) => on_done(Err(
                err.as_string()
                    .unwrap_or_else(|| "Unable to extract text from PDF.".into()),
            )),
        }
    });
}

pub fn invoke_sync_bank_sms(
    days: u32,
    on_done: impl FnOnce(Result<(bool, bool, usize, usize, usize), String>) + 'static,
) {
    if !has_tauri_internals() {
        on_done(Err("SMS inbox sync requires the Android Pece app.".into()));
        return;
    }
    spawn_local(async move {
        let payload = serde_json::json!({ "days": days });
        let Ok(js_str) = serde_json::to_string(&payload) else {
            on_done(Err("Serialize error".into()));
            return;
        };
        let Ok(js_val) = js_sys::JSON::parse(&js_str) else {
            on_done(Err("JSON error".into()));
            return;
        };
        match invoke_tauri_async("plugin:pece-native|sync_bank_sms", js_val).await {
            Ok(val) => {
                let Some(resp) = parse_js_value::<SyncBankSmsResponse>(val) else {
                    on_done(Err("Unexpected SMS sync response.".into()));
                    return;
                };
                if let Some(err) = resp.error {
                    if !err.is_empty() {
                        on_done(Err(err));
                        return;
                    }
                }
                if !resp.granted {
                    on_done(Ok((false, resp.permission_requested, 0, 0, 0)));
                    return;
                }
                let mut added = 0usize;
                let mut patched = 0usize;
                COPILOT_STATE.with(|cell| {
                    let mut state = cell.borrow_mut();
                    for a in &resp.alerts {
                        let msg = serde_json::json!({
                            "title": a.title,
                            "body": a.body,
                            "rawText": a.raw_text,
                            "sourceApp": "Bank SMS",
                            "timestamp": a.timestamp,
                        });
                        if let Ok(json) = serde_json::to_string(&msg) {
                            let outcome = state.ingest_or_patch_alert(
                                &json,
                                pece_core::types::TxnSource::UpiAlert,
                            );
                            added += outcome.accepted;
                            patched += outcome.patched_existing;
                        }
                    }
                });
                let _ = persist_state_confirmed().await;
                on_done(Ok((true, false, resp.scanned_count, added, patched)));
            }
            Err(err) => on_done(Err(
                err.as_string()
                    .unwrap_or_else(|| "Unable to sync Bank SMS inbox.".into()),
            )),
        }
    });
}

pub fn invoke_open_autostart_settings() {
    if !has_tauri_internals() {
        return;
    }
    spawn_local(async move {
        let empty = js_sys::Object::new();
        let _ = invoke_tauri_async("plugin:pece-native|open_autostart_settings", empty.into()).await;
    });
}

pub fn trigger_native_android_haptic(style: &str) {
    if !has_tauri_internals() {
        return;
    }
    let payload = serde_json::json!({ "style": style });
    spawn_local(async move {
        if let Ok(js_str) = serde_json::to_string(&payload) {
            if let Ok(js_val) = js_sys::JSON::parse(&js_str) {
                let _ = invoke_tauri_async("plugin:pece-native|trigger_haptic", js_val).await;
            }
        }
    });
}

pub fn copy_text_to_clipboard(text: &str) {
    let Some(win) = web_sys::window() else {
        return;
    };
    let nav: JsValue = win.navigator().into();
    if let Ok(clip) = js_sys::Reflect::get(&nav, &JsValue::from_str("clipboard")) {
        if !clip.is_undefined() && !clip.is_null() {
            if let Ok(write_fn) = js_sys::Reflect::get(&clip, &JsValue::from_str("writeText")) {
                if let Ok(func) = write_fn.dyn_into::<js_sys::Function>() {
                    let _ = func.call1(&clip, &JsValue::from_str(text));
                }
            }
        }
    }
}

pub fn invoke_native_platform_info(on_done: impl FnOnce(NativePlatformInfo) + 'static) {
    if !has_tauri_internals() {
        on_done(NativePlatformInfo {
            platform: "web".into(),
            has_qr_scanner: false,
            has_notification_listener: false,
            notification_access_enabled: false,
            battery_optimization_ignored: false,
            service_connected: false,
            pending_alert_count: 0,
        });
        return;
    }
    spawn_local(async move {
        let empty = js_sys::Object::new();
        match invoke_tauri_async("plugin:pece-native|native_platform_info", empty.into()).await {
            Ok(val) => {
                if let Some(info) = parse_js_value::<NativePlatformInfo>(val) {
                    on_done(info);
                } else {
                    on_done(NativePlatformInfo::default());
                }
            }
            Err(_) => on_done(NativePlatformInfo::default()),
        }
    });
}

pub fn invoke_open_notification_settings() {
    if !has_tauri_internals() {
        return;
    }
    spawn_local(async move {
        let empty = js_sys::Object::new();
        let _ = invoke_tauri_async("plugin:pece-native|open_notification_access_settings", empty.into()).await;
    });
}

pub fn invoke_open_app_info_settings() {
    if !has_tauri_internals() {
        return;
    }
    spawn_local(async move {
        let empty = js_sys::Object::new();
        let _ = invoke_tauri_async("plugin:pece-native|open_app_info_settings", empty.into()).await;
    });
}

pub fn invoke_request_battery_optimization() {
    if !has_tauri_internals() {
        return;
    }
    spawn_local(async move {
        let empty = js_sys::Object::new();
        let _ = invoke_tauri_async("plugin:pece-native|request_battery_optimization", empty.into()).await;
    });
}

pub fn drain_and_ingest_native_alerts(on_done: impl FnOnce(usize, usize) + 'static) {
    if !has_tauri_internals() {
        on_done(0, 0);
        return;
    }
    spawn_local(async move {
        let empty = js_sys::Object::new();
        let Ok(val) =
            invoke_tauri_async("plugin:pece-native|peek_pending_native_alerts", empty.into()).await
        else {
            on_done(0, 0);
            return;
        };
        let Some(resp) = parse_js_value::<PeekAlertsResponse>(val) else {
            on_done(0, 0);
            return;
        };
        if resp.alerts.is_empty() {
            on_done(0, 0);
            return;
        }
        let mut added = 0usize;
        let mut patched = 0usize;
        let mut ack_ids: Vec<String> = Vec::with_capacity(resp.alerts.len());
        COPILOT_STATE.with(|cell| {
            let mut state = cell.borrow_mut();
            for a in &resp.alerts {
                let payload = serde_json::json!({
                    "title": a.title,
                    "body": a.body,
                    "rawText": a.raw_text,
                    "sourceApp": a.source_app,
                    "timestamp": a.timestamp,
                });
                if let Ok(json) = serde_json::to_string(&payload) {
                    let outcome = state.ingest_or_patch_alert(&json, pece_core::types::TxnSource::UpiAlert);
                    added += outcome.accepted;
                    patched += outcome.patched_existing;
                }
                if !a.alert_id.is_empty() {
                    ack_ids.push(a.alert_id.clone());
                }
            }
        });

        // Clear SharedPreferences ONLY after Rust confirms SQLite persistence.
        let persisted = persist_state_confirmed().await;
        if persisted && !ack_ids.is_empty() {
            if let Ok(js_str) = serde_json::to_string(&serde_json::json!({ "alertIds": ack_ids })) {
                if let Ok(js_val) = js_sys::JSON::parse(&js_str) {
                    let _ = invoke_tauri_async("plugin:pece-native|ack_pending_native_alerts", js_val).await;
                }
            }
        }
        on_done(added, patched);
    });
}
