use pece_core::agents::{apply_approval, reject_approval};
use pece_core::parser::parse_indian_amount_to_paise;
use pece_core::types::{
    format_inr, format_inr_signed, ApprovalAction, Category, PendingApproval, ReminderStatus,
    TxnKind, TxnSource,
};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{
    Element, Event, FileReader, HtmlInputElement, HtmlSelectElement, HtmlTextAreaElement,
};

use crate::render::{escape_html, sync_all_views};
use crate::{haptic_impact, haptic_selection, refresh_activity_filter, store, toast};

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
        if let Ok(ta) = el.clone().dyn_into::<HtmlTextAreaElement>() {
            return ta.value();
        }
        if let Ok(sel_el) = el.dyn_into::<HtmlSelectElement>() {
            return sel_el.value();
        }
    }
    String::new()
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
          <button class="{}" type="button" data-ingest-tab="csv">CSV</button>
          <button class="{}" type="button" data-ingest-tab="paste">Alert</button>
          <button class="{}" type="button" data-ingest-tab="burst">Simulate</button>
        </div>
        "#,
        tab_cls("manual"),
        tab_cls("csv"),
        tab_cls("paste"),
        tab_cls("burst")
    );

    let panel = match active_tab {
        "csv" => r#"
          <div class="sheet-form">
            <p class="approval-badge">TransactionProcessingAgent · Batch CSV</p>
            <label class="sheet-label">Select UPI / Bank Statement (.csv or .txt)
              <input class="sheet-input" id="csv-file-input" type="file" accept=".csv,.txt">
            </label>
            <button class="sheet-btn-primary pressable" type="button" data-sheet-action="sample-csv">Load Sample Bank Statement CSV</button>
          </div>
        "#.to_string(),
        "paste" => r#"
          <form class="sheet-form" id="alert-paste-form">
            <p class="approval-badge">Privacy OTP Guard runs BEFORE parsing</p>
            <div class="sheet-sample-row">
              <button class="sheet-sample-chip pressable" type="button" data-sample-alert="HDFC Bank: 482910 is your OTP to verify card. Do not share this code.">Sample OTP</button>
              <button class="sheet-sample-chip pressable" type="button" data-sample-alert="Paid Rs.485.00 to Swiggy via PhonePe Ref 988112233445">Sample Swiggy</button>
              <button class="sheet-sample-chip pressable" type="button" data-sample-alert="INR 5,000.00 debited to Zerodha ICCL SIP Ref 881122334455">Sample SIP</button>
            </div>
            <label class="sheet-label">Paste PhonePe / GPay / Bank SMS Alert
              <textarea class="sheet-textarea" id="alert-paste-input" placeholder="e.g. Paid Rs.485.00 to Swiggy via PhonePe Ref 988112233445"></textarea>
            </label>
            <button class="sheet-btn-primary pressable" type="submit">Run Noise Guard &amp; Parse Alert</button>
          </form>
        "#.to_string(),
        "burst" => r#"
          <div class="sheet-form">
            <div class="approval-card">
              <span class="approval-badge">Stage Demo Trigger</span>
              <div class="approval-kv"><span>1. Privacy Guard</span><span>Blocks OTP SMS pre-storage</span></div>
              <div class="approval-kv"><span>2. Duplicate Guard</span><span>Flags double Swiggy ₹485</span></div>
              <div class="approval-kv"><span>3. Receipt Inbox</span><span>Routes paytmqr992@paytm ₹320</span></div>
              <div class="approval-kv"><span>4. Auto-SIP Split</span><span>Isolates Zerodha ₹5,000 SIP</span></div>
              <div class="approval-kv"><span>5. FIFO Outbox</span><span>Queues 1 failed sync for retry</span></div>
            </div>
            <button class="sheet-btn-crimson pressable" type="button" data-sheet-action="run-chaos-burst">Simulate UPI Chaos Burst</button>
          </div>
        "#.to_string(),
        _ => r#"
          <form class="sheet-form" id="manual-txn-form">
            <label class="sheet-label">Merchant or Description
              <input class="sheet-input" id="manual-title" type="text" placeholder="Blue Tokai Coffee" required>
            </label>
            <div class="sheet-row">
              <label class="sheet-label">Amount (₹)
                <input class="sheet-input" id="manual-amount" type="text" inputmode="decimal" placeholder="320.00" required>
              </label>
              <label class="sheet-label">Kind
                <select class="sheet-select" id="manual-kind">
                  <option value="EXPENSE">Expense</option>
                  <option value="INCOME">Income</option>
                  <option value="INVESTMENT">SIP / Investment</option>
                  <option value="SELF_TRANSFER">Self Transfer</option>
                </select>
              </label>
            </div>
            <div class="sheet-row">
              <label class="sheet-label">Category
                <select class="sheet-select" id="manual-category">
                  <option value="Food">Food</option>
                  <option value="Travel">Travel</option>
                  <option value="Shopping">Shopping</option>
                  <option value="Entertainment">Entertainment</option>
                  <option value="Bills">Bills</option>
                  <option value="Other">Other</option>
                  <option value="Salary">Salary</option>
                </select>
              </label>
              <label class="sheet-label">Billing Type
                <select class="sheet-select" id="manual-autopay">
                  <option value="0">One-time</option>
                  <option value="1">Autopay / Subscription</option>
                </select>
              </label>
            </div>
            <button class="sheet-btn-primary pressable" type="submit">Add to SQLite Ledger</button>
          </form>
        "#.to_string(),
    };

    show_sheet(
        "Add or Ingest Activity",
        "Zero bank logins · Local SQLite + Noise Guard",
        &format!("{tabs}{panel}"),
    );
    wire_csv_file_input();
}

