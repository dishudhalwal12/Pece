use pece_core::agents::run_orchestrator;
use pece_core::parser::{
    is_dlt_header, is_promotional_sender, normalize_dlt_sender, parse_upi_or_sms_alert,
};
use pece_core::seed::default_seed_state;
use pece_core::types::{Category, Confidence, ReminderStatus, Transaction, TxnKind, TxnSource};

fn wrap_sms(sender: &str, body: &str, ts: &str) -> String {
    serde_json::json!({
        "title": sender,
        "body": body,
        "rawText": format!("{sender} · {body}"),
        "sourceApp": "Bank SMS",
        "timestamp": ts
    })
    .to_string()
}

fn wrap_upi(app: &str, title: &str, body: &str, ts: &str) -> String {
    serde_json::json!({
        "title": title,
        "body": body,
        "rawText": format!("{title} · {body}"),
        "sourceApp": app,
        "timestamp": ts
    })
    .to_string()
}

#[test]
fn test_dlt_normalization_and_header_detection() {
    assert_eq!(normalize_dlt_sender("AX-SBIPSG-T"), "SBIPSG");
    assert_eq!(normalize_dlt_sender("AD-SBIPSG-T"), "SBIPSG");
    assert_eq!(normalize_dlt_sender("VM-HDFCBK-S"), "HDFCBK");
    assert_eq!(normalize_dlt_sender("vk-icicit-t"), "ICICIT");
    assert_eq!(normalize_dlt_sender("BP-KOTAKB-S"), "KOTAKB");

    assert!(is_dlt_header("AX-SBIPSG-T"));
    assert!(is_dlt_header("AD-SBIPSG-T"));
    assert!(is_dlt_header("SBIPSG"));
    assert!(is_dlt_header("HDFCBK"));
    assert!(!is_dlt_header("Blue Tokai"));

    assert!(is_promotional_sender("AD-CREDPT-P"));
    assert!(is_promotional_sender("650123"));
    assert!(is_promotional_sender("+919876543210"));
    assert!(!is_promotional_sender("AX-SBIPSG-T"));
}

#[test]
fn test_real_user_cases_sbi_reversal_myntra_and_dlt_dedup() {
    let mut state = default_seed_state();
    let start_count = state.transactions.len();
    let start_balance = state.wallet_balance_paise();

    // 1. Exact SBI UPI Reversal credit (+₹1.00, Income, UTR 889193513186, never negative spend)
    let reversal = wrap_sms(
        "AX-SBIINB-S",
        "[UPI/REVERSAL/889193513186/1411] Your A/C XXXXX0504 has credit for Rs 1.00 on 04/12/26. Avl Bal Rs 22,401.00 -SBI",
        "2026-12-04T14:12:00+05:30",
    );
    let out1 = state.ingest_or_patch_alert(&reversal, TxnSource::UpiAlert);
    assert_eq!(out1.accepted, 1);
    let t_rev = &state.transactions[0];
    assert_eq!(t_rev.txn_kind, TxnKind::Income);
    assert_eq!(t_rev.amount_paise, 100);
    assert_eq!(t_rev.utr, "889193513186");
    assert_eq!(t_rev.title, "UPI Reversal · Refund");
    assert_eq!(t_rev.category, Category::Transfer);
    assert_eq!(state.wallet_balance_paise(), start_balance + 100);

    // 2. Same reversal delivered from AD-SBIINB-S must deduplicate silently
    let reversal_dup = wrap_sms(
        "AD-SBIINB-S",
        "[UPI/REVERSAL/889193513186/1411] Your A/C XXXXX0504 has credit for Rs 1.00 on 04/12/26. Avl Bal Rs 22,401.00 -SBI",
        "2026-12-04T14:12:30+05:30",
    );
    let out_dup = state.ingest_or_patch_alert(&reversal_dup, TxnSource::UpiAlert);
    assert_eq!(out_dup.accepted, 0);
    assert_eq!(out_dup.deduplicated, 1);

    // 3. AX-SBIPSG-T & AD-SBIPSG-T duplicate generic SBI debit -> 1 txn only, honest fallback, never "Ax-sbipsg-t" or "Rs"
    let sbi_ax = wrap_sms(
        "AX-SBIPSG-T",
        "Dear Customer, Your A/C XXXXX0504 has a debit by transfer of Rs 15,000.00 on 04/12/26. Avl Bal Rs 22,400.00 -SBI",
        "2026-12-04T15:00:00+05:30",
    );
    let sbi_ad = wrap_sms(
        "AD-SBIPSG-T",
        "Dear Customer, Your A/C XXXXX0504 has a debit by transfer of Rs 15,000.00 on 04/12/26. Avl Bal Rs 22,400.00 -SBI",
        "2026-12-04T15:00:10+05:30",
    );
    let o_ax = state.ingest_or_patch_alert(&sbi_ax, TxnSource::UpiAlert);
    let o_ad = state.ingest_or_patch_alert(&sbi_ad, TxnSource::UpiAlert);
    assert_eq!(o_ax.accepted, 1);
    assert_eq!(o_ad.accepted, 0);
    let t_sbi = &state.transactions[0];
    assert_eq!(t_sbi.title, "Bank Transfer (SBI)");
    assert_eq!(t_sbi.amount_paise, 1_500_000);
    assert_eq!(t_sbi.txn_kind, TxnKind::Expense);
    assert!(t_sbi.needs_review);
    assert!(!is_dlt_header(&t_sbi.title));

    // 4. SBI IMPS linked-mobile Myntra refund credit
    let myntra = wrap_sms(
        "VM-SBIINB-S",
        "Dear Customer, Your A/C XXXXX0504 is credited by Rs.233.00 on 04-12-26 by a/c linked to mobile 1XXXXXX111-MYNTRA DES (IMPS Ref# 633819761716).",
        "2026-12-04T16:10:00+05:30",
    );
    let o_myn = state.ingest_or_patch_alert(&myntra, TxnSource::UpiAlert);
    assert_eq!(o_myn.accepted, 1);
    let t_myn = &state.transactions[0];
    assert_eq!(t_myn.title, "Myntra");
    assert_eq!(t_myn.category, Category::Shopping);
    assert_eq!(t_myn.txn_kind, TxnKind::Income);
    assert_eq!(t_myn.amount_paise, 23_300);
    assert_eq!(t_myn.utr, "633819761716");
    assert_eq!(state.transactions.len(), start_count + 3);
}

