use std::cell::RefCell;

use pece_core::agents::{apply_approval, reject_approval};
use pece_core::parser::{
    infer_category_and_brand, parse_indian_amount_to_paise, parse_upi_qr, resolve_upi_launch_uri,
    ParsedUpiQr,
};
use pece_core::types::{
    format_inr, format_inr_signed, Category, PaymentAttempt, PendingApproval, ReminderStatus,
    TxnKind,
};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::spawn_local;
use web_sys::{Element, Event, FileReader, HtmlInputElement, HtmlTextAreaElement};

use crate::render::{escape_html, sync_all_views};
use crate::store::NativePlatformInfo;
use crate::{haptic_impact, haptic_selection, refresh_activity_filter, store, toast};

thread_local! {
    static ACTIVE_QR: RefCell<Option<ParsedUpiQr>> = const { RefCell::new(None) };
    static PENDING_SEND_DRAFT: RefCell<Option<SendDraft>> = const { RefCell::new(None) };
}

#[derive(Clone)]
struct SendDraft {
    payee_vpa: String,
    payee_name: String,
    amount_paise: i64,
    category: Category,
    note: String,
    raw_qr: Option<String>,
    is_verified_merchant: bool,
    budget_impact: String,
}

fn doc() -> Option<web_sys::Document> {
    web_sys::window()?.document()
}

fn q(sel: &str) -> Option<Element> {
    doc()?.query_selector(sel).ok().flatten()
}

fn val_input(sel: &str) -> String {
    if let Some(el) = q(sel) {
        if let Ok(inp) = el.clone().dyn_into::<HtmlInputElement>() {
            return inp.value();
        }
        if let Ok(ta) = el.dyn_into::<HtmlTextAreaElement>() {
            return ta.value();
        }
    }
    String::new()
}

pub fn is_sheet_open() -> bool {
    q("#bottom-sheet")
        .map(|el| !el.has_attribute("hidden"))
        .unwrap_or(false)
}

fn show_sheet(title: &str, subtitle: &str, body_html: &str) {
    if let Some(t) = q("#bottom-sheet-title") {
        t.set_text_content(Some(title));
    }
    if let Some(s) = q("#bottom-sheet-subtitle") {
        s.set_text_content(Some(subtitle));
    }
    if let Some(b) = q("#bottom-sheet-body") {
        b.set_inner_html(body_html);
        b.set_scroll_top(0);
    }
    if let Some(bd) = q("#modal-backdrop") {
        let _ = bd.remove_attribute("hidden");
    }
    if let Some(sh) = q("#bottom-sheet") {
        let _ = sh.remove_attribute("hidden");
    }
}

pub fn close_sheet() {
    ACTIVE_QR.with(|c| *c.borrow_mut() = None);
    PENDING_SEND_DRAFT.with(|c| *c.borrow_mut() = None);
    if let Some(bd) = q("#modal-backdrop") {
        let _ = bd.set_attribute("hidden", "");
    }
    if let Some(sh) = q("#bottom-sheet") {
        let _ = sh.set_attribute("hidden", "");
    }
    if let Some(b) = q("#bottom-sheet-body") {
        b.set_inner_html("");
    }
}

fn render_pill_strip(
    hidden_input_id: &str,
    options: &[(&str, &str)],
    active_val: &str,
    scrollable: bool,
) -> String {
    let cls_wrap = if scrollable { "pill-strip" } else { "pill-grid" };
    let mut chips = String::new();
    for (val, label) in options {
        let active_cls = if *val == active_val { " is-active" } else { "" };
        chips.push_str(&format!(
            r#"<button class="pill-chip{active_cls} pressable" type="button" data-pill-target="{}" data-pill-val="{}">{}</button>"#,
            escape_html(hidden_input_id),
            escape_html(val),
            escape_html(label)
        ));
    }
    format!(
        r#"<div class="{cls_wrap}"><input type="hidden" id="{}" value="{}">{chips}</div>"#,
        escape_html(hidden_input_id),
        escape_html(active_val)
    )
}

fn initial_avatar(name: &str) -> String {
    name.trim()
        .chars()
        .find(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_uppercase().to_string())
        .unwrap_or_else(|| "P".into())
}

fn category_impact_line(cat: Category, amt_paise: i64) -> String {
    store::with_state(|s| {
        s.compute_budget_usage()
            .into_iter()
            .find(|u| u.category == cat)
            .map(|u| {
                let after = u.spent_paise + amt_paise;
                let pct = if u.limit_paise > 0 {
                    (after as f64 / u.limit_paise as f64) * 100.0
                } else {
                    0.0
                };
                format!(
                    "{}: {} → {} ({:.0}% of {})",
                    cat.as_str(),
                    format_inr(u.spent_paise),
                    format_inr(after),
                    pct,
                    format_inr(u.limit_paise)
                )
            })
            .unwrap_or_else(|| format!("Deducts {} from wallet balance", format_inr(amt_paise)))
    })
}

/* ─────────────────────────── 1. Scan & Pay (UPI QR) ─────────────────────────── */

pub fn open_scan_pay_sheet() {
    store::invoke_native_scan_qr(|raw_opt, cancelled, reason| {
        if cancelled {
            return;
        }
        if let Some(raw) = raw_opt {
            if let Some(qr) = parse_upi_qr(&raw) {
                open_qr_review_sheet(qr);
                return;
            }
            toast("Scanned QR is not a valid UPI payment code.");
            return;
        }
        if let Some(ref r) = reason {
            if !r.ends_with("_fallback") && r != "web_preview" {
                toast("Camera scanner unavailable — paste UPI QR link below.");
            }
        }
        open_scan_paste_fallback_sheet();
    });
}

fn open_scan_paste_fallback_sheet() {
    let html = r#"
      <div class="sheet-info-note">
        Live camera QR scanning runs via Google Play Services on Android. On iOS or desktop, paste any <strong>upi://pay?...</strong> QR link below to pay or log cleanly.
      </div>
      <form class="sheet-form" id="qr-paste-form">
        <label class="sheet-label">UPI Payment Link
          <textarea class="sheet-textarea" id="qr-raw-input" placeholder="upi://pay?pa=merchant@okicici&pn=Merchant&am=250.00&cu=INR" required></textarea>
        </label>
        <button class="sheet-btn-primary pressable" type="submit">Continue</button>
      </form>
    "#;
    show_sheet(
        "Scan & Pay",
        "Parse any PhonePe, GPay or BharatPe UPI QR link",
        html,
    );
}

fn upi_app_selector_pills(target_id: &str, selected: &str) -> String {
    render_pill_strip(
        target_id,
        &[
            ("phonepe", "PhonePe"),
            ("gpay", "GPay"),
            ("paytm", "Paytm"),
            ("bhim", "BHIM"),
            ("system", "Ask"),
        ],
        selected,
        false,
    )
}

