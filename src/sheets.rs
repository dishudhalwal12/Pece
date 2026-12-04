use std::cell::RefCell;

use pece_core::agents::{apply_approval, reject_approval};
use pece_core::parser::{
    infer_category_and_brand, parse_indian_amount_to_paise, parse_upi_qr, resolve_upi_launch_uri,
    ParsedUpiQr,
};
use pece_core::types::{
    format_inr, format_inr_signed, Category, PaymentAttempt, PendingApproval, ReminderStatus,
    TxnKind, TxnSource,
};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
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
    store::invoke_native_scan_qr(|raw_opt, cancelled, _reason| {
        if cancelled {
            return;
        }
        if let Some(raw) = raw_opt {
            if let Some(qr) = parse_upi_qr(&raw) {
                open_qr_review_sheet(qr);
                return;
            }
            toast("That QR code is not a valid UPI payment code.");
        }
        open_scan_viewfinder_sheet();
    });
}

pub fn open_scan_viewfinder_sheet() {
    let presets = [
        (
            "Blue Tokai Coffee",
            "bluetokai@okicici · Verified Merchant QR",
            "₹280.00",
            "upi://pay?pa=bluetokai@okicici&pn=Blue%20Tokai%20Coffee&am=280.00&cu=INR&mc=5814&tr=BT20261204&orgid=159002&sign=MEUCIQD9signed",
        ),
        (
            "Swiggy",
            "swiggy@axisbank · Verified Merchant QR",
            "₹485.00",
            "upi://pay?pa=swiggy@axisbank&pn=Swiggy&am=485.00&cu=INR&mc=5812&tr=SWG99821&orgid=159001&sign=MEUCIQSwiggySigned",
        ),
        (
            "Rahul Sharma",
            "rahul.sharma@okaxis · Personal UPI QR",
            "Enter ₹",
            "upi://pay?pa=rahul.sharma@okaxis&pn=Rahul%20Sharma&cu=INR",
        ),
    ];

    let mut preset_html = String::new();
    for (name, meta, amt, uri) in presets {
        preset_html.push_str(&format!(
            r#"
            <button class="qr-preset-card pressable" type="button" data-demo-qr="{}">
              <div>
                <p class="qr-preset-title">{name}</p>
                <p class="qr-preset-sub">{meta}</p>
              </div>
              <span class="qr-preset-amt">{amt}</span>
            </button>
            "#,
            escape_html(uri)
        ));
    }

    let html = format!(
        r#"
        <div class="qr-viewfinder" aria-hidden="true">
          <div class="qr-reticle"><span class="qr-scan-beam"></span></div>
          <p class="qr-viewfinder-caption">Ready for UPI QR · Instant merchant verification</p>
        </div>
        <span class="sheet-label">Demo UPI QR Codes</span>
        <div class="qr-preset-list">{preset_html}</div>
        <form class="sheet-form" id="qr-paste-form">
          <label class="sheet-label">Or paste upi://pay link
            <input class="sheet-input" id="qr-raw-input" type="text" placeholder="upi://pay?pa=merchant@okicici&pn=Merchant&am=250.00">
          </label>
          <button class="sheet-btn-primary pressable" type="submit">Continue</button>
        </form>
        "#
    );
    show_sheet(
        "Scan & Pay",
        "Point camera at any PhonePe, GPay or BharatPe QR",
        &html,
    );
}