#[test]
fn test_upi_mandate_full_lifecycle_never_corrupts_balance() {
    let mut state = default_seed_state();
    let initial_bal = state.wallet_balance_paise();
    let initial_txns = state.transactions.len();

    // 1. Created -> NO txn, NO balance change, Verified reminder stored with UMN
    let created = wrap_sms(
        "VM-HDFCBK-S",
        "Your UPI Mandate for Spotify India for Rs.199.00 UMN:spot199abc@okhdfcbank has been successfully created.",
        "2026-12-04T10:00:00+05:30",
    );
    let o1 = state.ingest_or_patch_alert(&created, TxnSource::UpiAlert);
    assert_eq!(o1.accepted, 0);
    assert_eq!(state.transactions.len(), initial_txns);
    assert_eq!(state.wallet_balance_paise(), initial_bal);
    assert!(state.reminders.iter().any(|r| {
        r.mandate_umn.as_deref() == Some("spot199abc@okhdfcbank")
            && r.status == ReminderStatus::Verified
            && r.amount_paise == 19_900
    }));

    // 2. Modified -> Updates existing reminder amount cleanly
    let modified = wrap_sms(
        "VM-HDFCBK-S",
        "Your UPI Mandate for Spotify India for Rs.249.00 UMN:spot199abc@okhdfcbank has been modified.",
        "2026-12-04T11:00:00+05:30",
    );
    state.ingest_or_patch_alert(&modified, TxnSource::UpiAlert);
    assert_eq!(state.transactions.len(), initial_txns);
    assert_eq!(state.wallet_balance_paise(), initial_bal);
    assert!(state.reminders.iter().any(|r| {
        r.mandate_umn.as_deref() == Some("spot199abc@okhdfcbank") && r.amount_paise == 24_900
    }));

    // 3. Pre-debit reminder -> NO balance change, updates due_date on verified reminder
    let pre_debit = wrap_sms(
        "AX-HDFCBK-T",
        "Reminder: Your A/C XX1234 will be debited on 12-12-2026 with Rs.249.00 towards Spotify India UPI Mandate UMN:spot199abc@okhdfcbank.",
        "2026-12-10T09:00:00+05:30",
    );
    let o3 = state.ingest_or_patch_alert(&pre_debit, TxnSource::UpiAlert);
    assert_eq!(o3.accepted, 0);
    assert_eq!(state.transactions.len(), initial_txns);
    assert_eq!(state.wallet_balance_paise(), initial_bal);
    let r = state
        .reminders
        .iter()
        .find(|r| r.mandate_umn.as_deref() == Some("spot199abc@okhdfcbank"))
        .unwrap();
    assert_eq!(r.due_date, "2026-12-12");

    // 4. Executed debit -> Logs expense with is_autopay=true and marks reminder Paid
    let exec = wrap_sms(
        "AX-HDFCBK-T",
        "Your A/C XX1234 debited by Rs.249.00 on 12-12-2026 towards Spotify India UPI Mandate UMN:spot199abc@okhdfcbank Refno 654321987012.",
        "2026-12-12T06:00:00+05:30",
    );
    let o4 = state.ingest_or_patch_alert(&exec, TxnSource::UpiAlert);
    assert_eq!(o4.accepted, 1);
    assert_eq!(state.transactions[0].amount_paise, 24_900);
    assert!(state.transactions[0].is_autopay);
    assert_eq!(state.wallet_balance_paise(), initial_bal - 24_900);
    let r_paid = state
        .reminders
        .iter()
        .find(|r| r.mandate_umn.as_deref() == Some("spot199abc@okhdfcbank"))
        .unwrap();
    assert_eq!(r_paid.status, ReminderStatus::Paid);

    // 5. Paused & Revoked -> Updates status without adding transaction
    let paused = wrap_sms(
        "VM-HDFCBK-S",
        "Your UPI Mandate UMN:spot199abc@okhdfcbank for Spotify India has been paused.",
        "2026-12-13T10:00:00+05:30",
    );
    state.ingest_or_patch_alert(&paused, TxnSource::UpiAlert);
    assert_eq!(
        state
            .reminders
            .iter()
            .find(|r| r.mandate_umn.as_deref() == Some("spot199abc@okhdfcbank"))
            .unwrap()
            .status,
        ReminderStatus::Paused
    );

    let revoked = wrap_sms(
        "VM-HDFCBK-S",
        "Your UPI Mandate UMN:spot199abc@okhdfcbank for Spotify India has been revoked.",
        "2026-12-14T10:00:00+05:30",
    );
    state.ingest_or_patch_alert(&revoked, TxnSource::UpiAlert);
    assert_eq!(
        state
            .reminders
            .iter()
            .find(|r| r.mandate_umn.as_deref() == Some("spot199abc@okhdfcbank"))
            .unwrap()
            .status,
        ReminderStatus::Cancelled
    );
    assert_eq!(state.transactions.len(), initial_txns + 1);
}