pub fn open_qr_review_sheet(qr: ParsedUpiQr) {
    let (inferred_cat, _, _) = infer_category_and_brand(
        &qr.payee_name,
        &qr.payee_name,
        &qr.payee_vpa,
        TxnKind::Expense,
    );
    let default_cat = match inferred_cat {
        Category::Food
        | Category::Travel
        | Category::Shopping
        | Category::Entertainment
        | Category::Bills
        | Category::Health => inferred_cat.as_str(),
        _ => "Food",
    };

    let avatar = initial_avatar(&qr.payee_name);
    let name_esc = escape_html(&qr.payee_name);
    let vpa_esc = escape_html(&qr.payee_vpa);
    let verified_badge = if qr.is_verified_merchant {
        r#"<span class="verified-pill">Verified Merchant</span>"#
    } else {
        r#"<span class="status-pill">Personal UPI</span>"#
    };
    let p2p_note = if qr.is_verified_merchant {
        String::new()
    } else {
        r#"<p class="bottom-sheet__subtitle">Personal UPI ID · If PhonePe declines unsigned intents, tap Paytm/BHIM or paste copied ID</p>"#.to_string()
    };

    let amount_block = if let (true, Some(locked_paise)) = (qr.has_locked_amount, qr.amount_paise) {
        let rupees = format!("{:.2}", locked_paise as f64 / 100.0);
        format!(
            r#"
            <div class="hero-amount-wrap">
              <div class="hero-amount-row">
                <span class="hero-amount-currency">₹</span>
                <span class="hero-amount-locked">{}</span>
              </div>
              <input type="hidden" id="qr-pay-amount" value="{rupees}">
              <span class="hero-amount-caption">Amount locked by merchant QR</span>
            </div>
            "#,
            escape_html(format_inr(locked_paise).trim_start_matches('₹'))
        )
    } else {
        let prefill = qr
            .amount_paise
            .map(|p| format!("{:.2}", p as f64 / 100.0))
            .unwrap_or_default();
        format!(
            r#"
            <div class="hero-amount-wrap">
              <div class="hero-amount-row">
                <span class="hero-amount-currency">₹</span>
                <input class="hero-amount-input" id="qr-pay-amount" type="text" inputmode="decimal" value="{prefill}" placeholder="0.00" required>
              </div>
              <span class="hero-amount-caption">Enter amount in rupees</span>
            </div>
            "#
        )
    };

    let cat_pills = render_pill_strip(
        "qr-pay-cat",
        &[
            ("Food", "Food"),
            ("Travel", "Travel"),
            ("Shopping", "Shopping"),
            ("Bills", "Bills"),
            ("Health", "Health"),
            ("Entertainment", "Entertainment"),
            ("Other", "Other"),
        ],
        default_cat,
        true,
    );

    let preferred_upi = store::with_state(|s| s.settings.preferred_upi_app.clone());
    let upi_pills = upi_app_selector_pills("qr-pay-upi-app", &preferred_upi);
    let note_prefill = escape_html(&qr.note);
    let preview_impact = category_impact_line(
        Category::from_lossy(default_cat),
        qr.amount_paise.unwrap_or(0),
    );

    ACTIVE_QR.with(|c| *c.borrow_mut() = Some(qr));

    let html = format!(
        r#"
        <div class="merchant-hero-card">
          <div class="merchant-hero-left">
            <span class="merchant-avatar-pill">{avatar}</span>
            <div>
              <p class="sheet-item-title">{name_esc}</p>
              <p class="bottom-sheet__subtitle">{vpa_esc}</p>
            </div>
          </div>
          {verified_badge}
        </div>
        {p2p_note}
        <form class="sheet-form" id="qr-pay-form">
          {amount_block}
          <div class="sheet-label">Pay with{upi_pills}</div>
          <div class="sheet-label">Category{cat_pills}</div>
          <label class="sheet-label">Note
            <input class="sheet-input" id="qr-pay-note" type="text" value="{note_prefill}" placeholder="Add a note (optional)">
          </label>
          <div class="approval-card">
            <div class="approval-kv"><span>Monthly impact</span><span>{}</span></div>
          </div>
          <button class="sheet-btn-crimson pressable" type="submit">Pay via UPI App</button>
        </form>
        "#,
        escape_html(&preview_impact)
    );
    show_sheet("Pay Merchant", "Verified locally before opening UPI app", &html);
}

/* ─────────────────────────── 2. Send Money & Confirm ─────────────────────────── */

pub fn open_send_money_sheet() {
    let cat_pills = render_pill_strip(
        "send-cat",
        &[
            ("Transfer", "Transfer"),
            ("Food", "Food"),
            ("Bills", "Bills"),
            ("Shopping", "Shopping"),
            ("Other", "Other"),
        ],
        "Transfer",
        true,
    );

    let html = format!(
        r#"
        <form class="sheet-form" id="send-money-form">
          <div class="hero-amount-wrap">
            <div class="hero-amount-row">
              <span class="hero-amount-currency">₹</span>
              <input class="hero-amount-input" id="send-amount" type="text" inputmode="decimal" placeholder="0.00" required>
            </div>
            <span class="hero-amount-caption">Transfer amount</span>
          </div>
          <label class="sheet-label">Recipient UPI ID
            <input class="sheet-input" id="send-vpa" type="text" placeholder="name@okicici or phone@upi" required>
          </label>
          <label class="sheet-label">Recipient Name
            <input class="sheet-input" id="send-name" type="text" placeholder="Full name or merchant" required>
          </label>
          <div class="sheet-label">Category{cat_pills}</div>
          <label class="sheet-label">Note
            <input class="sheet-input" id="send-note" type="text" placeholder="Optional note">
          </label>
          <button class="sheet-btn-primary pressable" type="submit">Continue</button>
        </form>
        "#
    );
    show_sheet("Send Money", "Pay any UPI ID directly", &html);
}

fn open_send_confirm_sheet(draft: SendDraft) {
    let name_esc = escape_html(&draft.payee_name);
    let vpa_esc = escape_html(&draft.payee_vpa);
    let amt_str = format_inr(draft.amount_paise);
    let avatar = initial_avatar(&draft.payee_name);
    let note_display = if draft.note.trim().is_empty() {
        "Instant UPI transfer".to_string()
    } else {
        escape_html(&draft.note)
    };
    let impact_esc = escape_html(&draft.budget_impact);

    PENDING_SEND_DRAFT.with(|c| *c.borrow_mut() = Some(draft));

    let html = format!(
        r#"
        <div class="merchant-hero-card">
          <div class="merchant-hero-left">
            <span class="merchant-avatar-pill">{avatar}</span>
            <div>
              <p class="sheet-item-title">{name_esc}</p>
              <p class="bottom-sheet__subtitle">{vpa_esc}</p>
            </div>
          </div>
          <span class="sheet-item-amt">{amt_str}</span>
        </div>
        <div class="approval-card">
          <div class="approval-kv"><span>From</span><span>Primary UPI Account · 4320</span></div>
          <div class="approval-kv"><span>Budget impact</span><span>{impact_esc}</span></div>
          <div class="approval-kv"><span>Note</span><span>{note_display}</span></div>
        </div>
        <div class="sheet-row">
          <button class="sheet-btn-ghost pressable" type="button" data-sheet-action="cancel-send">Cancel</button>
          <button class="sheet-btn-crimson pressable" type="button" data-sheet-action="confirm-send-pay">Pay Now</button>
        </div>
        "#
    );
    show_sheet("Confirm Payment", "Nothing leaves your account until confirmed", &html);
}

