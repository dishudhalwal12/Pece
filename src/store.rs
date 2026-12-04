use std::cell::{Cell, RefCell};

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

pub fn hydrate_state_async(on_hydrated: fn()) {
    if has_tauri_internals() {
        spawn_local(async move {
            let empty_args = js_sys::Object::new();
            if let Ok(res) = invoke_tauri_async("load_copilot_state", empty_args.into()).await {
                if let Ok(json_str) = js_sys::JSON::stringify(&res) {
                    if let Some(raw) = json_str.as_string() {
                        if let Ok(loaded) = serde_json::from_str::<CopilotState>(&raw) {
                            COPILOT_STATE.with(|c| *c.borrow_mut() = loaded);
                            on_hydrated();
                            return;
                        }
                    }
                }
            }
            if let Some(local) = load_from_local_storage() {
                COPILOT_STATE.with(|c| *c.borrow_mut() = local);
            }
            on_hydrated();
        });
    } else {
        if let Some(local) = load_from_local_storage() {
            COPILOT_STATE.with(|c| *c.borrow_mut() = local);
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