#[test]
fn test_groww_and_indian_brokers_outgoing_vs_incoming() {
    let mut state = default_seed_state();
    let start_spend = state.compute_check_in().expense_paise;
    let start_inv = state.compute_check_in().investment_paise;
    let start_inc = state.compute_check_in().income_paise;

    // Outgoing Groww MF SIP -> Investment (isolated from true expense)
    let groww_out = wrap_sms(
        "AX-ICICIT-T",
        "Acct XX401 debited for Rs.5,000.00 on 04-Dec-26; NEXTBILLION / Groww SIP Refno 623456789012.",
        "2026-12-04T09:10:00+05:30",
    );
    state.ingest_or_patch_alert(&groww_out, TxnSource::UpiAlert);
    assert_eq!(state.transactions[0].txn_kind, TxnKind::Investment);
    assert_eq!(state.transactions[0].category, Category::Investment);
    assert!(state.transactions[0].title.contains("Groww"));
    assert_eq!(state.compute_check_in().expense_paise, start_spend);
    assert_eq!(state.compute_check_in().investment_paise, start_inv + 500_000);

    // Incoming Groww withdrawal / payout -> Income (+₹)
    let groww_in = wrap_sms(
        "VM-HDFCBK-S",
        "Your A/C XX9812 is credited with Rs.3,200.00 from NEXTBILLION TECHNOLOGY GROWW Refno 623456789099.",
        "2026-12-04T12:15:00+05:30",
    );
    state.ingest_or_patch_alert(&groww_in, TxnSource::UpiAlert);
    assert_eq!(state.transactions[0].txn_kind, TxnKind::Income);
    assert!(state.transactions[0].title.contains("Groww"));
    assert!(state.transactions[0].title.contains("Payout"));
    assert_eq!(state.compute_check_in().income_paise, start_inc + 320_000);
}

#[test]
fn test_cross_source_phonepe_and_bank_sms_dedup() {
    let mut state = default_seed_state();
    let before = state.transactions.len();

    let phonepe = wrap_upi(
        "PhonePe",
        "Paid ₹480 to Blue Tokai Coffee",
        "Money sent to bluetokai@okhdfcbank",
        "2026-12-04T17:00:00+05:30",
    );
    let bank_sms = wrap_sms(
        "AX-HDFCBK-S",
        "Rs.480.00 debited from A/C XX4123 to VPA bluetokai@okhdfcbank on 04-12-26. Refno 698877665544.",
        "2026-12-04T17:01:30+05:30",
    );
    let o1 = state.ingest_or_patch_alert(&phonepe, TxnSource::UpiAlert);
    let o2 = state.ingest_or_patch_alert(&bank_sms, TxnSource::UpiAlert);
    assert_eq!(o1.accepted, 1);
    assert_eq!(o2.accepted, 0);
    assert_eq!(o2.patched_existing, 1);
    assert_eq!(state.transactions.len(), before + 1);
    assert_eq!(state.transactions[0].utr, "698877665544");
    assert_eq!(state.transactions[0].vpa, "bluetokai@okhdfcbank");
}

#[test]
fn test_smart_local_vendor_learning_tag_and_ai_recall() {
    let mut state = default_seed_state();

    // Two unknown kirana shop alerts on different VPAs sharing phone 9811223344
    let a1 = wrap_upi(
        "GPay",
        "Paid ₹35",
        "Paid ₹35.00 to 9811223344@ybl Ref 601100220033",
        "2026-12-04T11:10:00+05:30",
    );
    let a2 = wrap_upi(
        "PhonePe",
        "Paid ₹20",
        "Paid ₹20.00 to 9811223344@okicici Ref 601100220044",
        "2026-12-04T13:20:00+05:30",
    );
    state.ingest_or_patch_alert(&a1, TxnSource::UpiAlert);
    state.ingest_or_patch_alert(&a2, TxnSource::UpiAlert);
    assert!(state.transactions[0].needs_review);
    assert!(state.transactions[1].needs_review);

    let target_id = state.transactions[1].id.clone();
    let updated = state.resolve_vendor_with_options(
        &target_id,
        "Raju Kirana",
        Category::Food,
        TxnKind::Expense,
        Some("Snacks & Toffees"),
        false,
        true,
    );
    assert_eq!(updated, 2);
    assert_eq!(state.transactions[0].title, "Raju Kirana");
    assert_eq!(state.transactions[1].title, "Raju Kirana");
    assert!(!state.transactions[0].needs_review);

    // Next alert from another UPI handle for same phone auto-identifies immediately
    let a3 = wrap_upi(
        "Paytm",
        "Paid ₹45",
        "Paid ₹45.00 to 9811223344@paytm Ref 601100220055",
        "2026-12-04T18:30:00+05:30",
    );
    state.ingest_or_patch_alert(&a3, TxnSource::UpiAlert);
    assert_eq!(state.transactions[0].title, "Raju Kirana");
    assert!(!state.transactions[0].needs_review);

    // AI Copilot query recalls tagged vendor spend accurately (₹35 + ₹20 + ₹45 = ₹100)
    let ai = run_orchestrator(&mut state, "How much did I spend on toffees?");
    assert!(ai.answer.contains("100"));
    assert!(ai.answer.contains("Raju Kirana"));
}