pub fn open_upi_pay_sheet() {
    let html = r#"
      <form class="sheet-form" id="upi-pay-form">
        <span class="approval-badge">Protected by Mandatory HITL Approval</span>
        <label class="sheet-label">Payee VPA or upi://pay URI
          <input class="sheet-input" id="upi-vpa" type="text" value="bluetokai@okicici" placeholder="merchant@okicici or upi://pay?pa=..." required>
        </label>
        <div class="sheet-row">
          <label class="sheet-label">Merchant Name
            <input class="sheet-input" id="upi-merchant" type="text" value="Blue Tokai" placeholder="Merchant" required>
          </label>
          <label class="sheet-label">Amount (₹)
            <input class="sheet-input" id="upi-amount" type="text" inputmode="decimal" value="280.00" required>
          </label>
        </div>
        <div class="sheet-row">
          <label class="sheet-label">Category
            <select class="sheet-select" id="upi-category">
              <option value="Food">Food</option>
              <option value="Travel">Travel</option>
              <option value="Shopping">Shopping</option>
              <option value="Entertainment">Entertainment</option>
              <option value="Bills">Bills</option>
              <option value="Other">Other</option>
            </select>
          </label>
          <label class="sheet-label">Note
            <input class="sheet-input" id="upi-note" type="text" placeholder="Pour over coffee">
          </label>
        </div>
        <button class="sheet-btn-primary pressable" type="submit">Review Payment &amp; Check Budget</button>
      </form>
    "#;
    show_sheet(
        "Simulated UPI Pay",
        "Checks budget guardrail before approval gate",
        html,
    );
}

pub fn open_inbox_sheet() {
    let html = store::with_state(|state| {
        let items = state.needs_review_items();
        if items.is_empty() {
            return r#"<div class="approval-card"><p class="sheet-item-title">Receipt Inbox is clear</p><p class="bottom-sheet__subtitle">All UPI alerts and VPAs have been matched by VPA Auto-Memory.</p></div>"#.to_string();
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
                  <div class="sheet-row">
                    <input class="sheet-input" id="inbox-name-{id}" type="text" placeholder="Name (e.g. Chai Point)" value="">
                    <select class="sheet-select" id="inbox-cat-{id}">
                      <option value="Food">Food</option>
                      <option value="Travel">Travel</option>
                      <option value="Shopping">Shopping</option>
                      <option value="Bills">Bills</option>
                      <option value="Entertainment">Entertainment</option>
                      <option value="Other">Other</option>
                    </select>
                  </div>
                  <button class="sheet-btn-primary pressable" type="button" data-resolve-inbox="{id}">Save &amp; Remember VPA</button>
                </div>
                "#,
                escape_html(&t.notes)
            ));
        }
        out
    });
    show_sheet(
        "Receipt Inbox & VPA Memory",
        "Name an unknown VPA once — Pece auto-tags future alerts",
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
                r#"<div class="sheet-item-card"><div class="sheet-item-top"><span class="approval-badge">Budget {:.0}% Alert</span><span class="sheet-item-amt">{} / {}</span></div><p class="sheet-item-title">{} category approaching limit</p></div>"#,
                w.pct,
                format_inr(w.spent_paise),
                format_inr(w.limit_paise),
                w.category.as_str()
            ));
        }

        for f in &flagged {
            let tag = if f.is_duplicate_flag {
                "Duplicate Debit Flag"
            } else {
                "Unusual Spend Spike"
            };
            out.push_str(&format!(
                r#"<div class="sheet-item-card"><div class="sheet-item-top"><span class="approval-badge">{tag}</span><span class="sheet-item-amt">{}</span></div><p class="sheet-item-title">{}</p><p class="bottom-sheet__subtitle">{}</p><button class="sheet-btn-ghost pressable" type="button" data-open-txn="{}">Inspect Transaction</button></div>"#,
                format_inr(f.amount_paise),
                escape_html(&f.title),
                escape_html(&f.notes),
                escape_html(&f.id)
            ));
        }

        out.push_str(r#"<p class="bottom-sheet__subtitle" style="margin-top:4px;">Upcoming Verified Bills</p>"#);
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
        "Alerts & Bill Reminders",
        "Live budget thresholds, duplicates & due dates",
        &html,
    );
}