pub fn open_qr_review_sheet(qr: ParsedUpiQr) {
    let (inferred_cat, _, _) = infer_category_and_brand(
        &qr.payee_name,
        &qr.payee_name,
        &qr.payee_vpa,
        TxnKind::Expense,
    );
    let default_cat = match inferred_cat {
        Category::Food | Category::Travel | Category::Shopping | Category::Entertainment | Category::Bills => {
            inferred_cat.as_str()
        }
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
            ("Entertainment", "Entertainment"),
            ("Other", "Other"),
        ],
        default_cat,
        true,
    );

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
        <form class="sheet-form" id="qr-pay-form">
          {amount_block}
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
    let quick_payees = [
        ("Blue Tokai", "bluetokai@okicici", "Food"),
        ("Clave Vance", "clave@okaxis", "Transfer"),
        ("Jamie", "jamie@okhdfcbank", "Transfer"),
    ];
    let mut chips = String::new();
    for (name, vpa, cat) in quick_payees {
        chips.push_str(&format!(
            r#"<button class="sheet-sample-chip pressable" type="button" data-quick-payee="{}" data-quick-vpa="{}" data-quick-cat="{}">{}</button>"#,
            escape_html(name),
            escape_html(vpa),
            escape_html(cat),
            escape_html(name)
        ));
    }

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
        <div class="sheet-sample-row">{chips}</div>
        <form class="sheet-form" id="send-money-form">
          <div class="hero-amount-wrap">
            <div class="hero-amount-row">
              <span class="hero-amount-currency">₹</span>
              <input class="hero-amount-input" id="send-amount" type="text" inputmode="decimal" value="250.00" placeholder="0.00" required>
            </div>
            <span class="hero-amount-caption">Transfer amount</span>
          </div>
          <label class="sheet-label">Recipient UPI ID
            <input class="sheet-input" id="send-vpa" type="text" value="bluetokai@okicici" placeholder="name@okicici or phone@upi" required>
          </label>
          <label class="sheet-label">Name
            <input class="sheet-input" id="send-name" type="text" value="Blue Tokai" placeholder="Recipient name" required>
          </label>
          <div class="sheet-label">Category{cat_pills}</div>
          <label class="sheet-label">Note
            <input class="sheet-input" id="send-note" type="text" placeholder="Optional note">
          </label>
          <button class="sheet-btn-primary pressable" type="submit">Continue</button>
        </form>
        "#
    );
    show_sheet("Send Money", "Pay by UPI ID or contact", &html);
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
          <span class="hero-amount-caption">Log if completed in your UPI app — bank alert attaches Ref later</span>
        </div>
        <div class="sheet-row">
          <button class="sheet-btn-ghost pressable" type="button" data-cancel-attempt="{id_esc}">Not Paid</button>
          <button class="sheet-btn-primary pressable" type="button" data-confirm-attempt="{id_esc}">Log Payment</button>
        </div>
        "#,
        escape_html(amt_str.trim_start_matches('₹'))
    );
    show_sheet(
        &format!("Paid {amt_str} to {}?", name_esc),
        "One confirmation prevents duplicate entries",
        &html,
    );
}

fn open_waiting_upi_return_sheet(att: &PaymentAttempt) {
    let id_esc = escape_html(&att.id);
    let name_esc = escape_html(&att.payee_name);
    let vpa_esc = escape_html(&att.payee_vpa);
    let amt_str = format_inr(att.amount_paise);
    let amt_plain = format!("{:.2}", att.amount_paise as f64 / 100.0);

    let sim_sms = serde_json::json!({
        "rawText": format!("HDFC Bank: Rs.{amt_plain} debited to {} via UPI Ref 519876543210", att.payee_vpa),
        "sourceApp": "HDFC SMS",
    })
    .to_string();

    let html = format!(
        r#"
        <div class="approval-card">
          <span class="status-pill"><span class="status-dot is-active"></span>Payment session created</span>
          <div class="approval-kv"><span>Payee</span><span>{name_esc} ({vpa_esc})</span></div>
          <div class="approval-kv"><span>Amount</span><span>{amt_str}</span></div>
          <div class="approval-kv"><span>Auto-Track</span><span>Matches bank Ref within 10 min</span></div>
        </div>
        <div class="sheet-row">
          <button class="sheet-btn-ghost pressable" type="button" data-cancel-attempt="{id_esc}">Not Paid</button>
          <button class="sheet-btn-primary pressable" type="button" data-confirm-attempt="{id_esc}">Log Payment</button>
        </div>
        <button class="sheet-btn-ghost pressable" type="button" data-simulate-live-alert="{}">Simulate Bank SMS Arrival</button>
        "#,
        escape_html(&sim_sms)
    );
    show_sheet(
        &format!("Paid {amt_str} to {}?", name_esc),
        "Complete in your UPI app, or verify below",
        &html,
    );
}