#[test]
fn test_legacy_bad_rows_auto_repair_and_dedup() {
    let mut state = default_seed_state();
    state.transactions.insert(
        0,
        Transaction {
            id: "legacy_dlt_1".into(),
            title: "Ax-sbipsg-t".into(),
            merchant: "Ax-sbipsg-t".into(),
            vpa: String::new(),
            amount_paise: 1_500_000,
            txn_kind: TxnKind::Expense,
            category: Category::Other,
            source: TxnSource::UpiAlert,
            is_autopay: false,
            is_duplicate_flag: false,
            is_anomaly_flag: false,
            confidence: Confidence::Medium,
            needs_review: false,
            idempotency_key: "legacy_1".into(),
            utr: String::new(),
            occurred_at_ist: "2026-12-03T11:00:00+05:30".into(),
            notes: "Bank SMS · scrubbed on-device".into(),
            brand_key: "upi".into(),
        },
    );
    state.transactions.insert(
        1,
        Transaction {
            id: "legacy_dlt_2".into(),
            title: "Ad-sbipsg-t".into(),
            merchant: "Rs".into(),
            vpa: String::new(),
            amount_paise: 1_500_000,
            txn_kind: TxnKind::Expense,
            category: Category::Other,
            source: TxnSource::UpiAlert,
            is_autopay: false,
            is_duplicate_flag: false,
            is_anomaly_flag: false,
            confidence: Confidence::Medium,
            needs_review: false,
            idempotency_key: "legacy_2".into(),
            utr: String::new(),
            occurred_at_ist: "2026-12-03T11:00:05+05:30".into(),
            notes: "Bank SMS · scrubbed on-device".into(),
            brand_key: "upi".into(),
        },
    );
    state.transactions.insert(
        2,
        Transaction {
            id: "legacy_rev_raw".into(),
            title: "Upi/reversal/889193513186/1411".into(),
            merchant: "Upi/reversal/889193513186/1411".into(),
            vpa: String::new(),
            amount_paise: 100,
            txn_kind: TxnKind::Expense,
            category: Category::Other,
            source: TxnSource::UpiAlert,
            is_autopay: false,
            is_duplicate_flag: false,
            is_anomaly_flag: false,
            confidence: Confidence::Low,
            needs_review: true,
            idempotency_key: "legacy_rev".into(),
            utr: String::new(),
            occurred_at_ist: "2026-12-03T14:15:00+05:30".into(),
            notes: "Bank SMS".into(),
            brand_key: "upi".into(),
        },
    );

    let repaired = state.repair_legacy_alert_titles();
    assert!(repaired);
    // Duplicate DLT row collapsed into one clean "Bank Transfer (SBI)" flagged for review
    assert!(!state.transactions.iter().any(|t| t.id == "legacy_dlt_2"));
    let repaired_sbi = state
        .transactions
        .iter()
        .find(|t| t.id == "legacy_dlt_1")
        .unwrap();
    assert_eq!(repaired_sbi.title, "Bank Transfer (SBI)");
    assert!(repaired_sbi.needs_review);

    // Raw reversal repaired to Income + ₹1.00 + UTR extracted
    let repaired_rev = state
        .transactions
        .iter()
        .find(|t| t.id == "legacy_rev_raw")
        .unwrap();
    assert_eq!(repaired_rev.title, "UPI Reversal · Refund");
    assert_eq!(repaired_rev.txn_kind, TxnKind::Income);
    assert_eq!(repaired_rev.utr, "889193513186");
}