pub fn open_payment_return_sheet(att: &PaymentAttempt) {
    let id_esc = escape_html(&att.id);
    let name_esc = escape_html(&att.payee_name);
    let vpa_esc = escape_html(&att.payee_vpa);
    let amt_str = format_inr(att.amount_paise);
    let avatar = initial_avatar(&att.payee_name);

    let html = format!(
        r#"
        <div class="merchant-hero-card">
          <div class="merchant-hero-left">
            <span class="merchant-avatar-pill">{avatar}</span>
            <div>
              <p class="sheet-item-title">{name_esc}</p>
              <p class="bottom-sheet__subtitle">{vpa_esc}</p>
            </div>
          </div>
          <span class="status-pill"><span class="status-dot is-warn"></span>Awaiting confirmation</span>
        </div>
        <div class="hero-amount-wrap">
          <div class="hero-amount-row">
            <span class="hero-amount-currency">₹</span>
            <span class="hero-amount-locked">{}</span>
          </div>
          <span class="hero-amount-caption">Confirm once completed — delayed bank SMS attaches Ref cleanly</span>
        </div>
        <div class="sheet-row">
          <button class="sheet-btn-ghost pressable" type="button" data-cancel-attempt="{id_esc}">Not Paid</button>
          <button class="sheet-btn-primary pressable" type="button" data-confirm-attempt="{id_esc}">Log Payment</button>
        </div>
        <button class="sheet-btn-compact pressable" type="button" data-copy-vpa="{vpa_esc}">Copy UPI ID ({vpa_esc})</button>
        "#,
        escape_html(amt_str.trim_start_matches('₹'))
    );
    show_sheet(
        &format!("Paid {amt_str} to {}?", name_esc),
        "One tap prevents duplicate entries",
        &html,
    );
}

/* ─────────────────────────── 3. Add Expense (Manual / Import CSV) ─────────────────────────── */

pub fn open_ingest_sheet(active_tab: &str) {
    let tab_cls = |name: &str| {
        if active_tab == name {
            "sheet-tab is-active"
        } else {
            "sheet-tab"
        }
    };

    let tabs = format!(
        r#"
        <div class="sheet-tabs" role="tablist">
          <button class="{}" type="button" data-ingest-tab="manual">Manual</button>
          <button class="{}" type="button" data-ingest-tab="csv">Import Statement</button>
        </div>
        "#,
        tab_cls("manual"),
        tab_cls("csv")
    );

    let panel = match active_tab {
        "csv" => r#"
          <div class="sheet-form">
            <label class="sheet-file-card">
              <span class="sheet-item-title">Select Bank or UPI Statement</span>
              <span class="bottom-sheet__subtitle">Supports .pdf (SBI/HDFC/ICICI/Axis), .csv &amp; .txt · Processed 100% on-device</span>
              <input id="csv-file-input" type="file" accept=".pdf,.csv,.txt,application/pdf,text/csv">
            </label>
            <button class="sheet-btn-primary pressable" type="button" data-sheet-action="sync-bank-sms">Sync Bank SMS (Last 30 Days)</button>
          </div>
        "#
        .to_string(),
        _ => {
            let kind_pills = render_pill_strip(
                "manual-kind",
                &[
                    ("EXPENSE", "Expense"),
                    ("INCOME", "Income"),
                    ("INVESTMENT", "SIP"),
                    ("SELF_TRANSFER", "Self Transfer"),
                ],
                "EXPENSE",
                true,
            );
            let cat_pills = render_pill_strip(
                "manual-category",
                &[
                    ("Food", "Food"),
                    ("Travel", "Travel"),
                    ("Shopping", "Shopping"),
                    ("Entertainment", "Entertainment"),
                    ("Bills", "Bills"),
                    ("Other", "Other"),
                ],
                "Food",
                true,
            );
            let autopay_pills = render_pill_strip(
                "manual-autopay",
                &[("0", "One-time"), ("1", "Monthly Autopay")],
                "0",
                false,
            );

            format!(
                r#"
                <form class="sheet-form" id="manual-txn-form">
                  <div class="hero-amount-wrap">
                    <div class="hero-amount-row">
                      <span class="hero-amount-currency">₹</span>
                      <input class="hero-amount-input" id="manual-amount" type="text" inputmode="decimal" placeholder="0.00" required>
                    </div>
                    <span class="hero-amount-caption">Amount in rupees</span>
                  </div>
                  <label class="sheet-label">Merchant or Description
                    <input class="sheet-input" id="manual-title" type="text" placeholder="Blue Tokai Coffee" required>
                  </label>
                  <div class="sheet-label">Type{kind_pills}</div>
                  <div class="sheet-label">Category{cat_pills}</div>
                  <div class="sheet-label">Schedule{autopay_pills}</div>
                  <button class="sheet-btn-primary pressable" type="submit">Save Expense</button>
                </form>
                "#
            )
        }
    };

    show_sheet(
        "Add Expense",
        "Private on-device ledger · Zero bank logins",
        &format!("{tabs}{panel}"),
    );
    wire_csv_file_input();
}

/* ─────────────────────────── 4. Auto-Track UPI Sheet ─────────────────────────── */

pub fn open_autotrack_sheet() {
    render_autotrack_sheet(None);
    store::invoke_native_platform_info(|info| {
        render_autotrack_sheet(Some(info));
    });
}