/* ─────────────────────────── 3. Add Expense (Manual / CSV / Alert) ─────────────────────────── */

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
          <button class="{}" type="button" data-ingest-tab="csv">Import CSV</button>
          <button class="{}" type="button" data-ingest-tab="paste">Test Alert</button>
        </div>
        "#,
        tab_cls("manual"),
        tab_cls("csv"),
        tab_cls("paste")
    );

    let panel = match active_tab {
        "csv" => r#"
          <div class="sheet-form">
            <label class="sheet-file-card">
              <span class="sheet-item-title">Select Bank or UPI Statement</span>
              <span class="bottom-sheet__subtitle">Supports .csv and .txt exports · 100% on-device</span>
              <input id="csv-file-input" type="file" accept=".csv,.txt">
            </label>
            <button class="sheet-btn-primary pressable" type="button" data-sheet-action="sample-csv">Import Sample Statement</button>
          </div>
        "#
        .to_string(),
        "paste" => r#"
          <form class="sheet-form" id="alert-paste-form">
            <span class="status-pill"><span class="status-dot is-active"></span>OTPs &amp; promos discarded locally</span>
            <div class="sheet-sample-row">
              <button class="sheet-sample-chip pressable" type="button" data-sample-alert="HDFC Bank: Rs.485.00 debited to Swiggy via UPI Ref 988112233445">HDFC Debit SMS</button>
              <button class="sheet-sample-chip pressable" type="button" data-sample-alert="Paid ₹280.00 to Blue Tokai via GPay">GPay Alert</button>
              <button class="sheet-sample-chip pressable" type="button" data-sample-alert="HDFC Bank: 482910 is your OTP to verify card. Do not share.">Blocked OTP</button>
              <button class="sheet-sample-chip pressable" type="button" data-sample-alert="INR 5,000.00 debited to Zerodha ICCL SIP Ref 881122334455">Zerodha SIP</button>
            </div>
            <label class="sheet-label">Paste Bank SMS or UPI Notification
              <textarea class="sheet-textarea" id="alert-paste-input" placeholder="e.g. Paid ₹280.00 to Blue Tokai via GPay"></textarea>
            </label>
            <button class="sheet-btn-primary pressable" type="submit">Process Alert</button>
          </form>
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
    let enabled = info_opt
        .as_ref()
        .map(|i| i.notification_access_enabled)
        .unwrap_or(false);

    let (status_badge, body_copy, primary_action) = if is_android && enabled {
        (
            r#"<span class="status-pill"><span class="status-dot is-active"></span>Auto-Track Active</span>"#,
            "Reading GPay, PhonePe, Paytm & Bank SMS alerts locally. OTPs and offers are ignored.",
            r#"<button class="sheet-btn-primary pressable" type="button" data-sheet-action="drain-native-alerts">Sync Queued Alerts</button>"#,
        )
    } else if is_android {
        (
            r#"<span class="status-pill"><span class="status-dot is-warn"></span>Permission Needed</span>"#,
            "Enable Notification Access once so Pece automatically logs and matches UPI payments offline.",
            r#"<button class="sheet-btn-primary pressable" type="button" data-sheet-action="open-notif-settings">Enable Notification Access</button>"#,
        )
    } else {
        (
            r#"<span class="status-pill"><span class="status-dot is-active"></span>iOS Privacy Mode</span>"#,
            "iOS keeps notifications private across apps. Scan & Pay confirms in 1 tap on return, or test incoming alerts below.",
            r#"<button class="sheet-btn-primary pressable" type="button" data-sheet-action="open-scan-from-autotrack">Scan &amp; Pay QR</button>"#,
        )
    };

    let sample_gpay = r#"{"rawText":"Paid ₹280.00 to Blue Tokai via GPay","sourceApp":"GPay"}"#;
    let sample_hdfc = r#"{"rawText":"HDFC Bank: Rs.280.00 debited to bluetokai@okicici Ref 512345678901","sourceApp":"HDFC SMS"}"#;
    let sample_otp = r#"HDFC Bank: 482910 is your OTP to verify card. Do not share."#;

    let html = format!(
        r#"
        <div class="approval-card">
          {status_badge}
          <p class="bottom-sheet__subtitle">{body_copy}</p>
          <div class="approval-kv"><span>Bank logins required</span><span>None (0)</span></div>
          <div class="approval-kv"><span>OTP &amp; promo filter</span><span>On-device pre-check</span></div>
          <div class="approval-kv"><span>Cross-source merge</span><span>GPay + Bank SMS Ref</span></div>
        </div>
        {primary_action}
        <span class="sheet-label">Test Incoming Alerts</span>
        <div class="qr-preset-list">
          <button class="qr-preset-card pressable" type="button" data-simulate-live-alert="{}">
            <div><p class="qr-preset-title">GPay Notification</p><p class="qr-preset-sub">Paid ₹280.00 to Blue Tokai</p></div>
            <span class="qr-preset-amt">Run</span>
          </button>
          <button class="qr-preset-card pressable" type="button" data-simulate-live-alert="{}">
            <div><p class="qr-preset-title">HDFC Bank SMS</p><p class="qr-preset-sub">Attaches Ref 512345678901 without duplicating</p></div>
            <span class="qr-preset-amt">Run</span>
          </button>
          <button class="qr-preset-card pressable" type="button" data-simulate-live-alert="{}">
            <div><p class="qr-preset-title">Bank OTP SMS</p><p class="qr-preset-sub">Discarded immediately before storage</p></div>
            <span class="qr-preset-amt">Block</span>
          </button>
        </div>
        "#,
        escape_html(sample_gpay),
        escape_html(sample_hdfc),
        escape_html(sample_otp)
    );
    show_sheet(
        "Auto-Track UPI",
        "Zero bank credentials · Matches GPay & Bank SMS",
        &html,
    );
}

