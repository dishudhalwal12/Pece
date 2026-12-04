//! Pece · interaction layer
//!
//! Static semantic HTML + precision CSS own the visual frame; this Rust/WASM
//! module drives the splash handoff, 1:1 finger-tracking collapsible sheets,
//! opaque native iOS push/pop tab transitions, activity filters, AI prompt
//! state, and native Tauri v2 haptics.

mod render;
mod sheets;
mod store;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use pece_core::agents::run_orchestrator;
use pece_core::parser::parse_indian_amount_to_paise;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{
    Document, Element, Event, EventTarget, HtmlElement, HtmlInputElement, KeyboardEvent,
    PointerEvent, TouchEvent, UrlSearchParams, Window,
};

thread_local! {
    static STARTED: Cell<bool> = const { Cell::new(false) };
    static TOAST_GENERATION: Cell<u32> = const { Cell::new(0) };
    static SCREEN_GENERATION: Cell<u32> = const { Cell::new(0) };
    static CURRENT_SCREEN: RefCell<String> = RefCell::new("wallet".to_string());
    static NOOP_FN: Closure<dyn FnMut(JsValue)> = Closure::new(|_: JsValue| {});
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DragSource {
    None,
    HandleOrBar,
    SheetSurface,
    ScrollPull,
}

struct SheetState {
    p: f64,          // 1.0 = normal hero open, 0.0 = collapsed hero / expanded tray
    overscroll: f64, // 0.0..72.0 when pulling down past p = 1.0
    dragging: bool,
    source: DragSource,
    start_y: f64,
    last_y: f64,
    last_t: f64,
    velocity_y: f64,
    start_x: f64,
    start_p: f64,
    start_overscroll: f64,
    full_h: f64,
    moved: bool,
    gen: u32,
}

impl SheetState {
    fn new(name: &'static str) -> Self {
        Self {
            p: 1.0,
            overscroll: 0.0,
            dragging: false,
            source: DragSource::None,
            start_y: 0.0,
            last_y: 0.0,
            last_t: 0.0,
            velocity_y: 0.0,
            start_x: 0.0,
            start_p: 1.0,
            start_overscroll: 0.0,
            full_h: if name == "wallet" { 335.0 } else { 446.0 },
            moved: false,
            gen: 0,
        }
    }
}

thread_local! {
    static WALLET_SHEET: Rc<RefCell<SheetState>> = Rc::new(RefCell::new(SheetState::new("wallet")));
    static ACTIVITY_SHEET: Rc<RefCell<SheetState>> = Rc::new(RefCell::new(SheetState::new("activity")));
    static PROFILE_SHEET: Rc<RefCell<SheetState>> = Rc::new(RefCell::new(SheetState::new("profile")));
    static TAB_SWIPE: RefCell<TabSwipeState> = RefCell::new(TabSwipeState::new());
    static AI_RUN_GENERATION: Cell<u32> = const { Cell::new(0) };
    static PENDING_DRAG_FRAME: Cell<Option<(&'static str, f64)>> = const { Cell::new(None) };
    static DRAG_RAF_ACTIVE: Cell<bool> = const { Cell::new(false) };
    static TAB_SWIPE_RAF_ACTIVE: Cell<bool> = const { Cell::new(false) };
}

const TAB_ORDER: [&str; 4] = ["wallet", "activity", "profile", "ai"];

#[derive(Clone)]
struct TabSwipeState {
    tracking: bool,
    active: bool,
    cancelled_by_vertical: bool,
    from_screen: &'static str,
    neighbor: Option<&'static str>,
    start_x: f64,
    start_y: f64,
    last_x: f64,
    last_t: f64,
    vx: f64,
    dx: f64,
    pending_x: Option<f64>,
}

impl TabSwipeState {
    const fn new() -> Self {
        Self {
            tracking: false,
            active: false,
            cancelled_by_vertical: false,
            from_screen: "wallet",
            neighbor: None,
            start_x: 0.0,
            start_y: 0.0,
            last_x: 0.0,
            last_t: 0.0,
            vx: 0.0,
            dx: 0.0,
            pending_x: None,
        }
    }
}

#[wasm_bindgen]
pub fn start() {
    if STARTED.with(|started| started.replace(true)) {
        return;
    }

    let requested = window()
        .and_then(|w| w.location().hash().ok())
        .unwrap_or_default()
        .trim_start_matches('#')
        .to_string();

    let initial = match requested.as_str() {
        "wallet" | "ai" | "activity" | "profile" => requested,
        _ => "wallet".to_string(),
    };

    CURRENT_SCREEN.with(|cur| *cur.borrow_mut() = initial.clone());

    wire_navigation();
    wire_tab_swipe();
    wire_wallet_actions();
    wire_copilot_hub();
    wire_ai();
    wire_activity();
    wire_sheets();
    wire_companion_toggle();
    wire_search();
    wire_press_feedback();
    wire_outside_dismissal();
    wire_hash_changes();
    sheets::wire_modals();
    wire_native_lifecycle();

    for item in query_all(".activity-item") {
        let _ = item.remove_attribute("hidden");
    }
    render::sync_all_views();
    refresh_activity_filter();
    apply_active_screen_immediately(&initial);
    store::hydrate_state_async(|| {
        render::sync_all_views();
        refresh_activity_filter();
        handle_app_resume_sync(false);
    });
    init_splash();
}

/* ───────────────────────────────── helpers ──────────────────────────────── */

fn window() -> Option<Window> {
    web_sys::window()
}

fn document() -> Document {
    window()
        .expect("Pece requires a window")
        .document()
        .expect("Pece requires a document")
}

fn query(selector: &str) -> Option<Element> {
    document().query_selector(selector).ok().flatten()
}

fn query_all(selector: &str) -> Vec<Element> {
    let mut result = Vec::new();
    if let Ok(list) = document().query_selector_all(selector) {
        for index in 0..list.length() {
            if let Some(node) = list.item(index) {
                if let Ok(element) = node.dyn_into::<Element>() {
                    result.push(element);
                }
            }
        }
    }
    result
}

fn data(element: &Element, key: &str) -> Option<String> {
    element.get_attribute(&format!("data-{key}"))
}

fn set_text(selector: &str, value: &str) {
    if let Some(element) = query(selector) {
        element.set_text_content(Some(value));
    }
}

fn now_ms() -> f64 {
    window()
        .and_then(|w| w.performance())
        .map(|p| p.now())
        .unwrap_or_else(js_sys::Date::now)
}

fn on(target: &EventTarget, event_name: &str, handler: impl FnMut(Event) + 'static) {
    let callback = Closure::<dyn FnMut(Event)>::new(handler);
    if target
        .add_event_listener_with_callback(event_name, callback.as_ref().unchecked_ref())
        .is_ok()
    {
        callback.forget();
    }
}

fn on_with_options(
    target: &EventTarget,
    event_name: &str,
    passive: bool,
    handler: impl FnMut(Event) + 'static,
) {
    let callback = Closure::<dyn FnMut(Event)>::new(handler);
    let opts = web_sys::AddEventListenerOptions::new();
    opts.set_passive(passive);
    if target
        .add_event_listener_with_callback_and_add_event_listener_options(
            event_name,
            callback.as_ref().unchecked_ref(),
            &opts,
        )
        .is_ok()
    {
        callback.forget();
    }
}

fn on_element(element: &Element, event_name: &str, handler: impl FnMut(Event) + 'static) {
    on(element.unchecked_ref::<EventTarget>(), event_name, handler);
}

fn on_window(event_name: &str, handler: impl FnMut(Event) + 'static) {
    if let Some(window) = window() {
        on(window.unchecked_ref::<EventTarget>(), event_name, handler);
    }
}

fn schedule(delay_ms: i32, handler: impl FnOnce() + 'static) {
    if let Some(window) = window() {
        let callback = Closure::once_into_js(handler);
        let _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(
            callback.unchecked_ref(),
            delay_ms,
        );
    }
}

fn set_class(element: &Element, class_name: &str, enabled: bool) {
    let _ = element.class_list().toggle_with_force(class_name, enabled);
}

fn set_style_prop(element: &Element, prop: &str, value: &str) {
    if let Ok(html) = element.clone().dyn_into::<HtmlElement>() {
        let _ = html.style().set_property(prop, value);
    }
}

fn remove_style_prop(element: &Element, prop: &str) {
    if let Ok(html) = element.clone().dyn_into::<HtmlElement>() {
        let _ = html.style().remove_property(prop);
    }
}

/* ─────────────────────────────── haptics ────────────────────────────────── */

fn invoke_tauri(cmd: &str, args: &JsValue) -> bool {
    let Some(win) = window() else {
        return false;
    };
    let Ok(internals) = js_sys::Reflect::get(win.as_ref(), &JsValue::from_str("__TAURI_INTERNALS__"))
    else {
        return false;
    };
    if internals.is_undefined() || internals.is_null() {
        return false;
    }
    let Ok(invoke_val) = js_sys::Reflect::get(&internals, &JsValue::from_str("invoke")) else {
        return false;
    };
    let Ok(invoke_fn) = invoke_val.dyn_into::<js_sys::Function>() else {
        return false;
    };
    if let Ok(ret) = invoke_fn.call2(&internals, &JsValue::from_str(cmd), args) {
        if let Ok(promise) = ret.dyn_into::<js_sys::Promise>() {
            NOOP_FN.with(|noop| {
                let _ = promise.catch(noop);
            });
        }
        return true;
    }
    false
}

fn fallback_vibrate(ms: f64) {
    let Some(win) = window() else {
        return;
    };
    let navigator = win.navigator();
    if let Ok(ua) = js_sys::Reflect::get(navigator.as_ref(), &JsValue::from_str("userActivation")) {
        if let Ok(active) = js_sys::Reflect::get(&ua, &JsValue::from_str("hasBeenActive")) {
            if active.as_bool() == Some(false) {
                return;
            }
        }
    }
    let Ok(vibrate) = js_sys::Reflect::get(navigator.as_ref(), &JsValue::from_str("vibrate"))
    else {
        return;
    };
    if let Ok(func) = vibrate.dyn_into::<js_sys::Function>() {
        let _ = func.call1(navigator.as_ref(), &JsValue::from_f64(ms));
    }
}

fn is_android_ua() -> bool {
    window()
        .and_then(|w| w.navigator().user_agent().ok())
        .map(|ua| ua.contains("Android"))
        .unwrap_or(false)
}

pub(crate) fn haptic_impact(style: &str) {
    if store::has_tauri_internals() && is_android_ua() {
        store::trigger_native_android_haptic(style);
        return;
    }
    let payload = js_sys::Object::new();
    let _ = js_sys::Reflect::set(
        &payload,
        &JsValue::from_str("style"),
        &JsValue::from_str(style),
    );
    if !invoke_tauri("plugin:haptics|impact_feedback", payload.as_ref()) {
        let duration = match style {
            "medium" | "heavy" => 12.0,
            _ => 6.0,
        };
        fallback_vibrate(duration);
    }
}

pub(crate) fn haptic_selection() {
    if store::has_tauri_internals() && is_android_ua() {
        store::trigger_native_android_haptic("selection");
        return;
    }
    let payload = js_sys::Object::new();
    if !invoke_tauri("plugin:haptics|selection_feedback", payload.as_ref()) {
        fallback_vibrate(5.0);
    }
}

/* ─────────────────────────────── splash ─────────────────────────────────── */

fn query_param_present(name: &str) -> bool {
    let Some(win) = window() else {
        return false;
    };
    let Ok(search) = win.location().search() else {
        return false;
    };
    if let Ok(params) = UrlSearchParams::new_with_str(&search) {
        return params.has(name);
    }
    false
}

fn init_splash() {
    let Some(splash) = query("#pece-splash") else {
        if let Some(body) = document().body() {
            set_class(body.as_ref(), "is-splashing", false);
        }
        return;
    };

    if query_param_present("nosplash") {
        let _ = splash.set_attribute("hidden", "");
        if let Some(body) = document().body() {
            set_class(body.as_ref(), "is-splashing", false);
        }
        return;
    }

    if query_param_present("splash") {
        return;
    }

    let boot_ts = window()
        .and_then(|w| js_sys::Reflect::get(w.as_ref(), &JsValue::from_str("__PECE_BOOT_TS")).ok())
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let elapsed = (now_ms() - boot_ts).max(0.0);
    let delay = (1450.0 - elapsed).clamp(320.0, 1450.0) as i32;

    schedule(delay, move || {
        set_class(&splash, "is-exiting", true);
        if let Some(body) = document().body() {
            let body_el: &Element = body.as_ref();
            set_class(body_el, "is-splashing", false);
            set_class(body_el, "is-splash-entering", true);
        }
        schedule(480, move || {
            let _ = splash.set_attribute("hidden", "");
            if let Some(body) = document().body() {
                set_class(body.as_ref(), "is-splash-entering", false);
            }
        });
    });
}

fn clock_now() -> String {
    let date = js_sys::Date::new_0();
    format!("{:02}:{:02}", date.get_hours(), date.get_minutes())
}

fn is_ai_screen() -> bool {
    CURRENT_SCREEN.with(|cur| cur.borrow().as_str() == "ai")
}

/* ─────────────────────────────── toast ──────────────────────────────────── */

pub(crate) fn toast(message: &str) {
    let Some(element) = query("#toast") else {
        return;
    };
    let generation = TOAST_GENERATION.with(|generation| {
        let next = generation.get().wrapping_add(1);
        generation.set(next);
        next
    });

    element.set_text_content(Some(message));
    set_class(&element, "is-visible", true);

    let element = element.clone();
    schedule(2200, move || {
        let still_current = TOAST_GENERATION.with(|current| current.get() == generation);
        if still_current {
            set_class(&element, "is-visible", false);
        }
    });
}

/* ─────────────────────── 100% Opaque iOS Push/Pop Slide ─────────────────── */

fn screen_index(screen: &str) -> i32 {
    match screen {
        "wallet" => 0,
        "activity" => 1,
        "profile" => 2,
        "ai" => 3,
        _ => 0,
    }
}

fn clear_transition_classes(section: &Element) {
    for cls in [
        "is-push-enter",
        "is-push-exit",
        "is-sliding",
        "is-pop-enter",
        "is-pop-exit",
        "is-under-slide",
        "is-tab-dragging",
        "is-tab-exit-under",
        "is-tab-enter-top",
        "is-tab-exit-top",
        "is-tab-enter-under",
        "is-tab-settling",
    ] {
        set_class(section, cls, false);
    }
    remove_style_prop(section, "transform");
    remove_style_prop(section, "--swipe-scrim");
}

fn close_popovers() {
    if let Some(menu) = query("#filter-menu") {
        set_class(&menu, "is-open", false);
    }
    if let Some(button) = query("#filter-button") {
        let _ = button.set_attribute("aria-expanded", "false");
    }
}

fn apply_active_screen_immediately(screen: &str) {
    if let Some(body) = document().body() {
        let _ = body.set_attribute("data-screen", screen);
    }
    for section in query_all(".screen") {
        clear_transition_classes(&section);
        let is_active = data(&section, "screen").as_deref() == Some(screen);
        set_class(&section, "is-active", is_active);
        let _ = section.set_attribute("aria-hidden", if is_active { "false" } else { "true" });
    }
    update_tab_attributes(screen);
    sync_companion_button(screen);
}

fn update_tab_attributes(screen: &str) {
    for tab in query_all("[data-tab]") {
        let is_active = data(&tab, "tab").as_deref() == Some(screen);
        set_class(&tab, "is-active", is_active);
        if is_active {
            let _ = tab.set_attribute("aria-current", "page");
        } else {
            let _ = tab.remove_attribute("aria-current");
        }
    }
}

fn set_screen(screen: &str) {
    let prev = CURRENT_SCREEN.with(|cur| cur.borrow().clone());
    if prev == screen {
        update_tab_attributes(screen);
        close_popovers();
        return;
    }

    let push_forward = screen_index(screen) > screen_index(&prev);
    let generation = SCREEN_GENERATION.with(|g| {
        let next = g.get().wrapping_add(1);
        g.set(next);
        next
    });

    CURRENT_SCREEN.with(|cur| *cur.borrow_mut() = screen.to_string());

    if let Some(body) = document().body() {
        let _ = body.set_attribute("data-screen", screen);
    }

    let mut incoming: Option<Element> = None;
    let mut outgoing: Option<Element> = None;

    for section in query_all(".screen") {
        clear_transition_classes(&section);
        match data(&section, "screen").as_deref() {
            Some(s) if s == screen => incoming = Some(section),
            Some(s) if s == prev => outgoing = Some(section),
            _ => {
                set_class(&section, "is-active", false);
                let _ = section.set_attribute("aria-hidden", "true");
            }
        }
    }

    if push_forward {
        // Incoming slides 100% -> 0 on top; outgoing parallaxes 0 -> -24% with dim scrim
        if let Some(in_el) = incoming.as_ref() {
            set_class(in_el, "is-active", false);
            set_class(in_el, "is-push-enter", true);
            let _ = in_el.get_bounding_client_rect();
            set_class(in_el, "is-push-enter", false);
            set_class(in_el, "is-active", true);
            set_class(in_el, "is-sliding", true);
            let _ = in_el.set_attribute("aria-hidden", "false");
        }
        if let Some(out_el) = outgoing.as_ref() {
            set_class(out_el, "is-active", false);
            set_class(out_el, "is-push-exit", true);
            let _ = out_el.set_attribute("aria-hidden", "true");
        }
    } else {
        // Pop backward: outgoing slides 0 -> 100% on top; incoming slides -24% -> 0 underneath
        if let Some(in_el) = incoming.as_ref() {
            set_class(in_el, "is-active", false);
            set_class(in_el, "is-pop-enter", true);
            let _ = in_el.get_bounding_client_rect();
            set_class(in_el, "is-pop-enter", false);
            set_class(in_el, "is-active", true);
            set_class(in_el, "is-under-slide", true);
            let _ = in_el.set_attribute("aria-hidden", "false");
        }
        if let Some(out_el) = outgoing.as_ref() {
            set_class(out_el, "is-active", false);
            set_class(out_el, "is-pop-exit", true);
            let _ = out_el.set_attribute("aria-hidden", "true");
        }
    }

    schedule(300, move || {
        let still_current = SCREEN_GENERATION.with(|g| g.get() == generation);
        if still_current {
            for section in query_all(".screen") {
                clear_transition_classes(&section);
            }
        }
    });

    update_tab_attributes(screen);
    sync_companion_button(screen);
    close_popovers();
    if screen != "activity" {
        close_search();
    }

    if let Some(window) = window() {
        if let Ok(location) = window.location().hash() {
            if location.trim_start_matches('#') != screen {
                if let Ok(history) = window.history() {
                    let _ = history.replace_state_with_url(
                        &JsValue::NULL,
                        "",
                        Some(&format!("#{screen}")),
                    );
                }
            }
        }
    }
}

fn wire_navigation() {
    for element in query_all("[data-nav]") {
        let Some(screen) = data(&element, "nav") else {
            continue;
        };
        let is_ai_chip = element.class_list().contains("ai-chip");

        on_element(&element, "click", move |_| {
            haptic_impact("light");
            let already_ai = is_ai_screen();
            set_screen(&screen);

            if screen == "ai" && (is_ai_chip || already_ai) {
                schedule(60, focus_ai);
            }
        });
    }
}

fn current_screen_static() -> &'static str {
    CURRENT_SCREEN.with(|c| match c.borrow().as_str() {
        "activity" => "activity",
        "profile" => "profile",
        "ai" => "ai",
        _ => "wallet",
    })
}

fn viewport_width_px() -> f64 {
    query("#app")
        .map(|el| el.get_bounding_client_rect().width())
        .filter(|w| *w >= 280.0)
        .unwrap_or(390.0)
}

fn is_any_sheet_dragging() -> bool {
    WALLET_SHEET.with(|s| s.borrow().dragging)
        || ACTIVITY_SHEET.with(|s| s.borrow().dragging)
        || PROFILE_SHEET.with(|s| s.borrow().dragging)
}

fn is_tab_swipe_blocked_target(target: &Element) -> bool {
    if query("#bottom-sheet.is-open").is_some() {
        return true;
    }
    target
        .closest(".pill-strip, .sheet-tabs, .filter-menu, .activity-search, .dock, input, textarea, select, [data-no-tab-swipe]")
        .ok()
        .flatten()
        .is_some()
}

fn render_tab_swipe_pose(from: &'static str, dx: f64, settle: bool) -> Option<&'static str> {
    let idx = screen_index(from);
    let vw = viewport_width_px();
    let neighbor = if dx < 0.0 {
        TAB_ORDER.get((idx + 1) as usize).copied()
    } else if dx > 0.0 && idx > 0 {
        TAB_ORDER.get((idx - 1) as usize).copied()
    } else {
        None
    };

    for section in query_all(".screen") {
        let s_name = data(&section, "screen");
        let is_from = s_name.as_deref() == Some(from);
        let is_neigh = neighbor.is_some() && s_name.as_deref() == neighbor;
        if !is_from && !is_neigh {
            clear_transition_classes(&section);
            set_class(&section, "is-active", false);
            let _ = section.set_attribute("aria-hidden", "true");
        }
    }

    let from_el = screen_element(from)?;
    clear_transition_classes(&from_el);
    set_class(&from_el, "is-active", false);

    match neighbor {
        None => {
            let clamped = (dx * 0.28).clamp(-96.0, 96.0);
            set_class(&from_el, "is-tab-dragging", true);
            set_class(&from_el, "is-tab-settling", settle);
            set_style_prop(&from_el, "transform", &format!("translate3d({clamped:.2}px, 0, 0)"));
            let _ = from_el.set_attribute("aria-hidden", "false");
            None
        }
        Some(n_name) => {
            let n_el = screen_element(n_name)?;
            clear_transition_classes(&n_el);
            set_class(&n_el, "is-active", false);
            let _ = n_el.set_attribute("aria-hidden", "false");
            let _ = from_el.set_attribute("aria-hidden", "false");

            if dx < 0.0 {
                // Pushing forward into next tab
                let prog = (-dx / vw).clamp(0.0, 1.0);
                let out_pct = -prog * 24.0;
                let in_px = (1.0 - prog) * vw;
                set_class(&from_el, "is-tab-exit-under", true);
                set_class(&n_el, "is-tab-enter-top", true);
                set_class(&from_el, "is-tab-settling", settle);
                set_class(&n_el, "is-tab-settling", settle);
                set_style_prop(&from_el, "transform", &format!("translate3d({out_pct:.2}%, 0, 0)"));
                set_style_prop(&from_el, "--swipe-scrim", &format!("{prog:.3}"));
                set_style_prop(&n_el, "transform", &format!("translate3d({in_px:.2}px, 0, 0)"));
            } else {
                // Popping backward into previous tab
                let prog = (dx / vw).clamp(0.0, 1.0);
                let out_px = prog * vw;
                let in_pct = -(1.0 - prog) * 24.0;
                let scrim = 1.0 - prog;
                set_class(&from_el, "is-tab-exit-top", true);
                set_class(&n_el, "is-tab-enter-under", true);
                set_class(&from_el, "is-tab-settling", settle);
                set_class(&n_el, "is-tab-settling", settle);
                set_style_prop(&from_el, "transform", &format!("translate3d({out_px:.2}px, 0, 0)"));
                set_style_prop(&n_el, "transform", &format!("translate3d({in_pct:.2}%, 0, 0)"));
                set_style_prop(&n_el, "--swipe-scrim", &format!("{scrim:.3}"));
            }
            Some(n_name)
        }
    }
}

fn step_tab_swipe(client_x: f64) {
    let (active, from_screen, dx) = TAB_SWIPE.with(|cell| {
        let mut st = cell.borrow_mut();
        if !st.active {
            return (false, st.from_screen, 0.0);
        }
        let now = now_ms();
        let dt = (now - st.last_t).max(1.0);
        st.vx = (client_x - st.last_x) / dt;
        st.last_x = client_x;
        st.last_t = now;
        st.dx = client_x - st.start_x;
        (true, st.from_screen, st.dx)
    });
    if !active {
        return;
    }
    let neighbor = render_tab_swipe_pose(from_screen, dx, false);
    TAB_SWIPE.with(|cell| cell.borrow_mut().neighbor = neighbor);
}

fn end_tab_swipe() {
    let pending_x = TAB_SWIPE.with(|cell| cell.borrow_mut().pending_x.take());
    if let Some(px) = pending_x {
        step_tab_swipe(px);
    }
    let st = TAB_SWIPE.with(|cell| {
        let prev = cell.borrow().clone();
        *cell.borrow_mut() = TabSwipeState::new();
        prev
    });
    if !st.active {
        return;
    }

    let vw = viewport_width_px();
    let idx = screen_index(st.from_screen);
    let neighbor = st.neighbor.or_else(|| {
        if st.dx < 0.0 {
            TAB_ORDER.get((idx + 1) as usize).copied()
        } else if st.dx > 0.0 && idx > 0 {
            TAB_ORDER.get((idx - 1) as usize).copied()
        } else {
            None
        }
    });

    let same_dir_fast = if st.dx < 0.0 {
        st.vx < -0.35
    } else {
        st.vx > 0.35
    };
    let commit = neighbor.is_some() && (st.dx.abs() >= vw * 0.28 || (st.dx.abs() >= 36.0 && same_dir_fast));

    let target_dx = if commit {
        if st.dx < 0.0 { -vw } else { vw }
    } else {
        0.0
    };

    let settled_target = if commit {
        neighbor.unwrap_or(st.from_screen)
    } else {
        st.from_screen
    };

    if commit {
        CURRENT_SCREEN.with(|cur| *cur.borrow_mut() = settled_target.to_string());
        if let Some(body) = document().body() {
            let _ = body.set_attribute("data-screen", settled_target);
        }
        update_tab_attributes(settled_target);
        sync_companion_button(settled_target);
        close_popovers();
        if settled_target != "activity" {
            close_search();
        }
        haptic_impact("light");
        if let Some(window) = window() {
            if let Ok(history) = window.history() {
                let _ = history.replace_state_with_url(
                    &JsValue::NULL,
                    "",
                    Some(&format!("#{settled_target}")),
                );
            }
        }
    }

    // Smooth 260ms ease-out settle on compositor
    if st.dx != 0.0 && neighbor.is_some() {
        let _ = render_tab_swipe_pose(st.from_screen, if st.dx < 0.0 { -1.0_f64.min(st.dx) } else { 1.0_f64.max(st.dx) }, false);
        if let Some(from_el) = screen_element(st.from_screen) {
            let _ = from_el.get_bounding_client_rect();
        }
    }

    if commit {
        let dir_dx = if st.dx < 0.0 { target_dx } else { target_dx };
        if let Some(n_el) = screen_element(settled_target) {
            if let Some(from_el) = screen_element(st.from_screen) {
                set_class(&from_el, "is-tab-settling", true);
                set_class(&n_el, "is-tab-settling", true);
                if st.dx < 0.0 {
                    set_style_prop(&from_el, "transform", "translate3d(-24%, 0, 0)");
                    set_style_prop(&from_el, "--swipe-scrim", "1");
                    set_style_prop(&n_el, "transform", "translate3d(0px, 0, 0)");
                } else {
                    set_style_prop(&from_el, "transform", "translate3d(100%, 0, 0)");
                    set_style_prop(&n_el, "transform", "translate3d(0%, 0, 0)");
                    set_style_prop(&n_el, "--swipe-scrim", "0");
                }
            }
        }
        let _ = dir_dx;
    } else if neighbor.is_some() {
        if let Some(from_el) = screen_element(st.from_screen) {
            set_class(&from_el, "is-tab-settling", true);
            set_style_prop(&from_el, "transform", "translate3d(0px, 0, 0)");
            set_style_prop(&from_el, "--swipe-scrim", "0");
            if let Some(n_name) = neighbor {
                if let Some(n_el) = screen_element(n_name) {
                    set_class(&n_el, "is-tab-settling", true);
                    if st.dx < 0.0 {
                        set_style_prop(&n_el, "transform", "translate3d(100%, 0, 0)");
                    } else {
                        set_style_prop(&n_el, "transform", "translate3d(-24%, 0, 0)");
                        set_style_prop(&n_el, "--swipe-scrim", "1");
                    }
                }
            }
        }
    } else if let Some(from_el) = screen_element(st.from_screen) {
        set_class(&from_el, "is-tab-settling", true);
        set_style_prop(&from_el, "transform", "translate3d(0px, 0, 0)");
    }

    let gen = SCREEN_GENERATION.with(|g| {
        let next = g.get().wrapping_add(1);
        g.set(next);
        next
    });
    schedule(275, move || {
        let still_current = SCREEN_GENERATION.with(|g| g.get() == gen);
        if still_current {
            apply_active_screen_immediately(settled_target);
        }
    });
}

fn wire_tab_swipe() {
    let Some(app) = query("#app") else {
        return;
    };

    on_with_options(app.unchecked_ref(), "touchstart", true, move |event| {
        let Ok(touch_ev) = event.dyn_into::<TouchEvent>() else {
            return;
        };
        if touch_ev.touches().length() != 1 || is_any_sheet_dragging() {
            return;
        }
        let Some(target) = touch_ev.target().and_then(|t| t.dyn_into::<Element>().ok()) else {
            return;
        };
        if is_tab_swipe_blocked_target(&target) {
            return;
        }
        let Some(t) = touch_ev.touches().item(0) else {
            return;
        };
        let cx = t.client_x() as f64;
        let cy = t.client_y() as f64;
        TAB_SWIPE.with(|cell| {
            let mut st = cell.borrow_mut();
            *st = TabSwipeState::new();
            st.tracking = true;
            st.start_x = cx;
            st.start_y = cy;
            st.last_x = cx;
            st.last_t = now_ms();
            st.from_screen = current_screen_static();
        });
    });

    on_with_options(app.unchecked_ref(), "touchmove", false, move |event| {
        let Ok(touch_ev) = event.dyn_into::<TouchEvent>() else {
            return;
        };
        let Some(t) = touch_ev.touches().item(0) else {
            return;
        };
        let cx = t.client_x() as f64;
        let cy = t.client_y() as f64;

        let should_lock = TAB_SWIPE.with(|cell| {
            let mut st = cell.borrow_mut();
            if !st.tracking || st.cancelled_by_vertical {
                return (false, false);
            }
            if st.active {
                st.pending_x = Some(cx);
                return (true, false);
            }
            let dx = (cx - st.start_x).abs();
            let dy = (cy - st.start_y).abs();
            if dx > 10.0 && dx > dy * 1.25 {
                if is_any_sheet_dragging() {
                    st.cancelled_by_vertical = true;
                    return (false, false);
                }
                st.active = true;
                st.pending_x = Some(cx);
                return (true, true);
            }
            (false, false)
        });

        if !should_lock.0 {
            return;
        }
        if should_lock.1 {
            // Cancel any unclaimed vertical sheet drag tracking cleanly
            for name in ["wallet", "activity", "profile"] {
                let rc = sheet_state_for(name);
                let mut s = rc.borrow_mut();
                if !s.dragging {
                    s.source = DragSource::None;
                }
            }
            close_popovers();
        }
        touch_ev.prevent_default();

        let already_raf = TAB_SWIPE_RAF_ACTIVE.with(|f| {
            if f.get() {
                true
            } else {
                f.set(true);
                false
            }
        });
        if !already_raf {
            if let Some(win) = window() {
                let cb = Closure::once(move || {
                    TAB_SWIPE_RAF_ACTIVE.with(|f| f.set(false));
                    if let Some(px) = TAB_SWIPE.with(|c| c.borrow_mut().pending_x.take()) {
                        step_tab_swipe(px);
                    }
                });
                let _ = win.request_animation_frame(cb.as_ref().unchecked_ref());
                cb.forget();
            } else if let Some(px) = TAB_SWIPE.with(|c| c.borrow_mut().pending_x.take()) {
                step_tab_swipe(px);
            }
        }
    });

    for ev_name in ["touchend", "touchcancel"] {
        on_with_options(app.unchecked_ref(), ev_name, true, move |_| {
            end_tab_swipe();
        });
    }
}

fn wire_hash_changes() {
    on_window("hashchange", |_| {
        let requested = window()
            .and_then(|window| window.location().hash().ok())
            .unwrap_or_default();
        let screen = requested.trim_start_matches('#').to_string();
        if matches!(screen.as_str(), "wallet" | "ai" | "activity" | "profile") {
            set_screen(&screen);
        }
    });
}

/* ───────────────── Pinned-Header Collapsible Sheet Physics ──────────────── */

fn sheet_state_for(name: &str) -> Rc<RefCell<SheetState>> {
    match name {
        "activity" => ACTIVITY_SHEET.with(Rc::clone),
        "profile" => PROFILE_SHEET.with(Rc::clone),
        _ => WALLET_SHEET.with(Rc::clone),
    }
}

fn screen_element(name: &str) -> Option<Element> {
    query(&format!(".screen[data-screen=\"{name}\"]"))
}

fn collapse_element(name: &str) -> Option<Element> {
    query(&format!("#{name}-collapse"))
}

fn measure_hero_height(name: &str) -> f64 {
    if let Some(hero) = query(&format!("#{name}-hero")) {
        let h = hero.scroll_height() as f64;
        if h > 100.0 {
            return h;
        }
    }
    if name == "wallet" {
        336.0
    } else if name == "profile" {
        340.0
    } else {
        456.0
    }
}

fn render_sheet_pose(name: &str, p: f64, overscroll: f64, full_h: f64, dragging: bool, overscrolling: bool) {
    let Some(screen_el) = screen_element(name) else {
        return;
    };

    let p = p.clamp(0.0, 1.0);
    let overscroll = overscroll.clamp(0.0, 72.0);
    let sheet_y = (p - 1.0) * full_h + overscroll;

    set_class(&screen_el, "is-dragging", dragging);
    set_class(&screen_el, "is-overscrolling", !dragging && overscrolling);
    if p > 0.01 || dragging || overscroll > 0.0 {
        set_class(&screen_el, "is-expanded", false);
    }

    let hero_opacity = ((p - 0.15) / 0.85).clamp(0.0, 1.0);
    let hero_scale = if overscroll > 0.0 {
        1.0 + overscroll / 1400.0
    } else {
        0.94 + 0.06 * p
    };
    let hero_dy = if overscroll > 0.0 {
        overscroll * 0.35
    } else {
        (1.0 - p) * -18.0
    };

    let leak_opacity = (overscroll / 56.0).clamp(0.0, 0.92);
    let leak_y = -35.0 + overscroll * 0.55;
    let leak_sy = 1.0 + overscroll / 180.0;

    set_style_prop(&screen_el, "--sheet-y", &format!("{sheet_y:.2}px"));
    set_style_prop(&screen_el, "--hero-opacity", &format!("{hero_opacity:.3}"));
    set_style_prop(&screen_el, "--hero-dy", &format!("{hero_dy:.2}px"));
    set_style_prop(&screen_el, "--hero-scale", &format!("{hero_scale:.4}"));
    set_style_prop(&screen_el, "--leak-opacity", &format!("{leak_opacity:.3}"));
    set_style_prop(&screen_el, "--leak-y", &format!("{leak_y:.2}px"));
    set_style_prop(&screen_el, "--leak-sy", &format!("{leak_sy:.4}"));
}

#[wasm_bindgen]
pub fn debug_sheet_pose(screen: &str, p: f64, overscroll: f64) {
    let name: &'static str = match screen {
        "activity" => "activity",
        "profile" => "profile",
        _ => "wallet",
    };
    let full_h = measure_hero_height(name);
    {
        let state_rc = sheet_state_for(name);
        let mut st = state_rc.borrow_mut();
        st.gen = st.gen.wrapping_add(1);
        st.dragging = false;
        st.full_h = full_h;
        st.p = p.clamp(0.0, 1.0);
        st.overscroll = overscroll.clamp(0.0, 72.0);
    }
    render_sheet_pose(name, p, overscroll, full_h, true, false);
    if let Some(screen_el) = screen_element(name) {
        sync_companion_button(&CURRENT_SCREEN.with(|c| c.borrow().clone()));
        let _ = screen_el.get_bounding_client_rect();
    }
}

fn sync_companion_button(active_screen: &str) {
    let Some(companion) = query("#dock-companion") else {
        return;
    };
    let expanded = match active_screen {
        "wallet" => WALLET_SHEET.with(|s| s.borrow().p < 0.5),
        "activity" => ACTIVITY_SHEET.with(|s| s.borrow().p < 0.5),
        "profile" => PROFILE_SHEET.with(|s| s.borrow().p < 0.5),
        _ => false,
    };
    let _ = companion.set_attribute("aria-expanded", if expanded { "true" } else { "false" });
    let _ = companion.set_attribute(
        "aria-label",
        if expanded {
            "Collapse transactions"
        } else {
            "Expand transactions"
        },
    );
}

fn snap_sheet(name: &'static str, expanded: bool, with_haptic: bool, from_overscroll: bool) {
    let Some(screen_el) = screen_element(name) else {
        return;
    };

    let full_h = measure_hero_height(name);
    let state_rc = sheet_state_for(name);
    let target_p = if expanded { 0.0 } else { 1.0 };

    let (cur_p, cur_over, changed, op_gen) = {
        let mut st = state_rc.borrow_mut();
        let prev_expanded = st.p < 0.5;
        let cp = st.p;
        let co = st.overscroll;
        st.p = target_p;
        st.overscroll = 0.0;
        st.dragging = false;
        st.source = DragSource::None;
        st.full_h = full_h;
        st.gen = st.gen.wrapping_add(1);
        (cp, co, prev_expanded != expanded, st.gen)
    };

    // Restore collapse flex height before animating back down from .is-expanded
    if screen_el.class_list().contains("is-expanded") {
        set_class(&screen_el, "is-expanded", false);
        render_sheet_pose(name, cur_p, cur_over, full_h, true, false);
        let _ = screen_el.get_bounding_client_rect();
    } else {
        render_sheet_pose(name, cur_p, cur_over, full_h, true, false);
        let _ = screen_el.get_bounding_client_rect();
    }

    render_sheet_pose(name, target_p, 0.0, full_h, false, from_overscroll);

    if expanded {
        let name_owned = name;
        let screen_done = screen_el.clone();
        schedule(340, move || {
            let state_rc = sheet_state_for(name_owned);
            let st = state_rc.borrow();
            if st.gen == op_gen && st.p <= 0.01 && !st.dragging {
                set_class(&screen_done, "is-expanded", true);
                remove_style_prop(&screen_done, "--sheet-y");
            }
        });
    } else {
        if let Ok(Some(scroller)) = screen_el.query_selector(".tx-scroll") {
            scroller.set_scroll_top(0);
        }
        let name_owned = name;
        let screen_done = screen_el.clone();
        let wait_ms = if from_overscroll { 430 } else { 340 };
        schedule(wait_ms, move || {
            let state_rc = sheet_state_for(name_owned);
            let st = state_rc.borrow();
            if st.gen == op_gen && st.p >= 0.99 && st.overscroll == 0.0 && !st.dragging {
                set_class(&screen_done, "is-overscrolling", false);
                set_class(&screen_done, "is-expanded", false);
                remove_style_prop(&screen_done, "--sheet-y");
                remove_style_prop(&screen_done, "--hero-opacity");
                remove_style_prop(&screen_done, "--hero-dy");
                remove_style_prop(&screen_done, "--hero-scale");
                remove_style_prop(&screen_done, "--leak-opacity");
                remove_style_prop(&screen_done, "--leak-y");
                remove_style_prop(&screen_done, "--leak-sy");
            }
        });
    }

    if with_haptic {
        if from_overscroll {
            haptic_impact("light");
        } else if changed {
            haptic_impact("medium");
        }
    }
    let active = CURRENT_SCREEN.with(|c| c.borrow().clone());
    if active == name {
        sync_companion_button(&active);
    }
}

fn wire_companion_toggle() {
    let Some(companion) = query("#dock-companion") else {
        return;
    };
    on_element(&companion, "click", |event| {
        event.stop_propagation();
        let active = CURRENT_SCREEN.with(|c| c.borrow().clone());
        match active.as_str() {
            "wallet" => {
                let is_expanded = sheet_state_for("wallet").borrow().p < 0.5;
                snap_sheet("wallet", !is_expanded, true, false);
            }
            "activity" => {
                let is_expanded = sheet_state_for("activity").borrow().p < 0.5;
                snap_sheet("activity", !is_expanded, true, false);
            }
            "profile" => {
                let is_expanded = sheet_state_for("profile").borrow().p < 0.5;
                snap_sheet("profile", !is_expanded, true, false);
            }
            _ => {
                haptic_impact("light");
                set_screen("wallet");
            }
        }
    });
}

fn begin_sheet_drag(name: &'static str, client_y: f64, source: DragSource) {
    PENDING_DRAG_FRAME.with(|c| c.set(None));
    let state_rc = sheet_state_for(name);
    if let Some(screen_el) = screen_element(name) {
        if screen_el.class_list().contains("is-expanded") {
            set_class(&screen_el, "is-expanded", false);
        }
    }
    let full_h = measure_hero_height(name);
    let cur_h = collapse_element(name)
        .map(|el| el.get_bounding_client_rect().height())
        .unwrap_or(full_h);

    let prev_p = state_rc.borrow().p;
    let (start_p, start_over) = if prev_p <= 0.01 && cur_h <= 2.0 {
        (0.0, 0.0)
    } else if cur_h > full_h {
        (1.0, (cur_h - full_h).min(72.0))
    } else {
        (prev_p.clamp(0.0, 1.0), state_rc.borrow().overscroll)
    };

    {
        let mut st = state_rc.borrow_mut();
        st.gen = st.gen.wrapping_add(1);
        st.dragging = true;
        st.source = source;
        st.start_y = client_y;
        st.last_y = client_y;
        st.last_t = now_ms();
        st.velocity_y = 0.0;
        st.full_h = full_h;
        st.start_p = start_p;
        st.start_overscroll = start_over;
        st.p = start_p;
        st.overscroll = start_over;
        st.moved = false;
    }
    render_sheet_pose(name, start_p, start_over, full_h, true, false);
}

fn apply_drag_step(name: &'static str, client_y: f64) {
    let state_rc = sheet_state_for(name);
    let (p, over, full_h) = {
        let mut st = state_rc.borrow_mut();
        if !st.dragging {
            return;
        }
        let dy = client_y - st.start_y;
        if dy.abs() > 6.0 {
            st.moved = true;
        }
        let now = now_ms();
        let dt = (now - st.last_t).max(1.0);
        st.velocity_y = (client_y - st.last_y) / dt;
        st.last_y = client_y;
        st.last_t = now;

        // Unified linear curve: raw_px in [0, full_h] maps to p in [0, 1],
        // raw_px > full_h maps smoothly into elastic overscroll in [0, 72px].
        let start_px = st.start_p * st.full_h + (st.start_overscroll / 0.38);
        let raw_px = start_px + dy;

        if raw_px <= st.full_h {
            st.p = (raw_px / st.full_h.max(1.0)).clamp(0.0, 1.0);
            st.overscroll = 0.0;
        } else {
            st.p = 1.0;
            let extra = raw_px - st.full_h;
            st.overscroll = (extra * 0.38).min(72.0);
        }
        (st.p, st.overscroll, st.full_h)
    };
    render_sheet_pose(name, p, over, full_h, true, false);
}

fn move_sheet_drag(name: &'static str, client_y: f64) {
    PENDING_DRAG_FRAME.with(|c| c.set(Some((name, client_y))));
    let already_scheduled = DRAG_RAF_ACTIVE.with(|flag| {
        if flag.get() {
            true
        } else {
            flag.set(true);
            false
        }
    });
    if already_scheduled {
        return;
    }
    if let Some(win) = window() {
        let cb = Closure::once(move || {
            DRAG_RAF_ACTIVE.with(|f| f.set(false));
            if let Some((pending_name, pending_y)) = PENDING_DRAG_FRAME.with(|c| c.take()) {
                apply_drag_step(pending_name, pending_y);
            }
        });
        let _ = win.request_animation_frame(cb.as_ref().unchecked_ref());
        cb.forget();
    } else if let Some((pending_name, pending_y)) = PENDING_DRAG_FRAME.with(|c| c.take()) {
        apply_drag_step(pending_name, pending_y);
    }
}

fn end_sheet_drag(name: &'static str) {
    if let Some((pending_name, pending_y)) = PENDING_DRAG_FRAME.with(|c| c.take()) {
        if pending_name == name {
            apply_drag_step(pending_name, pending_y);
        }
    }
    let state_rc = sheet_state_for(name);
    let (was_dragging, moved, source, cur_p, cur_over, vel_y) = {
        let st = state_rc.borrow();
        (
            st.dragging,
            st.moved,
            st.source,
            st.p,
            st.overscroll,
            st.velocity_y,
        )
    };

    if !was_dragging {
        return;
    }

    if !moved && source == DragSource::HandleOrBar {
        let was_expanded = cur_p < 0.5;
        snap_sheet(name, !was_expanded, true, false);
        return;
    }

    if !moved {
        snap_sheet(name, cur_p < 0.5, false, false);
        return;
    }

    if cur_over > 0.0 {
        snap_sheet(name, false, true, true);
        return;
    }

    let next_expanded = if vel_y < -0.28 {
        true
    } else if vel_y > 0.28 {
        false
    } else {
        cur_p < 0.55
    };
    snap_sheet(name, next_expanded, true, false);
}

fn is_sheet_interactive_target(target: &Element) -> bool {
    target
        .closest(".grab-handle-hit, button, a, input, select, textarea, form, .filter-menu, .activity-search")
        .ok()
        .flatten()
        .is_some()
}

fn wire_sheets() {
    for name in ["wallet", "activity", "profile"] {
        let Some(screen_el) = screen_element(name) else {
            continue;
        };

        if let Ok(Some(sheet_el)) = screen_el.query_selector(".sheet") {
            on_with_options(sheet_el.unchecked_ref(), "touchstart", true, move |event| {
                let Ok(touch_ev) = event.dyn_into::<TouchEvent>() else {
                    return;
                };
                if touch_ev.touches().length() != 1 {
                    return;
                }
                let Some(target) = touch_ev
                    .target()
                    .and_then(|t| t.dyn_into::<Element>().ok())
                else {
                    return;
                };
                if is_sheet_interactive_target(&target) {
                    return;
                }
                let Some(t) = touch_ev.touches().item(0) else {
                    return;
                };
                let state_rc = sheet_state_for(name);
                let mut st = state_rc.borrow_mut();
                if st.dragging {
                    return;
                }
                st.start_y = t.client_y() as f64;
                st.start_x = t.client_x() as f64;
                st.last_y = st.start_y;
                st.last_t = now_ms();
                st.velocity_y = 0.0;
                st.moved = false;
                st.source = DragSource::SheetSurface;
            });

            on_with_options(sheet_el.unchecked_ref(), "touchmove", false, move |event| {
                if TAB_SWIPE.with(|s| s.borrow().active) {
                    return;
                }
                let Ok(touch_ev) = event.dyn_into::<TouchEvent>() else {
                    return;
                };
                let Some(t) = touch_ev.touches().item(0) else {
                    return;
                };
                let cy = t.client_y() as f64;
                let cx = t.client_x() as f64;
                let state_rc = sheet_state_for(name);
                let (source, dragging, start_y, start_x) = {
                    let st = state_rc.borrow();
                    (st.source, st.dragging, st.start_y, st.start_x)
                };
                if source != DragSource::SheetSurface {
                    return;
                }
                if !dragging {
                    let dy = (cy - start_y).abs();
                    let dx = (cx - start_x).abs();
                    if dy <= 7.0 || dy < dx * 1.1 {
                        return;
                    }
                    TAB_SWIPE.with(|ts| ts.borrow_mut().cancelled_by_vertical = true);
                    begin_sheet_drag(name, start_y, DragSource::SheetSurface);
                }
                touch_ev.prevent_default();
                move_sheet_drag(name, cy);
            });

            for ev_name in ["touchend", "touchcancel"] {
                on_with_options(sheet_el.unchecked_ref(), ev_name, true, move |_| {
                    let state_rc = sheet_state_for(name);
                    let (dragging, source) = {
                        let st = state_rc.borrow();
                        (st.dragging, st.source)
                    };
                    if dragging && source == DragSource::SheetSurface {
                        end_sheet_drag(name);
                    } else if source == DragSource::SheetSurface {
                        state_rc.borrow_mut().source = DragSource::None;
                    }
                });
            }

            on_element(&sheet_el, "pointerdown", move |event| {
                let Ok(pe) = event.dyn_into::<PointerEvent>() else {
                    return;
                };
                if pe.pointer_type() == "touch" || pe.button() != 0 {
                    return;
                }
                let Some(target) = pe
                    .target()
                    .and_then(|t| t.dyn_into::<Element>().ok())
                else {
                    return;
                };
                if is_sheet_interactive_target(&target) {
                    return;
                }
                begin_sheet_drag(name, pe.client_y() as f64, DragSource::SheetSurface);
            });
        }

        if let Ok(Some(scroller)) = screen_el.query_selector(".tx-scroll") {
            let scroller_for_ts = scroller.clone();
            on_with_options(scroller.unchecked_ref(), "touchstart", true, move |event| {
                let Ok(touch_ev) = event.dyn_into::<TouchEvent>() else {
                    return;
                };
                if touch_ev.touches().length() != 1 {
                    return;
                }
                let Some(t) = touch_ev.touches().item(0) else {
                    return;
                };
                let state_rc = sheet_state_for(name);
                let mut st = state_rc.borrow_mut();
                if st.dragging {
                    return;
                }
                st.start_y = t.client_y() as f64;
                st.start_x = t.client_x() as f64;
                st.last_y = st.start_y;
                st.last_t = now_ms();
                st.velocity_y = 0.0;
                st.moved = false;
                st.source = DragSource::ScrollPull;
                let _ = scroller_for_ts.scroll_top();
            });

            let scroller_for_tm = scroller.clone();
            on_with_options(scroller.unchecked_ref(), "touchmove", false, move |event| {
                if TAB_SWIPE.with(|s| s.borrow().active) {
                    return;
                }
                let Ok(touch_ev) = event.dyn_into::<TouchEvent>() else {
                    return;
                };
                let Some(t) = touch_ev.touches().item(0) else {
                    return;
                };
                let cy = t.client_y() as f64;
                let cx = t.client_x() as f64;
                let state_rc = sheet_state_for(name);

                let (source, dragging, p, start_y, start_x) = {
                    let st = state_rc.borrow();
                    (st.source, st.dragging, st.p, st.start_y, st.start_x)
                };
                if source != DragSource::ScrollPull {
                    return;
                }

                let dy = cy - start_y;
                let dx = cx - start_x;
                let at_top = scroller_for_tm.scroll_top() <= 1;

                // Only block WebKit inner bounce when gesture is vertical-dominant (or already dragging vertically)
                if dragging || ((p > 0.5 || (at_top && dy > 0.0)) && dy.abs() >= dx.abs()) {
                    touch_ev.prevent_default();
                }

                let vertical_dominant = dy.abs() > 7.0 && dy.abs() >= dx.abs() * 1.1;
                let should_claim = if dragging {
                    true
                } else if p > 0.5 {
                    vertical_dominant
                } else {
                    at_top && dy > 7.0 && dy.abs() >= dx.abs() * 1.1
                };

                if should_claim {
                    if !dragging {
                        TAB_SWIPE.with(|ts| ts.borrow_mut().cancelled_by_vertical = true);
                        let anchor_y = if dy.abs() <= 16.0 { start_y } else { cy };
                        begin_sheet_drag(name, anchor_y, DragSource::ScrollPull);
                    }
                    touch_ev.prevent_default();
                    move_sheet_drag(name, cy);
                }
            });

            on_with_options(scroller.unchecked_ref(), "touchend", true, move |_| {
                let state_rc = sheet_state_for(name);
                let (dragging, source) = {
                    let st = state_rc.borrow();
                    (st.dragging, st.source)
                };
                if dragging && source == DragSource::ScrollPull {
                    end_sheet_drag(name);
                } else if source == DragSource::ScrollPull {
                    state_rc.borrow_mut().source = DragSource::None;
                }
            });

            on_with_options(scroller.unchecked_ref(), "touchcancel", true, move |_| {
                let state_rc = sheet_state_for(name);
                let (dragging, source) = {
                    let st = state_rc.borrow();
                    (st.dragging, st.source)
                };
                if dragging && source == DragSource::ScrollPull {
                    end_sheet_drag(name);
                } else if source == DragSource::ScrollPull {
                    state_rc.borrow_mut().source = DragSource::None;
                }
            });

            let scroller_for_pd = scroller.clone();
            on_element(&scroller, "pointerdown", move |event| {
                let Ok(pe) = event.dyn_into::<PointerEvent>() else {
                    return;
                };
                if pe.pointer_type() == "touch" || pe.button() != 0 {
                    return;
                }
                let state_rc = sheet_state_for(name);
                let is_open_hero = state_rc.borrow().p > 0.5;
                if is_open_hero || scroller_for_pd.scroll_top() <= 1 {
                    begin_sheet_drag(name, pe.client_y() as f64, DragSource::ScrollPull);
                }
            });
        }

        for sel in [".grab-handle-hit", ".tray-drag-bar"] {
            if let Ok(Some(handle)) = screen_el.query_selector(sel) {
                let is_grab = sel == ".grab-handle-hit";

                on_with_options(handle.unchecked_ref(), "touchstart", true, move |event| {
                    let Ok(touch_ev) = event.dyn_into::<TouchEvent>() else {
                        return;
                    };
                    if touch_ev.touches().length() != 1 {
                        return;
                    }
                    let Some(target) = touch_ev.target().and_then(|t| t.dyn_into::<Element>().ok()) else {
                        return;
                    };
                    if !is_grab && target.closest("button").ok().flatten().is_some() {
                        return;
                    }
                    let Some(t) = touch_ev.touches().item(0) else {
                        return;
                    };
                    let state_rc = sheet_state_for(name);
                    let mut st = state_rc.borrow_mut();
                    if st.dragging {
                        return;
                    }
                    st.start_y = t.client_y() as f64;
                    st.start_x = t.client_x() as f64;
                    st.last_y = st.start_y;
                    st.last_t = now_ms();
                    st.velocity_y = 0.0;
                    st.moved = false;
                    st.source = DragSource::HandleOrBar;
                });

                on_with_options(handle.unchecked_ref(), "touchmove", false, move |event| {
                    if TAB_SWIPE.with(|s| s.borrow().active) {
                        return;
                    }
                    let Ok(touch_ev) = event.dyn_into::<TouchEvent>() else {
                        return;
                    };
                    let Some(t) = touch_ev.touches().item(0) else {
                        return;
                    };
                    let cy = t.client_y() as f64;
                    let cx = t.client_x() as f64;
                    let state_rc = sheet_state_for(name);
                    let (source, dragging, start_y, start_x) = {
                        let st = state_rc.borrow();
                        (st.source, st.dragging, st.start_y, st.start_x)
                    };
                    if source != DragSource::HandleOrBar {
                        return;
                    }
                    if !dragging {
                        let dy = (cy - start_y).abs();
                        let dx = (cx - start_x).abs();
                        if dy <= 7.0 || dy < dx * 1.1 {
                            return;
                        }
                        TAB_SWIPE.with(|ts| ts.borrow_mut().cancelled_by_vertical = true);
                        begin_sheet_drag(name, start_y, DragSource::HandleOrBar);
                    }
                    touch_ev.prevent_default();
                    move_sheet_drag(name, cy);
                });

                for ev_name in ["touchend", "touchcancel"] {
                    let is_cancel = ev_name == "touchcancel";
                    on_with_options(handle.unchecked_ref(), ev_name, true, move |_| {
                        let tab_active = TAB_SWIPE.with(|s| s.borrow().active);
                        let state_rc = sheet_state_for(name);
                        let (dragging, source, cur_p) = {
                            let st = state_rc.borrow();
                            (st.dragging, st.source, st.p)
                        };
                        if dragging && source == DragSource::HandleOrBar {
                            end_sheet_drag(name);
                        } else if source == DragSource::HandleOrBar {
                            state_rc.borrow_mut().source = DragSource::None;
                            if is_grab && !is_cancel && !tab_active {
                                snap_sheet(name, cur_p >= 0.5, true, false);
                            }
                        }
                    });
                }

                on_element(&handle, "pointerdown", move |event| {
                    let Ok(pe) = event.dyn_into::<PointerEvent>() else {
                        return;
                    };
                    if pe.pointer_type() == "touch" || pe.button() != 0 {
                        return;
                    }
                    let Some(target) = pe
                        .target()
                        .and_then(|t| t.dyn_into::<Element>().ok())
                    else {
                        return;
                    };
                    if !is_grab && target.closest("button").ok().flatten().is_some() {
                        return;
                    }
                    begin_sheet_drag(name, pe.client_y() as f64, DragSource::HandleOrBar);
                });
            }
        }
    }

    on(
        document().unchecked_ref::<EventTarget>(),
        "pointermove",
        |event| {
            let Ok(pe) = event.dyn_into::<PointerEvent>() else {
                return;
            };
            for name in ["wallet", "activity", "profile"] {
                let state_rc = sheet_state_for(name);
                let active_ptr = {
                    let st = state_rc.borrow();
                    st.dragging
                        && (st.source == DragSource::HandleOrBar || pe.pointer_type() != "touch")
                };
                if active_ptr {
                    move_sheet_drag(name, pe.client_y() as f64);
                }
            }
        },
    );

    for ev_name in ["pointerup", "pointercancel"] {
        on(
            document().unchecked_ref::<EventTarget>(),
            ev_name,
            |event| {
                let pointer_type = event
                    .dyn_into::<PointerEvent>()
                    .map(|pe| pe.pointer_type())
                    .unwrap_or_default();
                for name in ["wallet", "activity", "profile"] {
                    let state_rc = sheet_state_for(name);
                    let active_ptr = {
                        let st = state_rc.borrow();
                        st.dragging
                            && (st.source == DragSource::HandleOrBar || pointer_type != "touch")
                    };
                    if active_ptr {
                        end_sheet_drag(name);
                    }
                }
            },
        );
    }
}

/* ─────────────────────────────── wallet ────────────────────────────────── */

fn wire_wallet_actions() {
    for element in query_all("[data-action]") {
        let Some(action) = data(&element, "action") else {
            continue;
        };

        on_element(&element, "click", move |_| match action.as_str() {
            "card-mastercard" => {
                haptic_selection();
                for tile in query_all(".card-tile") {
                    set_class(&tile, "is-selected", false);
                }
                if let Some(tile) = query("[data-action=\"card-mastercard\"]") {
                    set_class(&tile, "is-selected", true);
                }
                toast("Mastercard ···· 4320 selected.");
            }
            "notifications" => {
                haptic_impact("light");
                sheets::open_alerts_sheet();
            }
            "profile" => {
                haptic_impact("light");
                set_screen("profile");
            }
            "transfer" => {
                haptic_impact("light");
                sheets::open_send_money_sheet();
            }
            "add-money" => {
                haptic_impact("light");
                sheets::open_scan_pay_sheet();
            }
            "open-inbox" => {
                haptic_impact("light");
                sheets::open_inbox_sheet();
            }
            "cycle-period" => {
                haptic_selection();
                store::cycle_period();
                render::sync_all_views();
            }
            "add-account" => {
                haptic_impact("light");
                sheets::open_autotrack_sheet();
            }
            "card-add" => {
                haptic_impact("light");
                sheets::open_ingest_sheet("manual");
            }
            "composer-attach" => {
                haptic_impact("light");
                if let Some(chips) = query("#ai-quick-chips") {
                    let is_hidden = chips.has_attribute("hidden");
                    if is_hidden {
                        let _ = chips.remove_attribute("hidden");
                    } else {
                        let _ = chips.set_attribute("hidden", "");
                    }
                }
            }
            "focus-ai" => {
                haptic_impact("light");
                if !is_ai_screen() {
                    set_screen("ai");
                }
                schedule(70, focus_ai);
            }
            "close-search" => {
                haptic_impact("light");
                close_search();
            }
            "today-transactions" => {
                haptic_selection();
                select_filter("all");
                toast("Showing Today & active ledger.");
            }
            "yesterday-transactions" => {
                haptic_impact("light");
                snap_sheet("activity", true, true, false);
            }
            _ => haptic_impact("light"),
        });
    }
}

fn wire_copilot_hub() {
    for sel in ["#wallet-tx-list", "#activity-tx-list"] {
        if let Some(list) = query(sel) {
            on_element(&list, "click", |event| {
                let Some(target) = event.target().and_then(|t| t.dyn_into::<Element>().ok()) else {
                    return;
                };
                if let Ok(Some(card)) = target.closest("[data-txn-id]") {
                    if let Some(txn_id) = card.get_attribute("data-txn-id") {
                        haptic_selection();
                        sheets::open_txn_detail_sheet(&txn_id);
                    }
                }
            });
        }
    }

    if let Some(profile_tray) = query("#profile-tray-content") {
        on_element(&profile_tray, "click", |event| {
            let Some(target) = event.target().and_then(|t| t.dyn_into::<Element>().ok()) else {
                return;
            };
            let Some(btn) = target.closest("button").ok().flatten() else {
                return;
            };
            if let Some(rem_id) = btn.get_attribute("data-reminder-toggle") {
                haptic_selection();
                store::mutate_state(|s| {
                    s.mark_reminder_paid(&rem_id);
                });
                render::sync_all_views();
                toast("Updated bill reminder status.");
                return;
            }
            if let Some(action) = btn.get_attribute("data-action") {
                if action == "retry-outbox" {
                    haptic_impact("medium");
                    let (synced, failed) = store::mutate_state(|s| s.process_outbox_fifo(false));
                    render::sync_all_views();
                    toast(&format!(
                        "FIFO Outbox: {synced} synced cleanly, {failed} remaining."
                    ));
                } else if action == "reset-demo" {
                    haptic_impact("medium");
                    store::reset_state_to_seed(|| {
                        render::sync_all_views();
                        refresh_activity_filter();
                    });
                    toast("Reset Pece ledger & privacy shield to clean seed.");
                }
            }
        });

        on_element(&profile_tray, "submit", |event| {
            event.prevent_default();
            let Some(form) = event.target().and_then(|t| t.dyn_into::<Element>().ok()) else {
                return;
            };
            if form.id() == "gemini-key-form" {
                haptic_impact("light");
                if let Some(inp) = query("#gemini-key-input").and_then(|e| e.dyn_into::<HtmlInputElement>().ok()) {
                    let key = inp.value().trim().to_string();
                    if key != "••••••••" {
                        store::mutate_state(|s| {
                            s.settings.gemini_api_key = key;
                        });
                        render::sync_all_views();
                        toast("BYOK Gemini key saved locally (Zero-PII mode).");
                    } else {
                        toast("Gemini key already stored locally.");
                    }
                }
            }
        });
    }

    if let Some(checkin_form) = query("#checkin-form") {
        on_element(&checkin_form, "submit", |event| {
            event.prevent_default();
            haptic_impact("medium");
            let raw = query("#checkin-bank-input")
                .and_then(|e| e.dyn_into::<HtmlInputElement>().ok())
                .map(|i| i.value())
                .unwrap_or_default();
            let Some(actual_paise) = parse_indian_amount_to_paise(&raw) else {
                toast("Enter a valid actual bank balance (₹).");
                return;
            };
            let check = store::mutate_state(|s| s.set_actual_bank_balance(actual_paise, true));
            render::sync_all_views();
            if check.drift_paise == 0 {
                toast("Bank Check-In verified: ₹0.00 drift!");
            } else {
                toast(&format!(
                    "Check-In drift: {} unaccounted.",
                    pece_core::types::format_inr(check.drift_paise)
                ));
            }
        });
    }
}

/* ───────────────────────────────── AI ──────────────────────────────────── */

fn execute_ai_query(question_text: String) {
    let trimmed = question_text.trim().to_string();
    if trimmed.is_empty() {
        toast("Type a question for Pece.");
        return;
    }

    haptic_impact("light");
    if let Some(chips) = query("#ai-quick-chips") {
        let _ = chips.set_attribute("hidden", "");
    }
    set_text("#chat-question", &trimmed);
    set_text("#chat-time", &clock_now());

    if let Some(reply) = query("#chat-reply") {
        reply.set_text_content(Some(""));
    }
    if let Some(card) = query("#chat-card") {
        set_class(&card, "has-reply", false);
    }
    if let Some(thinking) = query("#thinking-copy") {
        thinking.set_text_content(Some("Running 5-Agent Loop..."));
    }
    if let Some(screen) = query(".screen--ai") {
        set_class(&screen, "is-answering", true);
    }

    let run_gen = AI_RUN_GENERATION.with(|g| {
        let next = g.get().wrapping_add(1);
        g.set(next);
        next
    });

    let result = store::mutate_state(|s| run_orchestrator(s, &trimmed));
    let api_key = store::with_state(|s| s.settings.gemini_api_key.clone());
    store::LAST_RUN.with(|r| *r.borrow_mut() = Some(result.clone()));

    render::render_ai_cards(&result.insight_cards);

    for stage_idx in 0..result.steps.len() {
        let res_clone = result.clone();
        let delay = (stage_idx as i32) * 140;
        schedule(delay, move || {
            let current = AI_RUN_GENERATION.with(|g| g.get() == run_gen);
            if !current {
                return;
            }
            render::render_agent_trace(&res_clone, Some(stage_idx));
            if let Some(thinking) = query("#thinking-copy") {
                thinking.set_text_content(Some(&format!(
                    "{} · {}",
                    res_clone.steps[stage_idx].stage.as_str(),
                    res_clone.steps[stage_idx].agent_name
                )));
            }
        });
    }

    let final_delay = (result.steps.len() as i32) * 140 + 60;
    let res_final = result.clone();
    schedule(final_delay, move || {
        let current = AI_RUN_GENERATION.with(|g| g.get() == run_gen);
        if !current {
            return;
        }
        render::render_agent_trace(&res_final, None);
        if let Some(reply) = query("#chat-reply") {
            reply.set_text_content(Some(&res_final.answer));
        }
        if let Some(card) = query("#chat-card") {
            set_class(&card, "has-reply", true);
        }
        if let Some(thinking) = query("#thinking-copy") {
            let copy = if res_final.policy_refusal.is_some() {
                "Policy Boundary Active."
            } else {
                "Verified by Orchestrator."
            };
            thinking.set_text_content(Some(copy));
        }
        if let Some(screen) = query(".screen--ai") {
            set_class(&screen, "is-answering", false);
        }
        if let Some(prompt) = res_final.anonymized_gemini_prompt.clone() {
            let run_id_for_cb = res_final.run_id.clone();
            store::polish_answer_with_gemini_if_configured(
                api_key.clone(),
                prompt,
                run_id_for_cb,
                |expected_id, polished| {
                    let matches_last = store::LAST_RUN
                        .with(|r| r.borrow().as_ref().map(|x| x.run_id == expected_id).unwrap_or(false));
                    if matches_last {
                        if let Some(reply) = query("#chat-reply") {
                            reply.set_text_content(Some(polished));
                        }
                    }
                },
            );
        }
        if let Some(approval) = res_final.pending_approval.clone() {
            sheets::open_approval_sheet(approval);
        }
    });
}

fn wire_ai() {
    let Some(form) = query("#composer") else {
        return;
    };
    let Some(input_element) = query("#composer-input") else {
        return;
    };
    let Ok(input) = input_element.clone().dyn_into::<HtmlInputElement>() else {
        return;
    };
    let input_for_reset = input.clone();
    let input_for_enter = input.clone();

    on_element(&form, "submit", move |event| {
        event.prevent_default();
        let question_text = input_for_enter.value().trim().to_string();
        if question_text.is_empty() {
            let _ = input_for_enter.focus();
            toast("Type a question for Pece.");
            return;
        }
        input_for_reset.set_value("");
        execute_ai_query(question_text);
    });

    for chip in query_all("[data-quick-prompt]") {
        let Some(prompt) = chip.get_attribute("data-quick-prompt") else {
            continue;
        };
        on_element(&chip, "click", move |_| {
            execute_ai_query(prompt.clone());
        });
    }

    if let Some(input) = query("#composer-input") {
        on_element(&input, "keydown", |event| {
            if let Ok(key) = event.dyn_into::<KeyboardEvent>() {
                if key.key() == "Escape" {
                    if let Some(element) = query("#composer-input") {
                        if let Ok(input) = element.dyn_into::<HtmlInputElement>() {
                            let _ = input.blur();
                        }
                    }
                }
            }
        });
    }

    if let Some(suggestions) = query("#ai-suggestions") {
        on_element(&suggestions, "click", |event| {
            let Some(target) = event.target().and_then(|t| t.dyn_into::<Element>().ok()) else {
                return;
            };
            if let Ok(Some(toggle)) = target.closest(".mini-toggle") {
                haptic_selection();
                let enabled = toggle.get_attribute("aria-checked").as_deref() == Some("true");
                let next = !enabled;
                let _ = toggle.set_attribute("aria-checked", if next { "true" } else { "false" });
                set_class(&toggle, "is-on", next);
                if let Some(card) = toggle.closest(".suggest-card").ok().flatten() {
                    set_class(&card, "is-accepted", next);
                }
                return;
            }
            if let Ok(Some(card)) = target.closest(".suggest-card") {
                if let Some(txn_id) = card.get_attribute("data-insight-txn") {
                    if !txn_id.is_empty() {
                        haptic_selection();
                        sheets::open_txn_detail_sheet(&txn_id);
                    }
                }
            }
        });
    }
}

fn pulse_ai() {
    if !is_ai_screen() {
        return;
    }
    if let Some(screen) = query(".screen--ai") {
        set_class(&screen, "is-answering", true);
        schedule(1500, move || {
            set_class(&screen, "is-answering", false);
        });
    }
}

fn focus_ai() {
    if !is_ai_screen() {
        set_screen("ai");
    }
    pulse_ai();
    if let Some(input) = query("#composer-input") {
        if let Ok(input) = input.dyn_into::<HtmlInputElement>() {
            let _ = input.focus();
        }
    }
}

/* ─────────────────────────────── activity ──────────────────────────────── */

fn selected_filter() -> String {
    query_all(".filter-option")
        .into_iter()
        .find(|option| option.get_attribute("aria-selected").as_deref() == Some("true"))
        .and_then(|option| data(&option, "filter"))
        .unwrap_or_else(|| "all".to_string())
}

pub(crate) fn refresh_activity_filter() {
    let filter = selected_filter();
    let search = query("#activity-search-input")
        .and_then(|element| element.dyn_into::<HtmlInputElement>().ok())
        .map(|input| input.value().trim().to_lowercase())
        .unwrap_or_default();

    let mut visible = 0usize;
    for item in query_all(".activity-item") {
        let category = data(&item, "category").unwrap_or_else(|| "expense".into());
        let haystack = format!(
            "{} {}",
            data(&item, "search").unwrap_or_default(),
            item.text_content().unwrap_or_default().to_lowercase()
        )
        .to_lowercase();

        let category_matches = match filter.as_str() {
            "income" => category == "income",
            "Food" | "Travel" | "Shopping" | "Entertainment" | "Bills" => {
                haystack.contains(&filter.to_ascii_lowercase())
                    || (filter == "Shopping" && haystack.contains("blinkit"))
                    || (filter == "Food" && haystack.contains("coffee"))
                    || (filter == "Bills" && haystack.contains("figma"))
            }
            "subscriptions" => haystack.contains("subscription") || haystack.contains("figma"),
            "flagged" => false,
            _ => category != "income",
        };
        let query_matches = search.is_empty() || haystack.contains(&search);
        let show = category_matches && query_matches;

        set_class(&item, "is-filtered-out", !show);
        if show {
            visible += 1;
        }
    }

    for tray_item in query_all(".tray-filter-item") {
        let category = data(&tray_item, "category").unwrap_or_else(|| "expense".into());
        let flagged = data(&tray_item, "flagged").unwrap_or_else(|| "0".into());
        let autopay = data(&tray_item, "autopay").unwrap_or_else(|| "0".into());
        let haystack = format!(
            "{} {}",
            data(&tray_item, "search").unwrap_or_default(),
            tray_item.text_content().unwrap_or_default().to_lowercase()
        )
        .to_lowercase();
        let category_matches = match filter.as_str() {
            "all" => true,
            "income" => category == "income",
            "subscriptions" => autopay == "1",
            "flagged" => flagged == "1",
            other => category.eq_ignore_ascii_case(other),
        };
        let query_matches = search.is_empty() || haystack.contains(&search);
        set_class(&tray_item, "is-filtered-out", !(category_matches && query_matches));
    }

    if let Some(count) = query("#today-count") {
        let label = if visible == 1 {
            "1 transaction".to_string()
        } else {
            format!("{visible} transactions")
        };
        count.set_text_content(Some(&label));
    }
}

fn close_filter_menu() {
    if let Some(menu) = query("#filter-menu") {
        set_class(&menu, "is-open", false);
    }
    if let Some(button) = query("#filter-button") {
        let _ = button.set_attribute("aria-expanded", "false");
    }
}

fn select_filter(filter: &str) {
    for option in query_all(".filter-option") {
        let selected = data(&option, "filter").as_deref() == Some(filter);
        let _ = option.set_attribute("aria-selected", if selected { "true" } else { "false" });
        set_class(&option, "is-selected", selected);
        if selected {
            if let Some(label) = query("#filter-label") {
                label.set_text_content(Some(&option.text_content().unwrap_or_default()));
            }
        }
    }
    close_filter_menu();
    refresh_activity_filter();
}

fn wire_activity() {
    let Some(button) = query("#filter-button") else {
        return;
    };
    let Some(menu) = query("#filter-menu") else {
        return;
    };

    let menu_for_toggle = menu.clone();
    on_element(&button, "click", move |event| {
        event.stop_propagation();
        haptic_selection();
        let open = !menu_for_toggle.class_list().contains("is-open");
        close_popovers();
        set_class(&menu_for_toggle, "is-open", open);
        if let Some(button) = query("#filter-button") {
            let _ = button.set_attribute("aria-expanded", if open { "true" } else { "false" });
        }
    });

    for option in query_all(".filter-option") {
        let handler_option = option.clone();
        on_element(&option, "click", move |event| {
            event.stop_propagation();
            haptic_selection();
            if let Some(filter) = data(&handler_option, "filter") {
                select_filter(&filter);
            }
        });
    }
}

/* ──────────────────────────────── search ───────────────────────────────── */

fn close_search() {
    let Some(screen) = query(".screen--activity") else {
        return;
    };
    set_class(&screen, "is-searching", false);
    if let Some(button) = query("#search-button") {
        let _ = button.set_attribute("aria-expanded", "false");
    }
    if let Some(input) = query("#activity-search-input") {
        if let Ok(input) = input.dyn_into::<HtmlInputElement>() {
            input.set_value("");
        }
    }
    refresh_activity_filter();
}

fn wire_search() {
    let Some(button) = query("#search-button") else {
        return;
    };

    on_element(&button, "click", move |event| {
        event.stop_propagation();
        haptic_impact("light");
        let Some(screen) = query(".screen--activity") else {
            return;
        };
        let open = !screen.class_list().contains("is-searching");
        set_class(&screen, "is-searching", open);
        if let Some(button) = query("#search-button") {
            let _ = button.set_attribute("aria-expanded", if open { "true" } else { "false" });
        }

        if open {
            close_filter_menu();
            if let Some(input) = query("#activity-search-input") {
                if let Ok(input) = input.dyn_into::<HtmlInputElement>() {
                    let _ = input.focus();
                }
            }
        } else {
            close_search();
        }
    });

    if let Some(input) = query("#activity-search-input") {
        let input_for_escape = input.clone();
        on_element(&input, "input", |_| {
            refresh_activity_filter();
        });
        on_element(&input, "keydown", move |event| {
            if let Ok(key) = event.dyn_into::<KeyboardEvent>() {
                if key.key() == "Escape" {
                    if let Ok(input) = input_for_escape.clone().dyn_into::<HtmlInputElement>() {
                        let _ = input.blur();
                    }
                    close_search();
                }
            }
        });
    }
}

/* ─────────────────────────── press & dismissal ──────────────────────────── */

fn wire_press_feedback() {
    let document = document();
    on(
        document.unchecked_ref::<EventTarget>(),
        "pointerdown",
        |event| {
            let Some(target) = event
                .target()
                .and_then(|target| target.dyn_into::<Element>().ok())
            else {
                return;
            };
            if let Ok(Some(element)) = target.closest(
                ".pressable, .nav-item, .ai-chip, .dock-companion, .orb-button, .mini-toggle, .card-tile, .add-account, .filter-option",
            ) {
                set_class(&element, "is-pressed", true);
            }
        },
    );

    for event_name in ["pointerup", "pointercancel", "blur"] {
        on(
            document.unchecked_ref::<EventTarget>(),
            event_name,
            |_| {
                for element in query_all(".is-pressed") {
                    set_class(&element, "is-pressed", false);
                }
            },
        );
    }
}

fn wire_outside_dismissal() {
    on(
        document().unchecked_ref::<EventTarget>(),
        "click",
        |event| {
            let Some(target) = event
                .target()
                .and_then(|target| target.dyn_into::<Element>().ok())
            else {
                return;
            };

            if target.closest("#filter-button, #filter-menu").ok().flatten().is_none() {
                close_filter_menu();
            }
        },
    );
}

fn handle_app_resume_sync(prompt_pending: bool) {
    store::drain_and_ingest_native_alerts(move |added, patched| {
        if added > 0 || patched > 0 {
            render::sync_all_views();
            refresh_activity_filter();
            if patched > 0 {
                let verified_msg = store::with_state(|s| {
                    s.payment_attempts
                        .iter()
                        .find(|a| a.status == pece_core::types::PaymentAttemptStatus::Patched)
                        .map(|a| {
                            format!(
                                "Verified {} to {}",
                                pece_core::types::format_inr(a.amount_paise),
                                a.payee_name
                            )
                        })
                        .unwrap_or_else(|| "Verified payment from alert".into())
                });
                toast(&verified_msg);
            } else if added > 0 {
                toast(&format!("Synced {added} new UPI alert(s)."));
            }
        }
        if prompt_pending && !sheets::is_sheet_open() {
            if let Some(att) = store::with_state(|s| s.latest_pending_attempt_within_15m().cloned()) {
                sheets::open_payment_return_sheet(&att);
            }
        }
    });
}

fn wire_native_lifecycle() {
    if let Some(win) = window() {
        on(win.unchecked_ref::<EventTarget>(), "pece:app-resumed", |_| {
            handle_app_resume_sync(true);
        });
        on(win.unchecked_ref::<EventTarget>(), "pece:alerts-queued", |_| {
            handle_app_resume_sync(false);
        });
    }

    on(
        document().unchecked_ref::<EventTarget>(),
        "visibilitychange",
        |_| {
            if !document().hidden() {
                handle_app_resume_sync(true);
            }
        },
    );
}