fn render_autotrack_sheet(info_opt: Option<NativePlatformInfo>) {
    let is_android = info_opt
        .as_ref()
        .map(|i| i.has_notification_listener)
        .unwrap_or(false);
    let notif_enabled = info_opt
        .as_ref()
        .map(|i| i.notification_access_enabled)
        .unwrap_or(false);
    let battery_ok = info_opt
        .as_ref()
        .map(|i| i.battery_optimization_ignored)
        .unwrap_or(false);
    let service_connected = info_opt
        .as_ref()
        .map(|i| i.service_connected)
        .unwrap_or(false);
    let pending_cnt = info_opt.as_ref().map(|i| i.pending_alert_count).unwrap_or(0);

    let preferred_upi = store::with_state(|s| s.settings.preferred_upi_app.clone());
    let upi_pills = upi_app_selector_pills("autotrack-upi-app", &preferred_upi);

    let html = if is_android {
        let notif_lbl = if notif_enabled { "Active" } else { "Off" };
        let notif_dot = if notif_enabled { "is-active" } else { "is-warn" };
        let battery_lbl = if battery_ok { "Unrestricted" } else { "Restricted" };
        let battery_dot = if battery_ok { "is-active" } else { "is-warn" };
        let service_lbl = if service_connected { "Connected" } else { "Standby" };
        let status_pill = if notif_enabled && battery_ok {
            r#"<span class="status-pill"><span class="status-dot is-active"></span>Auto-Track Ready</span>"#
        } else {
            r#"<span class="status-pill"><span class="status-dot is-warn"></span>Setup Required</span>"#
        };
        let sync_btn = if pending_cnt > 0 {
            format!(
                r#"<button class="sheet-btn-primary pressable" type="button" data-sheet-action="drain-native-alerts">Sync {pending_cnt} Pending Alert(s)</button>"#
            )
        } else {
            r#"<button class="sheet-btn-primary pressable" type="button" data-sheet-action="drain-native-alerts">Check Queued Alerts</button>"#
                .to_string()
        };

        format!(
            r#"
            <div class="approval-card">
              {status_pill}
              <p class="bottom-sheet__subtitle">Reads GPay, PhonePe, Paytm, bank apps &amp; SMS locally. OTPs, loan bait, and links are blocked on-device.</p>
              <div class="approval-kv"><span>Notification Access</span><span><em class="status-dot {notif_dot}" style="display:inline-block;margin-right:6px;"></em>{notif_lbl}</span></div>
              <div class="approval-kv"><span>Background Service</span><span>{service_lbl}</span></div>
              <div class="approval-kv"><span>Battery Optimization</span><span><em class="status-dot {battery_dot}" style="display:inline-block;margin-right:6px;"></em>{battery_lbl}</span></div>
            </div>
            <div class="sheet-form">
              <div class="sheet-label">Default UPI App{upi_pills}</div>
              <button class="sheet-btn-crimson pressable" type="button" data-sheet-action="sync-bank-sms">Sync Bank SMS (Last 30 Days)</button>
              <button class="sheet-btn-compact pressable" type="button" data-sheet-action="open-app-info">1. Allow Restricted Settings (App Info)</button>
              <button class="sheet-btn-compact pressable" type="button" data-sheet-action="open-notif-settings">2. Enable Notification Access</button>
              <button class="sheet-btn-compact pressable" type="button" data-sheet-action="request-battery-opt">3. Disable Battery Optimization</button>
              <button class="sheet-btn-compact pressable" type="button" data-sheet-action="open-autostart-settings">4. Allow Background Autostart (MIUI / OEM)</button>
              {sync_btn}
            </div>
            "#
        )
    } else {
        format!(
            r#"
            <div class="approval-card">
              <span class="status-pill"><span class="status-dot is-active"></span>iOS Privacy Protection</span>
              <p class="bottom-sheet__subtitle">Apple iOS prevents third-party apps from reading bank SMS or UPI notifications in the background.</p>
              <div class="approval-kv"><span>Bank logins required</span><span>None (0)</span></div>
              <div class="approval-kv"><span>Scan &amp; Pay logging</span><span>1-tap return confirmation</span></div>
              <div class="approval-kv"><span>Android Auto-Track</span><span>Full background listener + SMS sync</span></div>
            </div>
            <div class="sheet-form">
              <div class="sheet-label">Preferred UPI App{upi_pills}</div>
              <button class="sheet-btn-primary pressable" type="button" data-sheet-action="open-scan-from-autotrack">Open Scan &amp; Pay</button>
            </div>
            "#
        )
    };

    show_sheet(
        "Auto-Track UPI",
        "Zero bank credentials · Matches UPI alerts & Bank SMS",
        &html,
    );
}

/* ─────────────────────────── 5. Inbox, Alerts, Detail, Approval ─────────────────────────── */

const VENDOR_CHIP_PRESETS: &[(&str, &str)] = &[
    ("Groceries", "Groceries"),
    ("Snacks & Toffees", "Snacks & Toffees"),
    ("Chai & Food", "Chai & Food"),
    ("Dairy & Milk", "Dairy & Milk"),
    ("Medical", "Medical"),
    ("Travel & Fuel", "Travel & Fuel"),
    ("Shopping", "Shopping"),
    ("Bills", "Bills"),
    ("Investment", "Investment"),
    ("Friend / Family", "Friend / Family"),
    ("Rent", "Rent"),
    ("Other", "Other"),
];

fn vendor_chip_to_cat_kind(chip: &str, current_kind: TxnKind) -> (Category, TxnKind) {
    match chip.trim() {
        "Groceries" | "Snacks & Toffees" | "Chai & Food" | "Dairy & Milk" => {
            (Category::Food, TxnKind::Expense)
        }
        "Medical" => (Category::Health, TxnKind::Expense),
        "Travel & Fuel" => (Category::Travel, TxnKind::Expense),
        "Shopping" => (Category::Shopping, if current_kind == TxnKind::Income { TxnKind::Income } else { TxnKind::Expense }),
        "Bills" | "Rent" => (Category::Bills, TxnKind::Expense),
        "Investment" => (Category::Investment, TxnKind::Investment),
        "Friend / Family" => (
            if current_kind == TxnKind::Income {
                Category::Salary
            } else {
                Category::Transfer
            },
            if current_kind == TxnKind::Income {
                TxnKind::Income
            } else {
                TxnKind::Expense
            },
        ),
        _ => (
            Category::from_lossy(chip),
            if current_kind == TxnKind::Income {
                TxnKind::Income
            } else {
                TxnKind::Expense
            },
        ),
    }
}

fn default_chip_for_txn(cat: Category, existing_tag: Option<&str>) -> &'static str {
    if let Some(tag) = existing_tag {
        for (val, _) in VENDOR_CHIP_PRESETS {
            if tag.eq_ignore_ascii_case(val) {
                return val;
            }
        }
    }
    match cat {
        Category::Food => "Chai & Food",
        Category::Health => "Medical",
        Category::Travel => "Travel & Fuel",
        Category::Shopping => "Shopping",
        Category::Bills => "Bills",
        Category::Investment => "Investment",
        Category::Transfer | Category::Salary => "Friend / Family",
        Category::Entertainment | Category::Other => "Other",
    }
}

fn checkbox_checked(sel: &str) -> bool {
    q(sel)
        .and_then(|e| e.dyn_into::<HtmlInputElement>().ok())
        .map(|i| i.checked())
        .unwrap_or(true)
}