pub fn open_txn_detail_sheet(txn_id: &str) {
    let html_opt = store::with_state(|state| {
        let t = state.transactions.iter().find(|t| t.id == txn_id)?;
        let id = escape_html(&t.id);
        let title = escape_html(&t.title);
        let vpa = if t.vpa.is_empty() {
            "Manual / Direct".into()
        } else {
            escape_html(&t.vpa)
        };
        let amt = format_inr_signed(t.amount_paise, t.txn_kind);
        let kind = t.txn_kind.as_str();
        let cat_opts = ["Food", "Travel", "Shopping", "Entertainment", "Bills", "Other", "Salary", "Investment", "Transfer"]
            .iter()
            .map(|c| {
                let sel = if *c == t.category.as_str() { " selected" } else { "" };
                format!(r#"<option value="{c}"{sel}>{c}</option>"#)
            })
            .collect::<String>();

        let flag_btn = if t.is_duplicate_flag || t.is_anomaly_flag {
            format!(r#"<button class="sheet-btn-crimson pressable" type="button" data-dismiss-flag="{id}">Clear Duplicate / Anomaly Flag</button>"#)
        } else {
            String::new()
        };

        Some(format!(
            r#"
            <div class="approval-card">
              <div class="approval-kv"><span>Amount</span><span>{amt}</span></div>
              <div class="approval-kv"><span>VPA / Rail</span><span>{vpa}</span></div>
              <div class="approval-kv"><span>Type</span><span>{kind}</span></div>
              <div class="approval-kv"><span>Time (IST)</span><span>{}</span></div>
              <div class="approval-kv"><span>Notes</span><span>{}</span></div>
            </div>
            <div class="sheet-form">
              <label class="sheet-label">Display Name (saved to VPA Auto-Memory)
                <input class="sheet-input" id="detail-title-input" type="text" value="{title}">
              </label>
              <label class="sheet-label">Category
                <select class="sheet-select" id="detail-cat-select">{cat_opts}</select>
              </label>
              <button class="sheet-btn-primary pressable" type="button" data-save-detail="{id}">Save &amp; Update VPA Rule</button>
              {flag_btn}
            </div>
            "#,
            escape_html(&t.occurred_at_ist),
            escape_html(&t.notes)
        ))
    });

    if let Some(html) = html_opt {
        show_sheet("Transaction Details", "Edit category or learn VPA rule", &html);
    }
}

pub fn open_approval_sheet(approval: PendingApproval) {
    let title = escape_html(&approval.action_title);
    let amt = escape_html(&approval.amount_or_limit_label);
    let impact = escape_html(&approval.budget_impact);
    let agent = escape_html(&approval.verified_by_agent);
    let summary = escape_html(&approval.summary);

    store::set_pending_approval(Some(approval));

    let html = format!(
        r#"
        <div class="approval-card">
          <span class="approval-badge">Mandatory Human-in-the-Loop Gate</span>
          <div class="approval-kv"><span>Action</span><span>{title}</span></div>
          <div class="approval-kv"><span>Amount / Limit</span><span>{amt}</span></div>
          <div class="approval-kv"><span>Budget Impact</span><span>{impact}</span></div>
          <div class="approval-kv"><span>Verified by Agent</span><span>{agent}</span></div>
        </div>
        <p class="bottom-sheet__subtitle">{summary}</p>
        <div class="sheet-row">
          <button class="sheet-btn-ghost pressable" type="button" data-sheet-action="reject-hitl">Reject</button>
          <button class="sheet-btn-crimson pressable" type="button" data-sheet-action="approve-hitl">Approve</button>
        </div>
        "#
    );
    show_sheet("Approval Required", "Zero autonomous writes · Confirm explicitly", &html);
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

            if let Some(tab) = btn.get_attribute("data-ingest-tab") {
                haptic_selection();
                open_ingest_sheet(&tab);
                return;
            }
            if let Some(sample) = btn.get_attribute("data-sample-alert") {
                haptic_selection();
                if let Some(ta) = q("#alert-paste-input").and_then(|e| e.dyn_into::<HtmlTextAreaElement>().ok()) {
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
                toast(&format!("Learned VPA -> '{final_title}' ({updated} updated)."));
                return;
            }
            if let Some(txn_id) = btn.get_attribute("data-save-detail") {
                haptic_impact("light");
                let title = val_input("#detail-title-input");
                let cat_str = val_input("#detail-cat-select");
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
                toast("Updated transaction & VPA Auto-Memory.");
                return;
            }
            if let Some(txn_id) = btn.get_attribute("data-dismiss-flag") {
                haptic_impact("light");
                store::mutate_state(|s| s.dismiss_duplicate_flag(&txn_id));
                sync_all_views();
                refresh_activity_filter();
                close_sheet();
                toast("Duplicate / anomaly flag cleared.");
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
                    "run-chaos-burst" => {
                        haptic_impact("medium");
                        let outcome = store::mutate_state(|s| s.simulate_upi_chaos_burst());
                        sync_all_views();
                        refresh_activity_filter();
                        close_sheet();
                        toast(&outcome.message);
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
                    toast(&format!("Added {} ({}).", title.trim(), format_inr(amt_paise)));
                }
                "alert-paste-form" => {
                    haptic_impact("light");
                    let raw = val_input("#alert-paste-input");
                    if raw.trim().is_empty() {
                        toast("Paste an SMS or UPI alert first.");
                        return;
                    }
                    let outcome =
                        store::mutate_state(|s| s.ingest_raw_alert(&raw, TxnSource::UpiAlert));
                    sync_all_views();
                    refresh_activity_filter();
                    close_sheet();
                    toast(&outcome.message);
                }
                "upi-pay-form" => {
                    haptic_impact("light");
                    let vpa_or_uri = val_input("#upi-vpa");
                    let (vpa, merchant_override) = parse_upi_uri_or_vpa(&vpa_or_uri);
                    let merchant_inp = val_input("#upi-merchant");
                    let merchant = if !merchant_override.is_empty() {
                        merchant_override
                    } else {
                        merchant_inp
                    };
                    let amt_raw = val_input("#upi-amount");
                    let Some(amt_paise) = parse_indian_amount_to_paise(&amt_raw) else {
                        toast("Enter a valid ₹ amount.");
                        return;
                    };
                    let cat = Category::from_lossy(&val_input("#upi-category"));
                    let note = val_input("#upi-note");
                    let budget_impact = store::with_state(|s| {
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
                            .unwrap_or_else(|| format!("Deducts {} from balance", format_inr(amt_paise)))
                    });

                    open_approval_sheet(PendingApproval {
                        id: "appr_upi_live".into(),
                        action_title: "Confirm Simulated UPI Payment".into(),
                        amount_or_limit_label: format_inr(amt_paise),
                        budget_impact,
                        verified_by_agent: "TransactionProcessingAgent · Budget Guardrail".into(),
                        summary: format!(
                            "Sends {} to {} ({}) via simulated local UPI ledger.",
                            format_inr(amt_paise),
                            merchant,
                            vpa
                        ),
                        action: ApprovalAction::InitiateUpiTransfer {
                            payee_vpa: vpa,
                            merchant,
                            amount_paise: amt_paise,
                            category: cat,
                            note,
                        },
                    });
                }
                _ => {}
            }
        });
        let _ = body.add_event_listener_with_callback("submit", submit_cb.as_ref().unchecked_ref());
        submit_cb.forget();
    }
}

fn parse_upi_uri_or_vpa(raw: &str) -> (String, String) {
    let trimmed = raw.trim();
    if !trimmed.to_ascii_lowercase().starts_with("upi://pay") {
        return (trimmed.to_string(), String::new());
    }
    let query_part = trimmed.split_once('?').map(|(_, q)| q).unwrap_or("");
    let mut pa = String::new();
    let mut pn = String::new();
    for pair in query_part.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            if k == "pa" {
                pa = v.replace("%40", "@");
            } else if k == "pn" {
                pn = v.replace("%20", " ").replace('+', " ");
            }
        }
    }
    if pa.is_empty() {
        pa = trimmed.to_string();
    }
    (pa, pn)
}