#[test]
fn test_60_plus_indian_sms_corpus_banks_and_antispam() {
    struct Case<'a> {
        name: &'a str,
        sender: &'a str,
        body: &'a str,
        expected_accept: bool,
        expected_kind: Option<TxnKind>,
        expected_amount_paise: Option<i64>,
        title_must_contain: Option<&'a str>,
        must_review: Option<bool>,
    }

    let cases: &[Case] = &[
        // --- 1..20: SBI, HDFC, ICICI, Axis, Kotak ---
        Case {
            name: "SBI trf to merchant",
            sender: "AX-SBIPSG-T",
            body: "Dear UPI user A/C X0504 debited by 245.00 on date 04Dec26 trf to VISHAL MEGA MART Refno 633811223344.",
            expected_accept: true,
            expected_kind: Some(TxnKind::Expense),
            expected_amount_paise: Some(24_500),
            title_must_contain: Some("Vishal Mega Mart"),
            must_review: Some(false),
        },
        Case {
            name: "SBI ATM withdrawal",
            sender: "AD-SBIATM-S",
            body: "Your A/C X0504 debited by Rs.2000.00 for ATM cash withdrawn at MG ROAD on 04-12-26 Ref 633800001122.",
            expected_accept: true,
            expected_kind: Some(TxnKind::Expense),
            expected_amount_paise: Some(200_000),
            title_must_contain: Some("ATM Cash Withdrawal"),
            must_review: Some(true),
        },
        Case {
            name: "HDFC UPI Swiggy",
            sender: "VM-HDFCBK-S",
            body: "Rs.349.00 debited from HDFC Bank A/c XX4123 to VPA swiggy@axisbank (Swiggy) RefNo 611122223333.",
            expected_accept: true,
            expected_kind: Some(TxnKind::Expense),
            expected_amount_paise: Some(34_900),
            title_must_contain: Some("Swiggy"),
            must_review: Some(false),
        },
        Case {
            name: "HDFC Credit Card spend",
            sender: "JX-HDFCCC-T",
            body: "Spent Rs.1,899.00 on HDFC Bank Credit Card ending 8821 at Amazon India on 04-12-2026.",
            expected_accept: true,
            expected_kind: Some(TxnKind::Expense),
            expected_amount_paise: Some(189_900),
            title_must_contain: Some("Amazon"),
            must_review: Some(false),
        },
        Case {
            name: "HDFC unnamed Credit Card spend",
            sender: "JX-HDFCCC-T",
            body: "Rs.650.00 spent on HDFC Bank Credit Card ending 8821 on 04-12-2026. Avl limit Rs.95,000.",
            expected_accept: true,
            expected_kind: Some(TxnKind::Expense),
            expected_amount_paise: Some(65_000),
            title_must_contain: Some("Card Spend"),
            must_review: Some(true),
        },
        Case {
            name: "ICICI Info UPI Uber",
            sender: "VK-ICICIT-T",
            body: "ICICI Bank Acct XX789 debited for Rs 215.00 on 04-Dec-26; Info: UPI/612233445566/Uber India. Avl Bal Rs 18,000.00.",
            expected_accept: true,
            expected_kind: Some(TxnKind::Expense),
            expected_amount_paise: Some(21_500),
            title_must_contain: Some("Uber"),
            must_review: Some(false),
        },
        Case {
            name: "ICICI NEFT Salary",
            sender: "VM-ICICIB-S",
            body: "Acct XX789 credited with Rs 85,000.00 via NEFT*ICIC0000393*CMS3461768763*TECHCORP INDIA SALARY.",
            expected_accept: true,
            expected_kind: Some(TxnKind::Income),
            expected_amount_paise: Some(8_500_000),
            title_must_contain: Some("Techcorp"),
            must_review: Some(false),
        },
        Case {
            name: "Axis Bank Zomato",
            sender: "JM-AXISBK-T",
            body: "INR 410.00 debited from A/c no. XX9012 on 04-12-26 towards Zomato Ref 633855667788.",
            expected_accept: true,
            expected_kind: Some(TxnKind::Expense),
            expected_amount_paise: Some(41_000),
            title_must_contain: Some("Zomato"),
            must_review: Some(false),
        },
        Case {
            name: "Axis Bank Electricity Bill",
            sender: "AD-AXISBK-S",
            body: "Rs.1,640.00 debited from Axis Bank A/c XX9012 towards BESCOM Electricity Bill Ref 633855667799.",
            expected_accept: true,
            expected_kind: Some(TxnKind::Expense),
            expected_amount_paise: Some(164_000),
            title_must_contain: Some("BESCOM"),
            must_review: Some(false),
        },
        Case {
            name: "Kotak Bank UPI Blue Tokai",
            sender: "BP-KOTAKB-S",
            body: "Sent Rs.280.00 from Kotak Bank AC X6789 to bluetokai@okicici Ref 644455556666.",
            expected_accept: true,
            expected_kind: Some(TxnKind::Expense),
            expected_amount_paise: Some(28_000),
            title_must_contain: Some("Blue Tokai"),
            must_review: Some(false),
        },
        // --- 11..25: PNB, BOB, Canara, IDFC, IndusInd, Yes, Federal, Payments Banks ---
        Case {
            name: "PNB UPI Debit",
            sender: "AX-PNBSMS-S",
            body: "Your A/c X4411 is debited by Rs.120.00 via UPI to apollo@ybl Ref 655112233445.",
            expected_accept: true,
            expected_kind: Some(TxnKind::Expense),
            expected_amount_paise: Some(12_000),
            title_must_contain: Some("Apollo"),
            must_review: Some(false),
        },
        Case {
            name: "BOB Blinkit",
            sender: "JK-BOBSMS-S",
            body: "Rs.540.00 debited from BOB A/c XX3210 on 04-12-2026 towards Blinkit Refno 655112233446.",
            expected_accept: true,
            expected_kind: Some(TxnKind::Expense),
            expected_amount_paise: Some(54_000),
            title_must_contain: Some("Blinkit"),
            must_review: Some(false),
        },
        Case {
            name: "Canara Bank Zepto",
            sender: "AD-CNRBNK-S",
            body: "An amount of INR 310.00 has been debited from A/c XX1122 for Zepto UPI Ref 655112233447.",
            expected_accept: true,
            expected_kind: Some(TxnKind::Expense),
            expected_amount_paise: Some(31_000),
            title_must_contain: Some("Zepto"),
            must_review: Some(false),
        },
        Case {
            name: "IDFC First Flipkart",
            sender: "VM-IDFCFB-T",
            body: "Your IDFC FIRST Bank A/c XX9900 debited with INR 1,499.00 on 04-12-26 at Flipkart. UTR 655112233448.",
            expected_accept: true,
            expected_kind: Some(TxnKind::Expense),
            expected_amount_paise: Some(149_900),
            title_must_contain: Some("Flipkart"),
            must_review: Some(false),
        },
        Case {
            name: "IndusInd Airtel",
            sender: "AX-INDUSB-S",
            body: "A/c XX6677 debited by Rs.799.00 towards Airtel Prepaid Recharge UTR 655112233449.",
            expected_accept: true,
            expected_kind: Some(TxnKind::Expense),
            expected_amount_paise: Some(79_900),
            title_must_contain: Some("Airtel"),
            must_review: Some(false),
        },
        Case {
            name: "Yes Bank Domino's",
            sender: "VK-YESBNK-S",
            body: "INR 599.00 spent at Dominos Pizza on Yes Bank Card ending 4455 on 04-12-26.",
            expected_accept: true,
            expected_kind: Some(TxnKind::Expense),
            expected_amount_paise: Some(59_900),
            title_must_contain: Some("Domino"),
            must_review: Some(false),
        },
        Case {
            name: "Federal Bank JioFiber",
            sender: "AD-FEDBNK-S",
            body: "Your Federal Bank A/c XX3344 debited for Rs.999.00 towards JioFiber UTR 655112233450.",
            expected_accept: true,
            expected_kind: Some(TxnKind::Expense),
            expected_amount_paise: Some(99_900),
            title_must_contain: Some("JioFiber"),
            must_review: Some(false),
        },
        Case {
            name: "Airtel Payments Bank Metro",
            sender: "VM-AIRBNK-S",
            body: "Rs.60.00 debited from Airtel Payments Bank A/c for Delhi Metro Refno 655112233451.",
            expected_accept: true,
            expected_kind: Some(TxnKind::Expense),
            expected_amount_paise: Some(6_000),
            title_must_contain: Some("Delhi Metro"),
            must_review: Some(false),
        },
        Case {
            name: "IPPB Indian Post UPI",
            sender: "AD-IPPB-S",
            body: "Your IPPB A/c XX5566 debited by Rs.150.00 to Rapido Ref 655112233452.",
            expected_accept: true,
            expected_kind: Some(TxnKind::Expense),
            expected_amount_paise: Some(15_000),
            title_must_contain: Some("Rapido"),
            must_review: Some(false),
        },
        Case {
            name: "Paytm Payments Bank Starbucks",
            sender: "AX-PAYTMB-T",
            body: "Rs.360.00 paid from Paytm Bank A/c to starbucks@paytm Ref 655112233453.",
            expected_accept: true,
            expected_kind: Some(TxnKind::Expense),
            expected_amount_paise: Some(36_000),
            title_must_contain: Some("Starbucks"),
            must_review: Some(false),
        },
        // --- 21..35: Credits, Refunds, Dividends, Interest, Investments ---
        Case {
            name: "Savings Interest Credit",
            sender: "VM-HDFCBK-S",
            body: "Your A/c XX4123 is credited with Rs.312.50 towards SBINT savings interest credit.",
            expected_accept: true,
            expected_kind: Some(TxnKind::Income),
            expected_amount_paise: Some(31_250),
            title_must_contain: Some("Interest"),
            must_review: Some(false),
        },
        Case {
            name: "Income Tax Refund",
            sender: "AD-SBIINB-S",
            body: "Your A/c X0504 credited with Rs.4,250.00 towards ITD TAX REFUND UTR 655112233454.",
            expected_accept: true,
            expected_kind: Some(TxnKind::Income),
            expected_amount_paise: Some(425_000),
            title_must_contain: Some("Income Tax Refund"),
            must_review: Some(false),
        },
        Case {
            name: "Dividend Credit",
            sender: "VK-ICICIB-S",
            body: "Acct XX789 credited by Rs.840.00 ACHCr Deepak Nitrite FNLDIV Ref 655112233455.",
            expected_accept: true,
            expected_kind: Some(TxnKind::Income),
            expected_amount_paise: Some(84_000),
            title_must_contain: Some("Dividend"),
            must_review: Some(false),
        },
        Case {
            name: "Genuine Cashback Credit",
            sender: "VM-HDFCBK-S",
            body: "Your HDFC Bank A/c XX4123 is credited with Rs.50.00 cashback via UPI UTR 655112233456.",
            expected_accept: true,
            expected_kind: Some(TxnKind::Income),
            expected_amount_paise: Some(5_000),
            title_must_contain: Some("Cashback"),
            must_review: Some(false),
        },
        Case {
            name: "Amazon Order Refund",
            sender: "VK-ICICIT-T",
            body: "Acct XX789 credited with Rs.1,199.00 for refund from Amazon India UTR 655112233457.",
            expected_accept: true,
            expected_kind: Some(TxnKind::Income),
            expected_amount_paise: Some(119_900),
            title_must_contain: Some("UPI Reversal"),
            must_review: Some(false),
        },
        Case {
            name: "Zerodha Kite Outgoing Investment",
            sender: "AX-HDFCBK-S",
            body: "Rs.10,000.00 debited from A/c XX4123 to ICCL Zerodha Coin SIP UTR 655112233458.",
            expected_accept: true,
            expected_kind: Some(TxnKind::Investment),
            expected_amount_paise: Some(1_000_000),
            title_must_contain: Some("Zerodha"),
            must_review: Some(false),
        },
        Case {
            name: "Zerodha Payout Incoming Credit",
            sender: "VM-HDFCBK-S",
            body: "Your A/c XX4123 is credited with Rs.4,500.00 from Zerodha Broking Ref 655112233459.",
            expected_accept: true,
            expected_kind: Some(TxnKind::Income),
            expected_amount_paise: Some(450_000),
            title_must_contain: Some("Zerodha"),
            must_review: Some(false),
        },
        Case {
            name: "Groww iccl-groww Investment",
            sender: "AD-AXISBK-S",
            body: "Rs.2,500.00 debited from A/c XX9012 to iccl-groww@hdfcbank UTR 655112233460.",
            expected_accept: true,
            expected_kind: Some(TxnKind::Investment),
            expected_amount_paise: Some(250_000),
            title_must_contain: Some("Groww"),
            must_review: Some(false),
        },
        Case {
            name: "Upstox Investment",
            sender: "AX-ICICIT-S",
            body: "Acct XX789 debited Rs.1,500.00 towards Upstox Securities UTR 655112233461.",
            expected_accept: true,
            expected_kind: Some(TxnKind::Investment),
            expected_amount_paise: Some(150_000),
            title_must_contain: Some("Upstox"),
            must_review: Some(false),
        },
        Case {
            name: "Angel One Investment",
            sender: "VK-HDFCBK-S",
            body: "Rs.3,000.00 debited from A/c XX4123 to Angel One Ltd UTR 655112233462.",
            expected_accept: true,
            expected_kind: Some(TxnKind::Investment),
            expected_amount_paise: Some(300_000),
            title_must_contain: Some("Angel One"),
            must_review: Some(false),
        },
        Case {
            name: "Kuvera SIP",
            sender: "BP-KOTAKB-S",
            body: "Rs.2,000.00 debited from Kotak AC X6789 towards Kuvera SIP Ref 655112233463.",
            expected_accept: true,
            expected_kind: Some(TxnKind::Investment),
            expected_amount_paise: Some(200_000),
            title_must_contain: Some("Kuvera"),
            must_review: Some(false),
        },
        Case {
            name: "INDmoney Investment",
            sender: "AX-SBIPSG-T",
            body: "Your A/C X0504 debited Rs.5,000.00 trf to INDmoney Refno 655112233464.",
            expected_accept: true,
            expected_kind: Some(TxnKind::Investment),
            expected_amount_paise: Some(500_000),
            title_must_contain: Some("INDmoney"),
            must_review: Some(false),
        },
        Case {
            name: "NPS Contribution",
            sender: "AD-HDFCBK-S",
            body: "Rs.5,000.00 debited from A/c XX4123 towards NPS Tier 1 Contribution Ref 655112233465.",
            expected_accept: true,
            expected_kind: Some(TxnKind::Investment),
            expected_amount_paise: Some(500_000),
            title_must_contain: Some("NPS"),
            must_review: Some(false),
        },
        Case {
            name: "PPF Contribution",
            sender: "AX-SBIINB-S",
            body: "Your A/C X0504 debited by Rs.1,500.00 towards PPF account Refno 655112233466.",
            expected_accept: true,
            expected_kind: Some(TxnKind::Investment),
            expected_amount_paise: Some(150_000),
            title_must_contain: Some("PPF"),
            must_review: Some(false),
        },
        Case {
            name: "Self transfer own account",
            sender: "VM-HDFCBK-S",
            body: "Rs.10,000.00 debited from A/c XX4123 for Self Transfer to Own Account XX9812 Ref 655112233467.",
            expected_accept: true,
            expected_kind: Some(TxnKind::SelfTransfer),
            expected_amount_paise: Some(1_000_000),
            title_must_contain: Some("Own Account"),
            must_review: Some(false),
        },
        // --- 36..49: Everyday Indian Merchants, Fuels, Pharmacies, Streaming ---
        Case {
            name: "DMart Groceries",
            sender: "VM-ICICIT-T",
            body: "ICICI Acct XX789 debited Rs.1,240.00 at DMart Avenue Supermarts on 04-12-26.",
            expected_accept: true,
            expected_kind: Some(TxnKind::Expense),
            expected_amount_paise: Some(124_000),
            title_must_contain: Some("DMart"),
            must_review: Some(false),
        },
        Case {
            name: "PharmEasy Medical",
            sender: "AX-HDFCBK-S",
            body: "Rs.485.00 debited from A/c XX4123 towards PharmEasy Refno 655112233468.",
            expected_accept: true,
            expected_kind: Some(TxnKind::Expense),
            expected_amount_paise: Some(48_500),
            title_must_contain: Some("PharmEasy"),
            must_review: Some(false),
        },
        Case {
            name: "Tata 1mg Medical",
            sender: "JM-AXISBK-T",
            body: "INR 620.00 debited from A/c XX9012 to Tata 1mg Refno 655112233469.",
            expected_accept: true,
            expected_kind: Some(TxnKind::Expense),
            expected_amount_paise: Some(62_000),
            title_must_contain: Some("1mg"),
            must_review: Some(false),
        },
        Case {
            name: "HPCL Petrol",
            sender: "AD-SBIPSG-T",
            body: "Your A/C X0504 debited Rs.1,000.00 trf to HPCL PETROL PUMP Refno 655112233470.",
            expected_accept: true,
            expected_kind: Some(TxnKind::Expense),
            expected_amount_paise: Some(100_000),
            title_must_contain: Some("Fuel"),
            must_review: Some(false),
        },
        Case {
            name: "FASTag Toll",
            sender: "VK-ICICIT-T",
            body: "Rs.135.00 debited from ICICI FASTag Wallet at Kherki Daula Toll Ref 655112233471.",
            expected_accept: true,
            expected_kind: Some(TxnKind::Expense),
            expected_amount_paise: Some(13_500),
            title_must_contain: Some("FASTag"),
            must_review: Some(false),
        },
        Case {
            name: "IRCTC Train Booking",
            sender: "VM-HDFCBK-S",
            body: "Rs.1,420.00 debited from A/c XX4123 towards IRCTC Rail Ticketing Ref 655112233472.",
            expected_accept: true,
            expected_kind: Some(TxnKind::Expense),
            expected_amount_paise: Some(142_000),
            title_must_contain: Some("IRCTC"),
            must_review: Some(false),
        },
        Case {
            name: "IndiGo Flight",
            sender: "AX-ICICIT-T",
            body: "Acct XX789 debited Rs.5,400.00 towards IndiGo Airlines UTR 655112233473.",
            expected_accept: true,
            expected_kind: Some(TxnKind::Expense),
            expected_amount_paise: Some(540_000),
            title_must_contain: Some("Indigo"),
            must_review: Some(false),
        },
        Case {
            name: "YouTube Premium Autopay",
            sender: "VM-HDFCBK-S",
            body: "Rs.149.00 debited from A/c XX4123 towards YouTube Premium UPI Mandate UTR 655112233474.",
            expected_accept: true,
            expected_kind: Some(TxnKind::Expense),
            expected_amount_paise: Some(14_900),
            title_must_contain: Some("YouTube"),
            must_review: Some(false),
        },
        Case {
            name: "Netflix Autopay",
            sender: "AX-AXISBK-S",
            body: "Rs.649.00 debited from A/c XX9012 towards Netflix Entertainment Refno 655112233475.",
            expected_accept: true,
            expected_kind: Some(TxnKind::Expense),
            expected_amount_paise: Some(64_900),
            title_must_contain: Some("Netflix"),
            must_review: Some(false),
        },
        Case {
            name: "BookMyShow Tickets",
            sender: "BP-KOTAKB-S",
            body: "Sent Rs.780.00 from Kotak AC X6789 to BookMyShow Ref 655112233476.",
            expected_accept: true,
            expected_kind: Some(TxnKind::Expense),
            expected_amount_paise: Some(78_000),
            title_must_contain: Some("BookMyShow"),
            must_review: Some(false),
        },
        Case {
            name: "ChatGPT OpenAI Subscription",
            sender: "VM-HDFCBK-S",
            body: "Rs.1,999.00 spent on HDFC Card ending 8821 at OpenAI ChatGPT on 04-12-26.",
            expected_accept: true,
            expected_kind: Some(TxnKind::Expense),
            expected_amount_paise: Some(199_900),
            title_must_contain: Some("ChatGPT"),
            must_review: Some(false),
        },
        Case {
            name: "Cryptic PaytmQR needs review",
            sender: "AX-SBIPSG-T",
            body: "Your A/C X0504 debited Rs.30.00 to paytmqr281005050101abc@paytm Refno 655112233477.",
            expected_accept: true,
            expected_kind: Some(TxnKind::Expense),
            expected_amount_paise: Some(3_000),
            title_must_contain: None,
            must_review: Some(true),
        },
        Case {
            name: "HDFC Generic unnamed UPI needs review",
            sender: "VM-HDFCBK-S",
            body: "Dear Customer, Your HDFC Bank A/c XX4123 is debited for Rs.2,200.00 via UPI on 04-12-26. Ref 655112233478.",
            expected_accept: true,
            expected_kind: Some(TxnKind::Expense),
            expected_amount_paise: Some(220_000),
            title_must_contain: Some("Bank Transfer (HDFC)"),
            must_review: Some(true),
        },
        Case {
            name: "P2P Linked Mobile Credit Person",
            sender: "AD-SBIINB-S",
            body: "Your A/C X0504 is credited by Rs.1,200.00 on 04-12-26 by a/c linked to mobile XXXXXX9988-ROHAN SHARMA (IMPS Ref# 655112233479).",
            expected_accept: true,
            expected_kind: Some(TxnKind::Income),
            expected_amount_paise: Some(120_000),
            title_must_contain: Some("Rohan Sharma"),
            must_review: Some(false),
        },
        // --- 50..62: Anti-Spam, OTP, Loan Bait, Collect Requests, -P & Numeric Senders ---
        Case {
            name: "Block DLT -P promo sender",
            sender: "AD-CREDPT-P",
            body: "Your A/C X0504 debited by Rs.500.00 reward unlocked.",
            expected_accept: false,
            expected_kind: None,
            expected_amount_paise: None,
            title_must_contain: None,
            must_review: None,
        },
        Case {
            name: "Block 6-digit numeric promo sender",
            sender: "650123",
            body: "Rs.5000 debited? Check your bonus offer now on UPI!",
            expected_accept: false,
            expected_kind: None,
            expected_amount_paise: None,
            title_must_contain: None,
            must_review: None,
        },
        Case {
            name: "Block OTP message",
            sender: "AX-HDFCBK-T",
            body: "654321 is your OTP for Rs.4,999.00 txn on HDFC Card. Do not share with anyone.",
            expected_accept: false,
            expected_kind: None,
            expected_amount_paise: None,
            title_must_contain: None,
            must_review: None,
        },
        Case {
            name: "Block Verification code OTP",
            sender: "VM-SBIINB-S",
            body: "Your verification code for Rs.10,000.00 transfer is 998811. Valid for 5 min.",
            expected_accept: false,
            expected_kind: None,
            expected_amount_paise: None,
            title_must_contain: None,
            must_review: None,
        },
        Case {
            name: "Block Loan bait spam",
            sender: "AX-BAJAJF-S",
            body: "Pre-approved instant loan of Rs.5,00,000 ready for disbursal to your A/c! Apply now.",
            expected_accept: false,
            expected_kind: None,
            expected_amount_paise: None,
            title_must_contain: None,
            must_review: None,
        },
        Case {
            name: "Block UPI collect request",
            sender: "AX-SBIUPI-S",
            body: "Ramesh Kumar has requested Rs.1,500.00 from your UPI ID via SBI.",
            expected_accept: false,
            expected_kind: None,
            expected_amount_paise: None,
            title_must_contain: None,
            must_review: None,
        },
        Case {
            name: "Block Failed transaction",
            sender: "VM-HDFCBK-S",
            body: "Your UPI txn of Rs.450.00 from A/c XX4123 failed due to insufficient balance.",
            expected_accept: false,
            expected_kind: None,
            expected_amount_paise: None,
            title_must_contain: None,
            must_review: None,
        },
        Case {
            name: "Block Declined transaction",
            sender: "JX-HDFCCC-T",
            body: "Rs.2,500.00 on Credit Card ending 8821 was declined at Flipkart.",
            expected_accept: false,
            expected_kind: None,
            expected_amount_paise: None,
            title_must_contain: None,
            must_review: None,
        },
        Case {
            name: "Block Phishing URL",
            sender: "567678",
            body: "Your A/C credited Rs.1,000.00! Click here https://bit.ly/claim-now",
            expected_accept: false,
            expected_kind: None,
            expected_amount_paise: None,
            title_must_contain: None,
            must_review: None,
        },
        Case {
            name: "Block KYC fake alert",
            sender: "9988776655",
            body: "Dear customer A/C blocked! KYC update mandatory for Rs.10,000 balance.",
            expected_accept: false,
            expected_kind: None,
            expected_amount_paise: None,
            title_must_contain: None,
            must_review: None,
        },
        Case {
            name: "Block Promo Cashback bait",
            sender: "VK-PAYTMP-S",
            body: "Win assured Rs.500 cashback on your next UPI payment! Claim now.",
            expected_accept: false,
            expected_kind: None,
            expected_amount_paise: None,
            title_must_contain: None,
            must_review: None,
        },
        Case {
            name: "Block Pure Available Balance statement",
            sender: "AX-SBIINB-S",
            body: "Available balance in your SBI A/C X0504 as on 04-12-26 is Rs.22,400.00.",
            expected_accept: false,
            expected_kind: None,
            expected_amount_paise: None,
            title_must_contain: None,
            must_review: None,
        },
    ];

    assert!(cases.len() >= 60, "Corpus must have at least 60 cases (got {})", cases.len());

    let mut state = default_seed_state();
    state.merchant_mappings.clear();
    state.reference_now_ist = "2026-12-04T19:45:00+05:30".into();

    for (idx, c) in cases.iter().enumerate() {
        let payload = wrap_sms(c.sender, c.body, "2026-12-04T12:00:00+05:30");
        let parsed = parse_upi_or_sms_alert(&payload, &state.merchant_mappings, &state.reference_now_ist);
        if c.expected_accept {
            let p = parsed.unwrap_or_else(|e| panic!("Case #{idx} ({}) failed: {:?}", c.name, e));
            assert!(
                !is_dlt_header(&p.title),
                "Case #{idx} ({}) leaked DLT header into title '{}'",
                c.name,
                p.title
            );
            assert!(
                !p.title.eq_ignore_ascii_case("rs"),
                "Case #{idx} ({}) leaked 'Rs' into title",
                c.name
            );
            if let Some(exp_kind) = c.expected_kind {
                assert_eq!(p.txn_kind, exp_kind, "Case #{idx} ({}) txn_kind mismatch", c.name);
            }
            if let Some(exp_amt) = c.expected_amount_paise {
                assert_eq!(p.amount_paise, exp_amt, "Case #{idx} ({}) amount mismatch", c.name);
            }
            if let Some(sub) = c.title_must_contain {
                assert!(
                    p.title.to_ascii_lowercase().contains(&sub.to_ascii_lowercase()),
                    "Case #{idx} ({}) expected title containing '{sub}', got '{}'",
                    c.name,
                    p.title
                );
            }
            if let Some(rev) = c.must_review {
                assert_eq!(p.needs_review, rev, "Case #{idx} ({}) needs_review mismatch (title='{}')", c.name, p.title);
            }
        } else {
            assert!(
                parsed.is_err(),
                "Case #{idx} ({}) should have been blocked, got: {:?}",
                c.name,
                parsed
            );
        }
    }
}