pub fn open_inbox_sheet() {
    let html = store::with_state(|state| {
        let items = state.needs_review_items();
        if items.is_empty() {
            return r#"<div class="approval-card"><p class="sheet-item-title">All caught up</p><p class="bottom-sheet__subtitle">Every merchant and UPI ID has been recognized automatically.</p></div>"#.to_string();
        }
        let mut out = String::new();
        for t in items {
            let id = escape_html(&t.id);
            let vpa = if t.vpa.is_empty() {
                escape_html(&t.merchant)
            } else {
                escape_html(&t.vpa)
            };
            let amt = format_inr_signed(t.amount_paise, t.txn_kind);
            let cat_input_id = format!("inbox-cat-{id}");
            let cat_pills = render_pill_strip(
                &cat_input_id,
                VENDOR_CHIP_PRESETS,
                default_chip_for_txn(t.category, None),
                false,
            );
            out.push_str(&format!(
                r#"
                <div class="sheet-item-card">
                  <div class="sheet-item-top">
                    <div>
                      <p class="sheet-item-title">{vpa}</p>
                      <p class="bottom-sheet__subtitle">{}</p>
                    </div>
                    <span class="sheet-item-amt">{amt}</span>
                  </div>
                  <label class="sheet-label">Who is this?
                    <input class="sheet-input" id="inbox-name-{id}" type="text" placeholder="Shop or person name (e.g. Raju Kirana)" value="">
                  </label>
                  <div class="sheet-label">Type{cat_pills}</div>
                  <input class="sheet-input" id="inbox-tag-{id}" type="text" placeholder="Optional note or tag (e.g. groceries, daily chai)" value="">
                  <label class="sheet-toggle-row">
                    <input class="sheet-toggle-input" id="inbox-remember-{id}" type="checkbox" checked>
                    <span>Remember for all past &amp; future payments</span>
                  </label>
                  <button class="sheet-btn-primary pressable" type="button" data-resolve-inbox="{id}">Save &amp; Remember</button>
                </div>
                "#,
                escape_html(&t.notes)
            ));
        }
        out
    });
    show_sheet(
        "Identify Vendors",
        "Teach Pece once — all past & future alerts auto-label",
        &html,
    );
}