/* ─────────────────────────── 5. Inbox, Alerts, Detail, Approval ─────────────────────────── */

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
                &[
                    ("Food", "Food"),
                    ("Travel", "Travel"),
                    ("Shopping", "Shopping"),
                    ("Bills", "Bills"),
                    ("Entertainment", "Entertainment"),
                    ("Other", "Other"),
                ],
                "Food",
                true,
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
                  <input class="sheet-input" id="inbox-name-{id}" type="text" placeholder="Merchant name (e.g. Chai Point)" value="">
                  {cat_pills}
                  <button class="sheet-btn-primary pressable" type="button" data-resolve-inbox="{id}">Save &amp; Remember</button>
                </div>
                "#,
                escape_html(&t.notes)
            ));
        }
        out
    });
    show_sheet(
        "Pending Merchants",
        "Name a UPI ID once — future alerts auto-label",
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
            let status = match r.status {
                ReminderStatus::Paid => "Paid",
                ReminderStatus::Verified => "Verified",
                ReminderStatus::Scheduled => "Scheduled",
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

        let cat_pills = render_pill_strip(
            "detail-cat-value",
            &[
                ("Food", "Food"),
                ("Travel", "Travel"),
                ("Shopping", "Shopping"),
                ("Entertainment", "Entertainment"),
                ("Bills", "Bills"),
                ("Other", "Other"),
                ("Salary", "Salary"),
                ("Investment", "Investment"),
                ("Transfer", "Transfer"),
            ],
            t.category.as_str(),
            true,
        );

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
              <label class="sheet-label">Display Name
                <input class="sheet-input" id="detail-title-input" type="text" value="{title}">
              </label>
              <div class="sheet-label">Category{cat_pills}</div>
              <button class="sheet-btn-primary pressable" type="button" data-save-detail="{id}">Save Changes</button>
              {flag_btn}
            </div>
            "#,
            escape_html(&t.occurred_at_ist),
            escape_html(&t.notes)
        ))
    });

    if let Some(html) = html_opt {
        show_sheet("Transaction", "Edit label or category", &html);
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
    let att_for_ui = attempt.clone();
    store::invoke_native_launch_upi(launch_uri, move |launched, _mode| {
        if launched {
            close_sheet();
            toast("Opening UPI app — Pece will confirm when you return.");
        } else {
            open_waiting_upi_return_sheet(&att_for_ui);
        }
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
        let Ok(reader) = FileReader::new() else {
            return;
        };
        let r_clone = reader.clone();
        let onload = Closure::<dyn FnMut(Event)>::new(move |_| {
            if let Ok(res) = r_clone.result() {
                if let Some(txt) = res.as_string() {
                    let outcome = store::mutate_state(|s| s.ingest_csv_text(&txt));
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
                if let Some(inp) = q(&format!("#{target_id}")).and_then(|e| e.dyn_into::<HtmlInputElement>().ok()) {
                    inp.set_value(&val);
                }
                if let Some(strip) = btn.parent_element() {
                    if let Ok(list) = strip.query_selector_all(".pill-chip") {
                        for i in 0..list.length() {
                            if let Some(node) = list.item(i).and_then(|n| n.dyn_into::<Element>().ok()) {
                                let _ = node.class_list().remove_1("is-active");
                            }
                        }
                    }
                }
                let _ = btn.class_list().add_1("is-active");
                return;
            }

            if let Some(qr_raw) = btn.get_attribute("data-demo-qr") {
                haptic_impact("light");
                if let Some(qr) = parse_upi_qr(&qr_raw) {
                    open_qr_review_sheet(qr);
                } else {
                    toast("Could not read QR code.");
                }
                return;
            }

            if let (Some(name), Some(vpa)) = (
                btn.get_attribute("data-quick-payee"),
                btn.get_attribute("data-quick-vpa"),
            ) {
                haptic_selection();
                if let Some(inp) = q("#send-name").and_then(|e| e.dyn_into::<HtmlInputElement>().ok()) {
                    inp.set_value(&name);
                }
                if let Some(inp) = q("#send-vpa").and_then(|e| e.dyn_into::<HtmlInputElement>().ok()) {
                    inp.set_value(&vpa);
                }
                if let Some(cat) = btn.get_attribute("data-quick-cat") {
                    if let Some(hidden) = q("#send-cat").and_then(|e| e.dyn_into::<HtmlInputElement>().ok()) {
                        hidden.set_value(&cat);
                    }
                    if let Some(pill) = q(&format!(r#"[data-pill-target="send-cat"][data-pill-val="{cat}"]"#)) {
                        if let Some(strip) = pill.parent_element() {
                            if let Ok(list) = strip.query_selector_all(".pill-chip") {
                                for i in 0..list.length() {
                                    if let Some(node) = list.item(i).and_then(|n| n.dyn_into::<Element>().ok()) {
                                        let _ = node.class_list().remove_1("is-active");
                                    }
                                }
                            }
                        }
                        let _ = pill.class_list().add_1("is-active");
                    }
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

            if let Some(raw_alert) = btn.get_attribute("data-simulate-live-alert") {
                haptic_impact("medium");
                let outcome =
                    store::mutate_state(|s| s.ingest_or_patch_alert(&raw_alert, TxnSource::UpiAlert));
                sync_all_views();
                refresh_activity_filter();
                if outcome.patched_existing > 0 {
                    close_sheet();
                }
                toast(&outcome.message);
                return;
            }

            if let Some(tab) = btn.get_attribute("data-ingest-tab") {
                haptic_selection();
                open_ingest_sheet(&tab);
                return;
            }

            if let Some(sample) = btn.get_attribute("data-sample-alert") {
                haptic_selection();
                if let Some(ta) =
                    q("#alert-paste-input").and_then(|e| e.dyn_into::<HtmlTextAreaElement>().ok())
                {
                    ta.set_value(&sample);
                }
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
                let cat_str = val_input(&format!("#inbox-cat-{txn_id}"));
                let final_title = if title.trim().is_empty() {
                    "Local Merchant".into()
                } else {
                    title.trim().to_string()
                };
                let cat = Category::from_lossy(&cat_str);
                let updated = store::mutate_state(|s| {
                    s.resolve_inbox_item(&txn_id, &final_title, cat, TxnKind::Expense, false)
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
                let cat_str = val_input("#detail-cat-value");
                let cat = Category::from_lossy(&cat_str);
                let kind = match cat {
                    Category::Salary => TxnKind::Income,
                    Category::Investment => TxnKind::Investment,
                    Category::Transfer => TxnKind::SelfTransfer,
                    _ => TxnKind::Expense,
                };
                let _ = store::mutate_state(|s| {
                    s.resolve_inbox_item(&txn_id, &title, cat, kind, false)
                });
                sync_all_views();
                refresh_activity_filter();
                close_sheet();
                toast("Updated transaction.");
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
                    "sample-csv" => {
                        haptic_impact("light");
                        let sample_csv = "date,description,vpa,amount,type\n\
                            2026-12-04,Swiggy Instamart,swiggy@axisbank,420.00,DEBIT\n\
                            2026-12-04,Zerodha Mutual Fund SIP,iccl.zerodha@hdfcbank,\"5,000.00\",DEBIT\n\
                            2026-12-04,Your OTP is 771122,,0,DEBIT\n\
                            2026-12-04,,paytmqr992@paytm,185.00,DEBIT";
                        let outcome = store::mutate_state(|s| s.ingest_csv_text(sample_csv));
                        sync_all_views();
                        refresh_activity_filter();
                        close_sheet();
                        toast(&outcome.message);
                    }
                    "cancel-send" => {
                        haptic_impact("light");
                        close_sheet();
                    }
                    "confirm-send-pay" => {
                        haptic_impact("medium");
                        let draft_opt = PENDING_SEND_DRAFT.with(|c| c.borrow_mut().take());
                        if let Some(d) = draft_opt {
                            let uri = resolve_upi_launch_uri(
                                None,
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
                            close_sheet();
                        }
                    }
                    "open-notif-settings" => {
                        haptic_impact("light");
                        store::invoke_open_notification_settings();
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
                    let Some(amt_paise) = parse_indian_amount_to_paise(&val_input("#send-amount")) else {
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
                    store::mutate_state(|s| {
                        s.add_manual_transaction(&title, amt_paise, cat, kind, autopay);
                    });
                    sync_all_views();
                    refresh_activity_filter();
                    close_sheet();
                    toast(&format!("Saved {} ({}).", title.trim(), format_inr(amt_paise)));
                }
                "alert-paste-form" => {
                    haptic_impact("light");
                    let raw = val_input("#alert-paste-input");
                    if raw.trim().is_empty() {
                        toast("Paste an SMS or UPI alert first.");
                        return;
                    }
                    let outcome =
                        store::mutate_state(|s| s.ingest_or_patch_alert(&raw, TxnSource::UpiAlert));
                    sync_all_views();
                    refresh_activity_filter();
                    close_sheet();
                    toast(&outcome.message);
                }
                _ => {}
            }
        });
        let _ = body.add_event_listener_with_callback("submit", submit_cb.as_ref().unchecked_ref());
        submit_cb.forget();
    }
}
