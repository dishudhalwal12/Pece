use pece_core::agents::build_dynamic_insight_cards;
use pece_core::classifier::initials_monogram;
use pece_core::types::{
    format_inr, format_inr_signed, AgentRunResult, CopilotState, OutboxStatus, PeriodWindow,
    ReminderStatus, Transaction, TxnKind, TxnSource,
};
use wasm_bindgen::JsCast;
use web_sys::{Element, HtmlInputElement};

use crate::store;

pub fn escape_html(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

pub fn current_user_avatar_src() -> &'static str {
    "assets/avatar-profile.png"
}

fn brand_badge_html(t: &Transaction) -> String {
    if t.txn_kind == TxnKind::SelfTransfer
        || t.title.trim().eq_ignore_ascii_case("you")
        || t.merchant.trim().eq_ignore_ascii_case("you")
    {
        return format!(
            r##"<span class="tx-badge tx-badge--photo" aria-hidden="true"><img src="{}" alt="" draggable="false"></span>"##,
            current_user_avatar_src()
        );
    }

    match t.brand_key.as_str() {
        "figma" => r##"<span class="tx-badge tx-badge--dark" aria-hidden="true"><svg viewBox="0 0 24 36" class="figma-mark"><path d="M6 0h6v12H6a6 6 0 0 1 0-12Z" fill="#F24E1E"/><path d="M12 0h6a6 6 0 0 1 0 12h-6V0Z" fill="#FF7262"/><path d="M6 12h6v12H6a6 6 0 0 1 0-12Z" fill="#A259FF"/><path d="M12 12h6a6 6 0 1 1-6 6v-6Z" fill="#1ABCFE"/><path d="M6 24h6v6a6 6 0 1 1-6-6Z" fill="#0ACF83"/></svg></span>"##.into(),
        "clave" => r##"<span class="tx-badge tx-badge--photo" aria-hidden="true"><img src="assets/avatar-clave.png" alt="" draggable="false"></span>"##.into(),
        "youtube" => r##"<span class="tx-badge tx-badge--dark" aria-hidden="true"><svg viewBox="0 0 28 20" class="yt-mark"><rect x="1" y="1" width="26" height="18" rx="5.2" fill="#FF0000"/><path d="M11.6 6.2v7.6l6.7-3.8-6.7-3.8Z" fill="#FFFFFF"/></svg></span>"##.into(),
        "salary" => r##"<span class="tx-badge tx-badge--salary" aria-hidden="true"><svg viewBox="0 0 24 24" class="salary-mark"><path d="M12 4 4.5 8.5h15L12 4Z" fill="#FFFFFF"/><rect x="4.5" y="9.2" width="15" height="1.5" rx="0.6" fill="#A7F3D0"/><rect x="6" y="11.6" width="2.4" height="5.4" rx="0.6" fill="#FFFFFF"/><rect x="10.8" y="11.6" width="2.4" height="5.4" rx="0.6" fill="#FFFFFF"/><rect x="15.6" y="11.6" width="2.4" height="5.4" rx="0.6" fill="#FFFFFF"/><rect x="4" y="17.8" width="16" height="2" rx="0.8" fill="#FFFFFF"/></svg></span>"##.into(),
        "spotify" => r##"<span class="tx-badge tx-badge--dark" aria-hidden="true"><svg viewBox="0 0 24 24" class="spotify-mark"><circle cx="12" cy="12" r="10.5" fill="#1ED760"/><g transform="rotate(-7 12 12)" fill="none" stroke="#000000" stroke-linecap="round"><path d="M6.2 9.1c3.9-1.15 8.4-.72 11.8 1.2" stroke-width="2.1"/><path d="M7.2 12.4c3.2-.9 6.8-.55 9.7 1.02" stroke-width="1.85"/><path d="M8.2 15.6c2.5-.62 5.3-.36 7.5.85" stroke-width="1.6"/></g></svg></span>"##.into(),
        "swiggy" => r##"<span class="tx-badge tx-badge--swiggy" aria-hidden="true"><svg viewBox="0 0 36 36" class="swiggy-mark"><path d="M18 7c-4.7 0-8.2 3.45-8.2 7.95 0 5.3 6 12.1 7.55 13.75a.88.88 0 0 0 1.3 0C20.2 27.05 26.2 20.25 26.2 14.95 26.2 10.45 22.7 7 18 7Z" fill="#FFFFFF"/><path d="M20.65 12.55c-.65-.52-1.65-.8-2.65-.8-1.65 0-2.75.78-2.75 1.92 0 1.1.85 1.62 2.38 1.92l.7.15c1.05.22 1.56.52 1.56 1.12 0 .74-.76 1.22-1.88 1.22-1.02 0-1.86-.36-2.42-1.06" fill="none" stroke="#FC8019" stroke-width="2.1" stroke-linecap="round"/></svg></span>"##.into(),
        "uber" => r##"<span class="tx-badge tx-badge--uber-badge" aria-hidden="true"><svg viewBox="0 0 36 36" class="uber-mark"><rect width="36" height="36" rx="18" fill="#000000"/><text x="18" y="21.5" text-anchor="middle" fill="#FFFFFF" font-family="-apple-system, BlinkMacSystemFont, 'SF Pro Display', Arial, sans-serif" font-size="10.2" font-weight="700" letter-spacing="-0.35">Uber</text></svg></span>"##.into(),
        "jio" => r##"<span class="tx-badge tx-badge--jio" aria-hidden="true"><svg viewBox="0 0 36 36" class="jio-mark"><circle cx="18" cy="18" r="14" fill="#E11D48"/><text x="18" y="22.2" text-anchor="middle" fill="#FFFFFF" font-family="-apple-system, BlinkMacSystemFont, 'SF Pro Display', Arial, sans-serif" font-size="12.5" font-weight="800" letter-spacing="-0.6">Jio</text></svg></span>"##.into(),
        "zerodha" => r##"<span class="tx-badge tx-badge--zerodha" aria-hidden="true"><svg viewBox="0 0 24 24" class="zerodha-mark"><path d="M4.2 17.6 12 4.6l7.8 13h-5.3L12 13.3l-2.5 4.3H4.2Z" fill="#387ED1"/><path d="M12 4.6 15.8 11 12 13.3 8.2 11 12 4.6Z" fill="#1D4ED8"/></svg></span>"##.into(),
        "sent" | "transfer" => r##"<span class="tx-badge tx-badge--dark" aria-hidden="true"><svg viewBox="0 0 24 24" class="sent-arrow-mark"><path d="M6.5 17.5 17.5 6.5M8.5 6.5h9v9" fill="none" stroke="#FFFFFF" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round"/></svg></span>"##.into(),
        "shopping" => r##"<span class="tx-badge tx-badge--shopping" aria-hidden="true"><svg viewBox="0 0 24 24" class="bag-icon"><path d="M8.5 8.5V6.8a3.5 3.5 0 0 1 7 0v1.7" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round"/><path fill="currentColor" d="M5.4 8.2h13.2c.68 0 1.24.51 1.32 1.18l.95 9.1a2.1 2.1 0 0 1-2.09 2.32H5.22a2.1 2.1 0 0 1-2.09-2.32l.95-9.1A1.33 1.33 0 0 1 5.4 8.2Z"/></svg></span>"##.into(),
        "coffee" => r##"<span class="tx-badge tx-badge--coffee" aria-hidden="true"><svg viewBox="0 0 24 24" width="18" height="18"><path d="M5.4 10.5h10.2v2.7a5.1 5.1 0 0 1-5.1 5.1h0a5.1 5.1 0 0 1-5.1-5.1v-2.7Z" fill="currentColor"/><path d="M15.6 11.3h1.45a2.1 2.1 0 1 1 0 4.2H15.6" fill="none" stroke="currentColor" stroke-width="1.45" stroke-linecap="round"/><path d="M4.6 19.6h11.8" fill="none" stroke="currentColor" stroke-width="1.55" stroke-linecap="round"/></svg></span>"##.into(),
        "flipkart" => r##"<span class="tx-badge tx-badge--flipkart" aria-hidden="true"><svg viewBox="0 0 36 36" class="brand-full-mark"><circle cx="18" cy="18" r="18" fill="#2874F0"/><path d="M12.5 11.5h11l-1.3 13H13.8l-1.3-13Z" fill="#FFE500"/><path d="M15.8 11.5v-1.2a2.2 2.2 0 1 1 4.4 0v1.2" fill="none" stroke="#FFFFFF" stroke-width="1.8" stroke-linecap="round"/><path d="M16 15.8h4.5m-4.5 2.4h3.2m-3.2-2.4v5.2" fill="none" stroke="#2874F0" stroke-width="1.75" stroke-linecap="round"/></svg></span>"##.into(),
        "amazon" => r##"<span class="tx-badge tx-badge--amazon" aria-hidden="true"><svg viewBox="0 0 36 36" class="brand-full-mark"><circle cx="18" cy="18" r="18" fill="#131921"/><text x="18" y="20.5" text-anchor="middle" fill="#FFFFFF" font-family="-apple-system, BlinkMacSystemFont, 'SF Pro Display', Arial, sans-serif" font-size="14" font-weight="800">a</text><path d="M11.5 23.6c3.8 2.6 9.2 2.6 13-.2" fill="none" stroke="#FF9900" stroke-width="2" stroke-linecap="round"/><path d="m22.7 22.1 2.1 1.1-1.1 2.1" fill="none" stroke="#FF9900" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></svg></span>"##.into(),
        "myntra" => r##"<span class="tx-badge tx-badge--myntra" aria-hidden="true"><svg viewBox="0 0 24 24" class="brand-mid-mark"><path d="M4.2 17.8 8.3 6.5l3.7 7.6 3.7-7.6 4.1 11.3" fill="none" stroke="#EC4899" stroke-width="2.35" stroke-linecap="round" stroke-linejoin="round"/></svg></span>"##.into(),
        "metro" => r##"<span class="tx-badge tx-badge--metro" aria-hidden="true"><svg viewBox="0 0 36 36" class="brand-full-mark"><circle cx="18" cy="18" r="18" fill="#1D4ED8"/><rect x="11" y="9.5" width="14" height="14" rx="3.2" fill="#FFFFFF"/><rect x="13" y="12" width="10" height="4.8" rx="1.2" fill="#1D4ED8"/><circle cx="14.3" cy="20.2" r="1.2" fill="#1D4ED8"/><circle cx="21.7" cy="20.2" r="1.2" fill="#1D4ED8"/><path d="m13 24.2-2.2 2.8m12.2-2.8 2.2 2.8" fill="none" stroke="#FFFFFF" stroke-width="1.7" stroke-linecap="round"/></svg></span>"##.into(),
        "dominos" => r##"<span class="tx-badge tx-badge--dominos" aria-hidden="true"><svg viewBox="0 0 36 36" class="brand-full-mark"><circle cx="18" cy="18" r="18" fill="#0B5ED7"/><g transform="rotate(-45 18 18)"><rect x="10.5" y="13.5" width="7.2" height="9" rx="1.5" fill="#E31837"/><rect x="18.3" y="13.5" width="7.2" height="9" rx="1.5" fill="#FFFFFF"/><circle cx="14.1" cy="18" r="1.15" fill="#FFFFFF"/><circle cx="21.9" cy="16.2" r="1" fill="#0B5ED7"/><circle cx="21.9" cy="19.8" r="1" fill="#0B5ED7"/></g></svg></span>"##.into(),
        "phonepe" => r##"<span class="tx-badge tx-badge--phonepe" aria-hidden="true"><svg viewBox="0 0 36 36" class="brand-full-mark"><circle cx="18" cy="18" r="18" fill="#5F259F"/><text x="18" y="23" text-anchor="middle" fill="#FFFFFF" font-family="-apple-system, BlinkMacSystemFont, 'SF Pro Display', Arial, sans-serif" font-size="14" font-weight="800">Pe</text></svg></span>"##.into(),
        "sip" => r##"<span class="tx-badge tx-badge--sip" aria-hidden="true"><svg viewBox="0 0 24 24" class="brand-mid-mark"><path d="M5 17.5V13m4.6 4.5V10m4.6 7.5v-5.5m4.8 5.5V7" fill="none" stroke="#4F46E5" stroke-width="2.2" stroke-linecap="round"/><path d="m4.5 9.2 5.2-3.4 4.2 2.2L19 4.5" fill="none" stroke="#10B981" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"/></svg></span>"##.into(),
        "health" => r##"<span class="tx-badge tx-badge--health" aria-hidden="true"><svg viewBox="0 0 24 24" class="brand-mid-mark"><path d="M9.5 5h5v4.5H19v5h-4.5V19h-5v-4.5H5v-5h4.5V5Z" fill="#0D9488"/></svg></span>"##.into(),
        "bills" => r##"<span class="tx-badge tx-badge--bills" aria-hidden="true"><svg viewBox="0 0 24 24" class="brand-mid-mark"><path d="M13.2 4.2 6.8 13.2h4.9l-1 6.6 6.5-9.1h-4.8l.8-6.5Z" fill="#F59E0B"/></svg></span>"##.into(),
        "bank_in" => r##"<span class="tx-badge tx-badge--salary" aria-hidden="true"><svg viewBox="0 0 24 24" class="salary-mark"><path d="M12 4 4.5 8.5h15L12 4Z" fill="#FFFFFF"/><rect x="4.5" y="9.2" width="15" height="1.5" rx="0.6" fill="#A7F3D0"/><rect x="6" y="11.6" width="2.4" height="5.4" rx="0.6" fill="#FFFFFF"/><rect x="10.8" y="11.6" width="2.4" height="5.4" rx="0.6" fill="#FFFFFF"/><rect x="15.6" y="11.6" width="2.4" height="5.4" rx="0.6" fill="#FFFFFF"/><rect x="4" y="17.8" width="16" height="2" rx="0.8" fill="#FFFFFF"/></svg></span>"##.into(),
        "bank" => r##"<span class="tx-badge tx-badge--dark" aria-hidden="true"><svg viewBox="0 0 24 24" class="salary-mark"><path d="M12 4 4.5 8.5h15L12 4Z" fill="#FFFFFF"/><rect x="4.5" y="9.2" width="15" height="1.5" rx="0.6" fill="#A1A1AA"/><rect x="6" y="11.6" width="2.4" height="5.4" rx="0.6" fill="#FFFFFF"/><rect x="10.8" y="11.6" width="2.4" height="5.4" rx="0.6" fill="#FFFFFF"/><rect x="15.6" y="11.6" width="2.4" height="5.4" rx="0.6" fill="#FFFFFF"/><rect x="4" y="17.8" width="16" height="2" rx="0.8" fill="#FFFFFF"/></svg></span>"##.into(),
        "p2p" => {
            let initials = escape_html(&initials_monogram(&t.title));
            format!(r##"<span class="tx-badge tx-badge--monogram" aria-hidden="true">{initials}</span>"##)
        }
        _ => {
            let clean_t = t.title.trim();
            if !clean_t.is_empty() && !clean_t.contains('@') && !clean_t.eq_ignore_ascii_case("unknown upi") {
                let initials = escape_html(&initials_monogram(clean_t));
                format!(r##"<span class="tx-badge tx-badge--monogram" aria-hidden="true">{initials}</span>"##)
            } else {
                r##"<span class="tx-badge tx-badge--upi" aria-hidden="true">UPI</span>"##.into()
            }
        }
    }
}

fn flag_badge_html(t: &Transaction) -> String {
    if t.is_duplicate_flag {
        r#"<span class="tx-flag-badge">Duplicate</span>"#.into()
    } else if t.is_anomaly_flag {
        r#"<span class="tx-flag-badge">Unusual</span>"#.into()
    } else if t.needs_review {
        r#"<span class="tx-flag-badge tx-flag-badge--review">Review</span>"#.into()
    } else if t.txn_kind == TxnKind::Investment {
        r#"<span class="tx-flag-badge tx-flag-badge--review">SIP</span>"#.into()
    } else if t.txn_kind == TxnKind::SelfTransfer {
        r#"<span class="tx-flag-badge tx-flag-badge--review">Self</span>"#.into()
    } else {
        String::new()
    }
}

fn render_tx_card(t: &Transaction, is_activity: bool) -> String {
    let dark = (t.is_autopay && t.txn_kind == TxnKind::Expense)
        || t.brand_key == "sent"
        || t.brand_key == "figma";
    let surface_cls = if dark {
        "tx-card tx-card--black"
    } else {
        "tx-card tx-card--light"
    };
    let cls = if is_activity {
        format!("{surface_cls} tray-filter-item")
    } else {
        surface_cls.to_string()
    };
    let badge = brand_badge_html(t);
    let flag = flag_badge_html(t);
    let amt_str = format_inr_signed(t.amount_paise, t.txn_kind);
    let amt_cls = match t.txn_kind {
        TxnKind::Income => "tx-amount tx-amount--in",
        TxnKind::Expense | TxnKind::Investment => "tx-amount tx-amount--out",
        TxnKind::SelfTransfer => "tx-amount",
    };

    let cat_attr = if t.txn_kind == TxnKind::Income {
        "income".to_string()
    } else {
        t.category.as_str().to_string()
    };
    let flagged_attr = if t.is_duplicate_flag || t.is_anomaly_flag {
        "1"
    } else {
        "0"
    };
    let autopay_attr = if t.is_autopay { "1" } else { "0" };
    let search_blob = escape_html(&format!(
        "{} {} {} {} {}",
        t.title,
        t.merchant,
        t.vpa,
        t.category.as_str(),
        t.txn_kind.as_str()
    ));
    let id = escape_html(&t.id);
    let title = escape_html(&t.title);

    if t.brand_key == "sent" && dark {
        let meta = escape_html(&t.notes);
        let sent_amt_cls = match t.txn_kind {
            TxnKind::Income => "sent-amount tx-amount--in",
            TxnKind::Expense | TxnKind::Investment => "sent-amount tx-amount--out",
            TxnKind::SelfTransfer => "sent-amount",
        };
        return format!(
            r#"<article class="{cls} sent-card" data-txn-id="{id}" data-category="{cat_attr}" data-flagged="{flagged_attr}" data-autopay="{autopay_attr}" data-search="{search_blob}">{badge}<div class="sent-copy"><p class="sent-title">{title}</p><p class="sent-meta">{meta}</p></div>{flag}<p class="{sent_amt_cls}">{amt_str}</p></article>"#
        );
    }

    format!(
        r#"<article class="{cls}" data-txn-id="{id}" data-category="{cat_attr}" data-flagged="{flagged_attr}" data-autopay="{autopay_attr}" data-search="{search_blob}">{badge}<p class="tx-title">{title}</p>{flag}<span class="{amt_cls}">{amt_str}</span></article>"#
    )
}

fn wallet_ordered_transactions(state: &CopilotState) -> Vec<&Transaction> {
    let mut non_seed: Vec<&Transaction> = state
        .transactions
        .iter()
        .filter(|t| t.source != TxnSource::Seed)
        .collect();
    let seed_order = [
        "txn_seed_figma",
        "txn_seed_clave",
        "txn_seed_youtube",
        "txn_seed_salary",
        "txn_seed_spotify",
        "txn_seed_swiggy_dinner",
        "txn_seed_uber",
        "txn_seed_jiofiber",
        "txn_seed_jamie",
        "txn_seed_zerodha",
        "txn_seed_amazon_spike",
        "txn_seed_swiggy_lunch",
        "txn_seed_self_transfer",
    ];
    for id in seed_order {
        if let Some(t) = state.transactions.iter().find(|t| t.id == id) {
            non_seed.push(t);
        }
    }
    for t in &state.transactions {
        if t.source == TxnSource::Seed && !seed_order.contains(&t.id.as_str()) {
            non_seed.push(t);
        }
    }
    non_seed
}

fn doc() -> Option<web_sys::Document> {
    web_sys::window()?.document()
}

fn q(sel: &str) -> Option<Element> {
    doc()?.query_selector(sel).ok().flatten()
}

pub fn sync_all_views() {
    store::with_state(|state| {
        sync_wallet_view(state);
        sync_activity_view(state);
        sync_profile_hub(state);
        sync_ai_suggestions(state);
    });
}

fn sync_wallet_view(state: &CopilotState) {
    let balance = state.wallet_balance_paise();
    if let Some(el) = q("#balance-amount") {
        el.set_text_content(Some(&format_inr(balance)));
    }

    let review_count = state.needs_review_items().len();
    if let Some(pill) = q("#wallet-inbox-pill") {
        if review_count > 0 {
            let _ = pill.remove_attribute("hidden");
            pill.set_text_content(Some(&format!("{review_count} to identify")));
        } else {
            let _ = pill.set_attribute("hidden", "");
        }
    }

    let alert_count = state.flagged_items().len()
        + state
            .compute_budget_usage()
            .into_iter()
            .filter(|b| b.threshold_80)
            .count();
    for sel in [".unread-dot", "#profile-unread-dot"] {
        if let Some(dot) = q(sel) {
            let _ = dot
                .class_list()
                .toggle_with_force("is-read", alert_count == 0 && review_count == 0);
        }
    }

    if let Some(list) = q("#wallet-tx-list") {
        let ordered = wallet_ordered_transactions(state);
        let html: String = ordered.into_iter().map(|t| render_tx_card(t, false)).collect();
        list.set_inner_html(&html);
    }
}

pub fn sync_activity_view(state: &CopilotState) {
    let period = store::get_period();
    let (spend_paise, _) = state.spend_for_period(period);
    if let Some(el) = q("#activity-period-label") {
        el.set_text_content(Some(match period {
            PeriodWindow::Month => "This Month",
            PeriodWindow::Week => "This Week",
            PeriodWindow::Day => "Today",
        }));
    }
    if let Some(el) = q("#activity-spend-amount") {
        el.set_text_content(Some(&format_inr(spend_paise)));
    }
    let check = state.compute_check_in();
    if let Some(el) = q("#activity-money-in") {
        el.set_inner_html(&format!(
            r#"<svg viewBox="0 0 12 12"><path d="M6 2.1 10.2 8.6H1.8L6 2.1Z" fill="currentColor"/></svg>+{}"#,
            format_inr(check.income_paise)
        ));
    }

    if let Some(list) = q("#activity-tx-list") {
        let today = state.today_date_prefix();
        let ledger: Vec<&Transaction> = state
            .transactions
            .iter()
            .filter(|t| !t.occurred_at_ist.starts_with(today) || t.source != TxnSource::Seed)
            .collect();
        let html: String = ledger.iter().map(|t| render_tx_card(t, true)).collect();
        list.set_inner_html(&html);
        if let Some(cnt_btn) = q("#yesterday-count-btn") {
            let n = ledger.len();
            cnt_btn.set_text_content(Some(&if n == 1 {
                "1 transaction".into()
            } else {
                format!("{n} transactions")
            }));
        }
    }
}

pub fn sync_profile_hub(state: &CopilotState) {
    let usages = state.compute_budget_usage();
    let total_limit: i64 = usages.iter().map(|u| u.limit_paise).sum();
    let total_spent: i64 = usages.iter().map(|u| u.spent_paise).sum();
    let overall_pct = if total_limit > 0 {
        ((total_spent as f64 / total_limit as f64) * 100.0).min(100.0)
    } else {
        0.0
    };

    if let Some(el) = q("#budget-health-figures") {
        el.set_text_content(Some(&format!(
            "{} / {}",
            format_inr(total_spent),
            format_inr(total_limit)
        )));
    }
    if let Some(bar) = q("#budget-health-bar") {
        if let Ok(html_bar) = bar.clone().dyn_into::<web_sys::HtmlElement>() {
            let _ = html_bar
                .style()
                .set_property("width", &format!("{overall_pct:.1}%"));
        }
        let _ = bar
            .class_list()
            .toggle_with_force("is-warn", overall_pct >= 80.0);
    }

    if let Some(cat_host) = q("#profile-budget-list") {
        let mut html = String::new();
        for u in &usages {
            let w = u.pct.min(100.0);
            let warn_cls = if u.threshold_80 { " is-warn" } else { "" };
            html.push_str(&format!(
                r#"<div class="budget-cat-row"><div class="budget-cat-meta"><span>{}</span><span>{} / {} <em class="budget-cat-pct{warn_cls}">{:.0}%</em></span></div><div class="budget-bar-track"><span class="budget-bar-fill{warn_cls}" style="width: {w:.1}%"></span></div></div>"#,
                u.category.as_str(),
                format_inr(u.spent_paise),
                format_inr(u.limit_paise),
                u.pct
            ));
        }
        cat_host.set_inner_html(&html);
    }

    let check = state.compute_check_in();
    if let Some(el) = q("#checkin-expected") {
        el.set_text_content(Some(&format!(
            "Expected {} · {} self-transfers excl.",
            format_inr(check.expected_closing_paise),
            format_inr(check.self_transfer_paise)
        )));
    }
    if let Some(drift_el) = q("#checkin-drift") {
        let drift_txt = if check.drift_paise == 0 {
            "Drift ₹0.00 · Synced".into()
        } else {
            format!("Drift {}", format_inr(check.drift_paise))
        };
        drift_el.set_text_content(Some(&drift_txt));
        let _ = drift_el
            .class_list()
            .toggle_with_force("is-drift", check.drift_paise != 0);
    }
    if let Some(inp) = q("#checkin-bank-input").and_then(|e| e.dyn_into::<HtmlInputElement>().ok()) {
        let val = format!("{:.2}", check.actual_bank_balance_paise as f64 / 100.0);
        if inp.value().is_empty() {
            inp.set_value(&val);
        }
    }

    if let Some(inbox_link) = q("#profile-inbox-link") {
        let n = state.needs_review_items().len();
        inbox_link.set_text_content(Some(&if n > 0 {
            format!("Inbox ({n})")
        } else {
            "Receipt Inbox".into()
        }));
    }

    if let Some(tray) = q("#profile-tray-content") {
        let mut html = String::new();
        html.push_str(r#"<p class="hub-section-title">Scheduled Bill Reminders</p>"#);
        for r in &state.reminders {
            if r.status == ReminderStatus::Cancelled {
                continue;
            }
            let (pill_cls, pill_lbl) = match r.status {
                ReminderStatus::Paid => ("hub-pill hub-pill--paid", "Paid"),
                ReminderStatus::Verified => ("hub-pill", "Verified"),
                ReminderStatus::Scheduled => ("hub-pill", "Scheduled"),
                ReminderStatus::Paused => ("hub-pill", "Paused"),
                ReminderStatus::Cancelled => ("hub-pill", "Cancelled"),
            };
            html.push_str(&format!(
                r#"<div class="hub-card"><div><p class="hub-card__title">{}</p><p class="hub-card__meta">{} · Due {}</p></div><button class="{pill_cls} pressable" type="button" aria-label="{}: {}" data-reminder-toggle="{}">{pill_lbl}</button></div>"#,
                escape_html(&r.title),
                format_inr(r.amount_paise),
                escape_html(&r.due_date),
                escape_html(&r.title),
                pill_lbl,
                escape_html(&r.id)
            ));
        }

        html.push_str(r#"<p class="hub-section-title">VPA Auto-Memory Rules</p>"#);
        for m in &state.merchant_mappings {
            html.push_str(&format!(
                r#"<div class="hub-card"><div><p class="hub-card__title">{}</p><p class="hub-card__meta">{} → {} · {}</p></div><span class="hub-pill">Auto</span></div>"#,
                escape_html(&m.display_title),
                escape_html(&m.vpa_or_key),
                m.category.as_str(),
                m.txn_kind.as_str()
            ));
        }

        let failed_outbox = state
            .sync_outbox
            .iter()
            .filter(|o| !matches!(o.status, OutboxStatus::Done))
            .count();
        let synced_outbox = state
            .sync_outbox
            .iter()
            .filter(|o| matches!(o.status, OutboxStatus::Done))
            .count();
        let masked_key = if state.settings.gemini_api_key.is_empty() {
            ""
        } else {
            "••••••••"
        };

        html.push_str(&format!(
            r#"
            <p class="hub-section-title">Auto-Track &amp; Privacy</p>
            <div class="privacy-shield-card">
              <div class="shield-stats">
                <div class="shield-stat"><p class="shield-stat__val">0</p><p class="shield-stat__lbl">Bank Logins</p></div>
                <div class="shield-stat"><p class="shield-stat__val">{} / {}</p><p class="shield-stat__lbl">Filtered</p></div>
                <div class="shield-stat"><p class="shield-stat__val">{} Q / {} OK</p><p class="shield-stat__lbl">Pending Sync</p></div>
              </div>
              <div class="shield-actions">
                <button class="hub-pill pressable" type="button" data-action="add-account">Auto-Track UPI</button>
                <button class="hub-pill hub-pill--crimson pressable" type="button" data-action="retry-outbox">Retry Sync ({})</button>
                <button class="hub-pill pressable" type="button" data-action="reset-demo">Reset</button>
              </div>
              <form class="key-form" id="gemini-key-form">
                <input class="key-input" id="gemini-key-input" type="password" placeholder="Optional Gemini API Key" value="{masked_key}" aria-label="Optional Gemini API Key">
                <button class="checkin-btn pressable" type="submit">Save</button>
              </form>
            </div>
            "#,
            state.privacy_stats.otps_blocked_count,
            state.privacy_stats.promos_blocked_count,
            failed_outbox,
            synced_outbox,
            failed_outbox
        ));

        tray.set_inner_html(&html);
    }
}

pub fn sync_ai_suggestions(state: &CopilotState) {
    let cards = build_dynamic_insight_cards(state);
    render_ai_cards(&cards);
}

pub fn render_ai_cards(cards: &[pece_core::types::InsightCard]) {
    let Some(host) = q("#ai-suggestions") else {
        return;
    };
    let mut html = String::new();
    for (idx, c) in cards.iter().take(2).enumerate() {
        let extra_cls = if c.tone == "crimson" {
            " suggest-card--crimson"
        } else {
            ""
        };
        let badge = escape_html(&c.badge);
        let headline = escape_html(&c.headline);
        let hero_html = if let Some(base) = c.metric.strip_suffix("/mo") {
            format!(
                r#"<span class="suggest-number">{}</span><span class="suggest-unit">/mo</span>"#,
                escape_html(base)
            )
        } else if let Some(base) = c.metric.strip_suffix("/yr") {
            format!(
                r#"<span class="suggest-number">{}</span><span class="suggest-unit">/yr</span>"#,
                escape_html(base)
            )
        } else {
            format!(r#"<span class="suggest-number">{}</span>"#, escape_html(&c.metric))
        };
        let sub = escape_html(&c.subtitle);
        let txn_attr = c
            .related_txn_id
            .as_deref()
            .map(escape_html)
            .unwrap_or_default();
        let brand = if c.badge.contains("Duplicate")
            || c.badge.contains("Unusual")
            || c.badge.contains("Safety")
        {
            r##"<span class="brand-badge" aria-hidden="true"><svg viewBox="0 0 24 24"><path d="M12 4 21 19H3L12 4Z" fill="#D91628"/><path d="M12 9.5v4.2m0 2.5v.4" stroke="#FFFFFF" stroke-width="1.8" stroke-linecap="round"/></svg></span>"##
        } else if idx == 0 {
            r##"<span class="brand-badge" aria-hidden="true"><svg viewBox="0 0 24 24"><path d="M6.15 2.6h3.9l4.75 10.55V2.6h3.05v18.8h-3.95L9.2 10.7v10.7H6.15V2.6Z" fill="#E50914"/></svg></span>"##
        } else {
            r##"<span class="brand-badge brand-badge--spotify" aria-hidden="true"><svg viewBox="0 0 24 24"><g transform="rotate(-8 12 12)" fill="none" stroke="#000000" stroke-linecap="round"><path d="M5.6 8.9c4.1-1.2 8.9-.75 12.6 1.3" stroke-width="2.15"/><path d="M6.7 12.45c3.4-.95 7.3-.58 10.35 1.1" stroke-width="1.9"/><path d="M7.75 15.85c2.7-.68 5.65-.38 8.05.92" stroke-width="1.65"/></g></svg></span>"##
        };
        html.push_str(&format!(
            r#"<article class="suggest-card{extra_cls}" data-insight-txn="{txn_attr}"><p class="suggest-label">{badge}</p><p class="suggest-hero">{hero_html}</p><p class="suggest-subcopy">{headline} · {sub}</p><footer class="suggest-footer">{brand}<button class="mini-toggle is-on pressable" type="button" role="switch" aria-checked="true" aria-label="Apply suggestion: {headline}"><span class="mini-toggle__knob"></span></button></footer></article>"#
        ));
    }
    host.set_inner_html(&html);
}

pub fn render_agent_trace(run: &AgentRunResult, active_stage_idx: Option<usize>) {
    if let Some(strip) = q("#agent-loop-strip") {
        let mut html = String::new();
        for (idx, step) in run.steps.iter().enumerate() {
            let cls = match active_stage_idx {
                Some(active) if idx < active => "loop-pill is-complete",
                Some(active) if idx == active => "loop-pill is-running",
                Some(_) => "loop-pill",
                None => "loop-pill is-complete",
            };
            html.push_str(&format!(
                r#"<span class="{cls}" title="{}">{}</span>"#,
                escape_html(&step.detail),
                step.stage.as_str()
            ));
        }
        strip.set_inner_html(&html);
    }

    if let Some(chips) = q("#agent-chips-row") {
        let html: String = run
            .agents_invoked
            .iter()
            .map(|a| format!(r#"<span class="agent-chip">{}</span>"#, escape_html(a)))
            .collect();
        chips.set_inner_html(&html);
    }
}