pub fn open_alerts_sheet() {
    let html = store::with_state(|state| {
        let mut out = String::new();
        let usages = state.compute_budget_usage();
        let warns: Vec<_> = usages.into_iter().filter(|u| u.threshold_80).collect();
        let flagged = state.flagged_items();

        for w in &warns {
            out.push_str(&format!(
                r#"<div class="sheet-item-card"><div class="sheet-item-top"><span class="approval-badge">Budget {:.0}%</span><span class="sheet-item-amt">{} / {}</span></div><p class="sheet-item-title">{} approaching monthly cap</p></div>"#,
                w.pct,
                format_inr(w.spent_paise),
                format_inr(w.limit_paise),
                w.category.as_str()
            ));
        }

        for f in &flagged {
            let tag = if f.is_duplicate_flag {
                "Possible Duplicate"
            } else {
                "Unusual Amount"
            };
            out.push_str(&format!(
                r#"<div class="sheet-item-card"><div class="sheet-item-top"><span class="approval-badge">{tag}</span><span class="sheet-item-amt">{}</span></div><p class="sheet-item-title">{}</p><p class="bottom-sheet__subtitle">{}</p><button class="sheet-btn-ghost pressable" type="button" data-open-txn="{}">Inspect</button></div>"#,
                format_inr(f.amount_paise),
                escape_html(&f.title),
                escape_html(&f.notes),
                escape_html(&f.id)
            ));
        }

        out.push_str(r#"<span class="sheet-label" style="margin-top:2px;">Upcoming Bills</span>"#);
        for r in &state.reminders {
            if r.status == ReminderStatus::Cancelled {
                continue;
            }
            let status = match r.status {
                ReminderStatus::Paid => "Paid",
                ReminderStatus::Verified => "Verified",
                ReminderStatus::Scheduled => "Scheduled",
                ReminderStatus::Paused => "Paused",
                ReminderStatus::Cancelled => "Cancelled",
            };
            out.push_str(&format!(
                r#"<div class="sheet-item-card"><div class="sheet-item-top"><div><p class="sheet-item-title">{}</p><p class="bottom-sheet__subtitle">Due {} · {status}</p></div><span class="sheet-item-amt">{}</span></div></div>"#,
                escape_html(&r.title),
                escape_html(&r.due_date),
                format_inr(r.amount_paise)
            ));
        }
        out
    });
    show_sheet(
        "Alerts & Bills",
        "Budget limits, duplicate checks & upcoming due dates",
        &html,
    );
}

pub fn open_txn_detail_sheet(txn_id: &str) {
    let html_opt = store::with_state(|state| {
        let t = state.transactions.iter().find(|t| t.id == txn_id)?;
        let id = escape_html(&t.id);
        let title = escape_html(&t.title);
        let vpa = if t.vpa.is_empty() {
            "Manual entry".into()
        } else {
            escape_html(&t.vpa)
        };
        let amt = format_inr_signed(t.amount_paise, t.txn_kind);
        let kind = t.txn_kind.as_str();
        let utr_row = if t.utr.is_empty() {
            String::new()
        } else {
            format!(
                r#"<div class="approval-kv"><span>UPI Ref (UTR)</span><span>{}</span></div>"#,
                escape_html(&t.utr)
            )
        };

        let existing_tag = state
            .merchant_mappings
            .iter()
            .find(|m| {
                (!t.vpa.is_empty() && m.vpa_or_key.eq_ignore_ascii_case(&t.vpa))
                    || m.display_title.eq_ignore_ascii_case(&t.merchant)
            })
            .and_then(|m| m.vendor_tag.as_deref());
        let cat_pills = render_pill_strip(
            "detail-cat-value",
            VENDOR_CHIP_PRESETS,
            default_chip_for_txn(t.category, existing_tag),
            false,
        );
        let tag_val = escape_html(existing_tag.unwrap_or(""));

        let flag_btn = if t.is_duplicate_flag || t.is_anomaly_flag {
            format!(r#"<button class="sheet-btn-crimson pressable" type="button" data-dismiss-flag="{id}">Clear Flag</button>"#)
        } else {
            String::new()
        };

        Some(format!(
            r#"
            <div class="approval-card">
              <div class="approval-kv"><span>Amount</span><span>{amt}</span></div>
              <div class="approval-kv"><span>UPI ID</span><span>{vpa}</span></div>
              {utr_row}
              <div class="approval-kv"><span>Type</span><span>{kind}</span></div>
              <div class="approval-kv"><span>Time</span><span>{}</span></div>
              <div class="approval-kv"><span>Notes</span><span>{}</span></div>
            </div>
            <div class="sheet-form">
              <label class="sheet-label">Who is this?
                <input class="sheet-input" id="detail-title-input" type="text" value="{title}" placeholder="Shop or person name">
              </label>
              <div class="sheet-label">Category{cat_pills}</div>
              <label class="sheet-label">Optional Note / Tag
                <input class="sheet-input" id="detail-tag-input" type="text" value="{tag_val}" placeholder="e.g. groceries, toffees, daily chai">
              </label>
              <label class="sheet-toggle-row">
                <input class="sheet-toggle-input" id="detail-remember-toggle" type="checkbox" checked>
                <span>Remember for all past &amp; future payments</span>
              </label>
              <button class="sheet-btn-primary pressable" type="button" data-save-detail="{id}">Save &amp; Remember</button>
              {flag_btn}
            </div>
            "#,
            escape_html(&t.occurred_at_ist),
            escape_html(&t.notes)
        ))
    });

    if let Some(html) = html_opt {
        show_sheet("Identify Vendor", "Edit vendor, tag or remember rule", &html);
    }
}

pub fn open_approval_sheet(approval: PendingApproval) {
    let title = escape_html(&approval.action_title);
    let amt = escape_html(&approval.amount_or_limit_label);
    let impact = escape_html(&approval.budget_impact);
    let summary = escape_html(&approval.summary);

    store::set_pending_approval(Some(approval));

    let html = format!(
        r#"
        <div class="approval-card">
          <span class="approval-badge">Confirmation Required</span>
          <div class="approval-kv"><span>Action</span><span>{title}</span></div>
          <div class="approval-kv"><span>Amount</span><span>{amt}</span></div>
          <div class="approval-kv"><span>Budget Impact</span><span>{impact}</span></div>
        </div>
        <p class="bottom-sheet__subtitle">{summary}</p>
        <div class="sheet-row">
          <button class="sheet-btn-ghost pressable" type="button" data-sheet-action="reject-hitl">Cancel</button>
          <button class="sheet-btn-crimson pressable" type="button" data-sheet-action="approve-hitl">Confirm</button>
        </div>
        "#
    );
    show_sheet("Confirm Change", "Nothing changes until you approve", &html);
}

/* ─────────────────────────── Execution & Event Wiring ─────────────────────────── */

fn start_upi_payment_flow(
    raw_qr_payload: Option<String>,
    payee_vpa: String,
    payee_name: String,
    amount_paise: i64,
    category: Category,
    note: String,
    is_verified_merchant: bool,
    launch_uri: String,
) {
    spawn_local(async move {
        let attempt = store::mutate_state(|s| {
            s.create_payment_attempt(
                raw_qr_payload,
                &payee_vpa,
                &payee_name,
                amount_paise,
                category,
                &note,
                is_verified_merchant,
            )
        });
        let _ = store::persist_state_confirmed().await;
        let att_for_ui = attempt.clone();
        let preferred_app = store::with_state(|s| s.settings.preferred_upi_app.clone());
        store::invoke_native_launch_upi(launch_uri, preferred_app, move |launched, mode, copied_vpa, err| {
            if launched {
                close_sheet();
                if copied_vpa.is_some() {
                    toast("UPI ID copied · Paste in PhonePe if blocked");
                } else {
                    toast("Opening UPI app — Pece will confirm when you return.");
                }
            } else {
                if mode == "no_upi_app" {
                    toast("No UPI app installed — confirm manually below if paid elsewhere.");
                } else if let Some(msg) = err {
                    if !msg.is_empty() {
                        toast(&msg);
                    }
                }
                open_payment_return_sheet(&att_for_ui);
            }
        });
    });
}

fn wire_csv_file_input() {
    let Some(inp) = q("#csv-file-input") else {
        return;
    };
    let inp_clone = inp.clone();
    let cb = Closure::<dyn FnMut(Event)>::new(move |_| {
        let Ok(file_input) = inp_clone.clone().dyn_into::<HtmlInputElement>() else {
            return;
        };
        let Some(files) = file_input.files() else {
            return;
        };
        let Some(file) = files.item(0) else {
            return;
        };
        let filename = file.name();
        let lower_name = filename.to_ascii_lowercase();
        let Ok(reader) = FileReader::new() else {
            return;
        };
        let r_clone = reader.clone();
        if lower_name.ends_with(".pdf") {
            toast("Extracting PDF statement locally...");
            let onload = Closure::<dyn FnMut(Event)>::new(move |_| {
                if let Ok(res) = r_clone.result() {
                    let arr = js_sys::Uint8Array::new(&res);
                    let bytes = arr.to_vec();
                    let fname_inner = filename.clone();
                    store::invoke_import_statement_bytes(filename.clone(), bytes, move |res| {
                        match res {
                            Ok(text) => {
                                let outcome = store::mutate_state(|s| {
                                    s.ingest_statement_text(&text, &fname_inner)
                                });
                                sync_all_views();
                                refresh_activity_filter();
                                close_sheet();
                                toast(&outcome.message);
                            }
                            Err(err) => {
                                toast(&err);
                            }
                        }
                    });
                }
            });
            reader.set_onload(Some(onload.as_ref().unchecked_ref()));
            onload.forget();
            let _ = reader.read_as_array_buffer(&file);
        } else {
            let onload = Closure::<dyn FnMut(Event)>::new(move |_| {
                if let Ok(res) = r_clone.result() {
                    if let Some(txt) = res.as_string() {
                        let outcome =
                            store::mutate_state(|s| s.ingest_statement_text(&txt, &filename));
                        sync_all_views();
                        refresh_activity_filter();
                        close_sheet();
                        toast(&outcome.message);
                    }
                }
            });
            reader.set_onload(Some(onload.as_ref().unchecked_ref()));
            onload.forget();
            let _ = reader.read_as_text(&file);
        }
    });
    let _ = inp.add_event_listener_with_callback("change", cb.as_ref().unchecked_ref());
    cb.forget();
}

pub fn wire_modals() {
    if let Some(bd) = q("#modal-backdrop") {
        let cb = Closure::<dyn FnMut(Event)>::new(|_: Event| {
            haptic_impact("light");
            close_sheet();
        });
        let _ = bd.add_event_listener_with_callback("click", cb.as_ref().unchecked_ref());
        cb.forget();
    }
    if let Some(close_btn) = q("#bottom-sheet-close") {
        let cb = Closure::<dyn FnMut(Event)>::new(|_: Event| {
            haptic_impact("light");
            close_sheet();
        });
        let _ = close_btn.add_event_listener_with_callback("click", cb.as_ref().unchecked_ref());
        cb.forget();
    }

    if let Some(body) = q("#bottom-sheet-body") {
        let click_cb = Closure::<dyn FnMut(Event)>::new(|event: Event| {
            let Some(target) = event.target().and_then(|t| t.dyn_into::<Element>().ok()) else {
                return;
            };
            let Some(btn) = target.closest("button").ok().flatten() else {
                return;
            };

            // Generic pill-strip selection (replaces native <select>)
            if let (Some(target_id), Some(val)) = (
                btn.get_attribute("data-pill-target"),
                btn.get_attribute("data-pill-val"),
            ) {
                haptic_selection();
                if let Some(inp) =
                    q(&format!("#{target_id}")).and_then(|e| e.dyn_into::<HtmlInputElement>().ok())
                {
                    inp.set_value(&val);
                }
                if let Some(strip) = btn.parent_element() {
                    if let Ok(list) = strip.query_selector_all(".pill-chip") {
                        for i in 0..list.length() {
                            if let Some(node) = list.item(i).and_then(|n| n.dyn_into::<Element>().ok())
                            {
                                let _ = node.class_list().remove_1("is-active");
                            }
                        }
                    }
                }
                let _ = btn.class_list().add_1("is-active");
                if target_id == "qr-pay-upi-app" || target_id == "autotrack-upi-app" {
                    store::mutate_state(|s| s.set_preferred_upi_app(&val));
                }
                return;
            }

            if let Some(att_id) = btn.get_attribute("data-confirm-attempt") {
                haptic_impact("medium");
                let logged = store::mutate_state(|s| s.confirm_payment_attempt(&att_id));
                sync_all_views();
                refresh_activity_filter();
                close_sheet();
                if let Some(t) = logged {
                    toast(&format!("Logged {} to {}.", format_inr(t.amount_paise), t.title));
                } else {
                    toast("Payment already settled.");
                }
                return;
            }

            if let Some(att_id) = btn.get_attribute("data-cancel-attempt") {
                haptic_impact("light");
                store::mutate_state(|s| {
                    s.cancel_payment_attempt(&att_id);
                });
                close_sheet();
                toast("Payment cancelled · no balance change.");
                return;
            }

            if let Some(vpa) = btn.get_attribute("data-copy-vpa") {
                haptic_impact("light");
                store::copy_text_to_clipboard(&vpa);
                toast(&format!("Copied {vpa} to clipboard."));
                return;
            }

            if let Some(tab) = btn.get_attribute("data-ingest-tab") {
                haptic_selection();
                open_ingest_sheet(&tab);
                return;
            }

            if let Some(txn_id) = btn.get_attribute("data-open-txn") {
                haptic_selection();
                open_txn_detail_sheet(&txn_id);
                return;
            }

            if let Some(txn_id) = btn.get_attribute("data-resolve-inbox") {
                haptic_impact("medium");
                let title = val_input(&format!("#inbox-name-{txn_id}"));
                let chip_str = val_input(&format!("#inbox-cat-{txn_id}"));
                let tag_input = val_input(&format!("#inbox-tag-{txn_id}"));
                let remember_all = checkbox_checked(&format!("#inbox-remember-{txn_id}"));
                let final_title = title.trim().to_string();
                if final_title.is_empty() {
                    toast("Enter who this vendor or person is first.");
                    return;
                }
                let current_kind = store::with_state(|s| {
                    s.transactions
                        .iter()
                        .find(|t| t.id == txn_id)
                        .map(|t| t.txn_kind)
                        .unwrap_or(TxnKind::Expense)
                });
                let (cat, kind) = vendor_chip_to_cat_kind(&chip_str, current_kind);
                let effective_tag = if !tag_input.trim().is_empty() {
                    Some(tag_input.trim().to_string())
                } else if !chip_str.trim().is_empty() {
                    Some(chip_str.trim().to_string())
                } else {
                    None
                };
                let updated = store::mutate_state(|s| {
                    s.resolve_vendor_with_options(
                        &txn_id,
                        &final_title,
                        cat,
                        kind,
                        effective_tag.as_deref(),
                        false,
                        remember_all,
                    )
                });
                sync_all_views();
                refresh_activity_filter();
                open_inbox_sheet();
                toast(&format!("Saved '{final_title}' ({updated} updated)."));
                return;
            }

            if let Some(txn_id) = btn.get_attribute("data-save-detail") {
                haptic_impact("light");
                let title = val_input("#detail-title-input");
                let chip_str = val_input("#detail-cat-value");
                let tag_input = val_input("#detail-tag-input");
                let remember_all = checkbox_checked("#detail-remember-toggle");
                let current_kind = store::with_state(|s| {
                    s.transactions
                        .iter()
                        .find(|t| t.id == txn_id)
                        .map(|t| t.txn_kind)
                        .unwrap_or(TxnKind::Expense)
                });
                let (cat, kind) = vendor_chip_to_cat_kind(&chip_str, current_kind);
                let effective_tag = if !tag_input.trim().is_empty() {
                    Some(tag_input.trim().to_string())
                } else if !chip_str.trim().is_empty() {
                    Some(chip_str.trim().to_string())
                } else {
                    None
                };
                let updated = store::mutate_state(|s| {
                    s.resolve_vendor_with_options(
                        &txn_id,
                        &title,
                        cat,
                        kind,
                        effective_tag.as_deref(),
                        false,
                        remember_all,
                    )
                });
                sync_all_views();
                refresh_activity_filter();
                close_sheet();
                toast(&format!("Updated transaction ({updated} matched)."));
                return;
            }

            if let Some(txn_id) = btn.get_attribute("data-dismiss-flag") {
                haptic_impact("light");
                store::mutate_state(|s| s.dismiss_duplicate_flag(&txn_id));
                sync_all_views();
                refresh_activity_filter();
                close_sheet();
                toast("Flag cleared.");
                return;
            }

            if let Some(act) = btn.get_attribute("data-sheet-action") {
                match act.as_str() {
                    "cancel-send" => {
                        haptic_impact("light");
                        close_sheet();
                    }
                    "confirm-send-pay" => {
                        haptic_impact("medium");
                        let draft_opt = PENDING_SEND_DRAFT.with(|c| c.borrow_mut().take());
                        if let Some(d) = draft_opt {
                            let parsed_raw = d.raw_qr.as_deref().and_then(parse_upi_qr);
                            let uri = resolve_upi_launch_uri(
                                parsed_raw.as_ref(),
                                &d.payee_vpa,
                                &d.payee_name,
                                d.amount_paise,
                                &d.note,
                            );
                            start_upi_payment_flow(
                                d.raw_qr,
                                d.payee_vpa,
                                d.payee_name,
                                d.amount_paise,
                                d.category,
                                d.note,
                                d.is_verified_merchant,
                                uri,
                            );
                        } else {
                            toast("Transfer details missing — please retry.");
                            open_send_money_sheet();
                        }
                    }
                    "open-app-info" => {
                        haptic_impact("light");
                        store::invoke_open_app_info_settings();
                    }
                    "open-notif-settings" => {
                        haptic_impact("light");
                        store::invoke_open_notification_settings();
                    }
                    "request-battery-opt" => {
                        haptic_impact("light");
                        store::invoke_request_battery_optimization();
                    }
                    "open-autostart-settings" => {
                        haptic_impact("light");
                        store::invoke_open_autostart_settings();
                    }
                    "sync-bank-sms" => {
                        haptic_impact("light");
                        store::invoke_sync_bank_sms(30, |res| match res {
                            Ok((true, _, scanned, added, patched)) => {
                                sync_all_views();
                                refresh_activity_filter();
                                close_sheet();
                                toast(&format!(
                                    "Scanned {scanned} SMS: {added} imported, {patched} matched."
                                ));
                            }
                            Ok((false, true, _, _, _)) => {
                                toast("Allow SMS permission in Android prompt, then tap Sync Bank SMS again.");
                            }
                            Ok((false, false, _, _, _)) => {
                                toast("Enable SMS permission in App Settings to sync Bank SMS.");
                            }
                            Err(err) => toast(&err),
                        });
                    }
                    "open-scan-from-autotrack" => {
                        haptic_impact("light");
                        open_scan_pay_sheet();
                    }
                    "drain-native-alerts" => {
                        haptic_impact("light");
                        store::drain_and_ingest_native_alerts(|added, patched| {
                            sync_all_views();
                            refresh_activity_filter();
                            open_autotrack_sheet();
                            toast(&format!("Synced alerts: {added} new, {patched} matched."));
                        });
                    }
                    "approve-hitl" => {
                        haptic_impact("medium");
                        if let Some(appr) = store::take_pending_approval() {
                            let msg = store::mutate_state(|s| apply_approval(s, &appr));
                            sync_all_views();
                            refresh_activity_filter();
                            close_sheet();
                            toast(&msg);
                        } else {
                            close_sheet();
                        }
                    }
                    "reject-hitl" => {
                        haptic_impact("light");
                        if let Some(appr) = store::take_pending_approval() {
                            let msg = reject_approval(&appr);
                            close_sheet();
                            toast(&msg);
                        } else {
                            close_sheet();
                        }
                    }
                    _ => {}
                }
            }
        });
        let _ = body.add_event_listener_with_callback("click", click_cb.as_ref().unchecked_ref());
        click_cb.forget();

        let submit_cb = Closure::<dyn FnMut(Event)>::new(|event: Event| {
            event.prevent_default();
            let Some(form) = event.target().and_then(|t| t.dyn_into::<Element>().ok()) else {
                return;
            };
            let id = form.id();
            match id.as_str() {
                "qr-paste-form" => {
                    haptic_impact("light");
                    let raw = val_input("#qr-raw-input");
                    if let Some(qr) = parse_upi_qr(&raw) {
                        open_qr_review_sheet(qr);
                    } else {
                        toast("Enter a valid upi://pay QR link.");
                    }
                }
                "qr-pay-form" => {
                    haptic_impact("medium");
                    let amt_raw = val_input("#qr-pay-amount");
                    let Some(amt_paise) = parse_indian_amount_to_paise(&amt_raw) else {
                        toast("Enter a valid rupee amount.");
                        return;
                    };
                    let cat = Category::from_lossy(&val_input("#qr-pay-cat"));
                    let note = val_input("#qr-pay-note");
                    let qr_opt = ACTIVE_QR.with(|c| c.borrow().clone());
                    let Some(qr) = qr_opt else {
                        toast("QR session expired.");
                        close_sheet();
                        return;
                    };
                    let uri = resolve_upi_launch_uri(
                        Some(&qr),
                        &qr.payee_vpa,
                        &qr.payee_name,
                        amt_paise,
                        &note,
                    );
                    start_upi_payment_flow(
                        Some(qr.raw_payload),
                        qr.payee_vpa,
                        qr.payee_name,
                        amt_paise,
                        cat,
                        note,
                        qr.is_verified_merchant,
                        uri,
                    );
                }
                "send-money-form" => {
                    haptic_impact("light");
                    let raw_vpa = val_input("#send-vpa");
                    let parsed_qr = parse_upi_qr(&raw_vpa);
                    let (vpa, name_from_qr) = if let Some(ref qr) = parsed_qr {
                        (qr.payee_vpa.clone(), Some(qr.payee_name.clone()))
                    } else {
                        (raw_vpa.trim().to_string(), None)
                    };
                    if vpa.is_empty() || !vpa.contains('@') {
                        toast("Enter a valid UPI ID (e.g. name@okicici).");
                        return;
                    }
                    let name_inp = val_input("#send-name");
                    let name = if !name_inp.trim().is_empty() {
                        name_inp.trim().to_string()
                    } else {
                        name_from_qr.unwrap_or_else(|| vpa.clone())
                    };
                    let Some(amt_paise) = parse_indian_amount_to_paise(&val_input("#send-amount"))
                    else {
                        toast("Enter a valid rupee amount.");
                        return;
                    };
                    let cat = Category::from_lossy(&val_input("#send-cat"));
                    let note = val_input("#send-note");
                    let impact = category_impact_line(cat, amt_paise);

                    open_send_confirm_sheet(SendDraft {
                        payee_vpa: vpa,
                        payee_name: name,
                        amount_paise: amt_paise,
                        category: cat,
                        note,
                        raw_qr: parsed_qr.as_ref().map(|q| q.raw_payload.clone()),
                        is_verified_merchant: parsed_qr
                            .as_ref()
                            .map(|q| q.is_verified_merchant)
                            .unwrap_or(false),
                        budget_impact: impact,
                    });
                }
                "manual-txn-form" => {
                    haptic_impact("light");
                    let title = val_input("#manual-title");
                    let amt_raw = val_input("#manual-amount");
                    let Some(amt_paise) = parse_indian_amount_to_paise(&amt_raw) else {
                        toast("Enter a valid rupee amount.");
                        return;
                    };
                    let kind = match val_input("#manual-kind").as_str() {
                        "INCOME" => TxnKind::Income,
                        "INVESTMENT" => TxnKind::Investment,
                        "SELF_TRANSFER" => TxnKind::SelfTransfer,
                        _ => TxnKind::Expense,
                    };
                    let cat = match kind {
                        TxnKind::Income => Category::Salary,
                        TxnKind::Investment => Category::Investment,
                        TxnKind::SelfTransfer => Category::Transfer,
                        TxnKind::Expense => Category::from_lossy(&val_input("#manual-category")),
                    };
                    let autopay = val_input("#manual-autopay") == "1";
                    let added = store::mutate_state(|s| {
                        s.add_manual_transaction(&title, amt_paise, cat, kind, autopay)
                    });
                    sync_all_views();
                    refresh_activity_filter();
                    if added.is_some() {
                        close_sheet();
                        toast(&format!("Saved {} ({}).", title.trim(), format_inr(amt_paise)));
                    } else {
                        toast("Enter a merchant name first.");
                    }
                }
                _ => {}
            }
        });
        let _ = body.add_event_listener_with_callback("submit", submit_cb.as_ref().unchecked_ref());
        submit_cb.forget();
    }
}
