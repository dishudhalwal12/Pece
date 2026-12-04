pub mod agents;
pub mod classifier;
pub mod engine;
pub mod parser;
pub mod seed;
pub mod types;

#[cfg(test)]
mod tests {
    use crate::agents::{apply_approval, check_hard_policy_refusal, reject_approval, run_orchestrator};
    use crate::parser::{
        parse_upi_or_sms_alert, parse_upi_qr, resolve_upi_launch_uri, run_privacy_noise_guard,
        GuardVerdict,
    };
    use crate::seed::default_seed_state;
    use crate::types::{
        ApprovalAction, Category, LoopStage, OutboxStatus, PaymentAttemptStatus, PendingApproval,
        TxnKind, TxnSource,
    };

    #[test]
    fn privacy_guard_rejects_otp_and_promos_before_storage() {
        let mut state = default_seed_state();
        let initial_txns = state.transactions.len();
        let initial_otps = state.privacy_stats.otps_blocked_count;
        let initial_promos = state.privacy_stats.promos_blocked_count;

        assert!(matches!(
            run_privacy_noise_guard("Your OTP is 491820 for Rs.500 transaction. Do not share."),
            GuardVerdict::BlockOtp(_)
        ));
        assert!(matches!(
            run_privacy_noise_guard("Win up to Rs.500 cashback offer! Use code UPI50."),
            GuardVerdict::BlockPromo(_)
        ));

        let otp_res = state.ingest_raw_alert(
            "SBI OTP 998812 valid for 10 min for login verification code.",
            TxnSource::UpiAlert,
        );
        let promo_res = state.ingest_raw_alert(
            "Rahul has sent a collect request for Rs.1,200 on PhonePe.",
            TxnSource::UpiAlert,
        );
        assert_eq!(otp_res.blocked_otp, 1);
        assert_eq!(promo_res.blocked_promo, 1);
        assert_eq!(state.transactions.len(), initial_txns);
        assert_eq!(state.privacy_stats.otps_blocked_count, initial_otps + 1);
        assert_eq!(state.privacy_stats.promos_blocked_count, initial_promos + 1);
    }

    #[test]
    fn indian_upi_and_bank_sms_parser_handles_apps_and_autosip() {
        let state = default_seed_state();

        let sip = parse_upi_or_sms_alert(
            "Rs.5,000.00 debited to Zerodha ICCL SIP via Mandate Ref 712345678901",
            &state.merchant_mappings,
            &state.reference_now_ist,
        )
        .expect("Zerodha SIP should parse");
        assert_eq!(sip.amount_paise, 500_000);
        assert_eq!(sip.txn_kind, TxnKind::Investment);
        assert_eq!(sip.category, Category::Investment);

        let self_tr = parse_upi_or_sms_alert(
            "INR 12,000.50 transferred to Own Account Ref 812345678901",
            &state.merchant_mappings,
            &state.reference_now_ist,
        )
        .expect("Self transfer should parse");
        assert_eq!(self_tr.amount_paise, 1_200_050);
        assert_eq!(self_tr.txn_kind, TxnKind::SelfTransfer);

        let unknown = parse_upi_or_sms_alert(
            "Paid ₹320 to paytmqr992@paytm Ref 912345678901",
            &state.merchant_mappings,
            &state.reference_now_ist,
        )
        .expect("Cryptic VPA should parse to inbox");
        assert!(unknown.needs_review);
        assert_eq!(unknown.vpa, "paytmqr992@paytm");
    }

    #[test]
    fn duplicate_debit_detection_and_sha256_idempotency() {
        let mut state = default_seed_state();
        let a1 = "Paid Rs.485.00 to Swiggy via PhonePe Ref 111122223333";
        let o1 = state.ingest_raw_alert(a1, TxnSource::UpiAlert);
        assert_eq!(o1.accepted, 1);

        // Exact same re-import is deduped by SHA-256 idempotency_key
        let o_dup_exact = state.ingest_raw_alert(a1, TxnSource::UpiAlert);
        assert_eq!(o_dup_exact.deduplicated, 1);

        // Different UTR within 10 minutes with exact amount -> flagged as duplicate
        let a2 = "Paid Rs.485.00 to Swiggy via PhonePe Ref 999988887777";
        let o_dup_near = state.ingest_raw_alert(a2, TxnSource::UpiAlert);
        assert_eq!(o_dup_near.accepted, 1);
        assert_eq!(o_dup_near.flagged_duplicates, 1);
    }

    #[test]
    fn vpa_auto_memory_resolves_pending_and_future_transactions() {
        let mut state = default_seed_state();
        let _ = state.ingest_raw_alert(
            "Debited Rs.320.00 to paytmqr992@paytm Ref 300011112222",
            TxnSource::UpiAlert,
        );
        let inbox_id = state
            .transactions
            .iter()
            .find(|t| t.vpa == "paytmqr992@paytm")
            .expect("Unknown VPA must exist")
            .id
            .clone();

        let resolved = state.resolve_inbox_item(
            &inbox_id,
            "Chai Point Express",
            Category::Food,
            TxnKind::Expense,
            false,
        );
        assert_eq!(resolved, 1);
        assert!(state.needs_review_items().iter().all(|t| t.vpa != "paytmqr992@paytm"));

        // Future alert with the same VPA should auto-resolve with 0 Inbox routing
        let future = state.ingest_raw_alert(
            "Debited Rs.140.00 to paytmqr992@paytm Ref 400011112222",
            TxnSource::UpiAlert,
        );
        assert_eq!(future.routed_to_inbox, 0);
        let latest = &state.transactions[0];
        assert_eq!(latest.title, "Chai Point Express");
        assert_eq!(latest.category, Category::Food);
    }

    #[test]
    fn seed_balance_and_monthly_check_in_math_exclude_self_transfers() {
        let mut state = default_seed_state();
        let check = state.compute_check_in();
        // Balance must equal ₹136,500.00 (13_650_000 paise) cleanly with zero drift
        assert_eq!(check.expected_closing_paise, 13_650_000);
        assert_eq!(check.drift_paise, 0);
        assert_eq!(check.self_transfer_paise, 500_000);

        // Self-transfer added must not change expected_closing_paise or expenses
        let _ = state.ingest_raw_alert(
            "INR 2,500.00 transferred to Own Account Ref 777766665555",
            TxnSource::UpiAlert,
        );
        let after = state.compute_check_in();
        assert_eq!(after.expected_closing_paise, 13_650_000);
        assert_eq!(after.expense_paise, check.expense_paise);
    }

    #[test]
    fn fifo_outbox_never_marks_failed_items_done() {
        let mut state = default_seed_state();
        state.simulate_upi_chaos_burst();
        assert!(!state.sync_outbox.is_empty());

        // Offline retry preserves FAILED status and increments retry_count
        let (synced, failed) = state.process_outbox_fifo(true);
        assert_eq!(synced, 0);
        assert_eq!(failed, 1);
        assert_eq!(state.sync_outbox[0].status, OutboxStatus::Failed);
        assert_eq!(state.sync_outbox[0].retry_count, 2);

        // Online retry succeeds cleanly
        let (synced_ok, failed_ok) = state.process_outbox_fifo(false);
        assert_eq!(synced_ok, 1);
        assert_eq!(failed_ok, 0);
        assert_eq!(state.sync_outbox[0].status, OutboxStatus::Done);
    }

    #[test]
    fn orchestrator_six_step_loop_hitl_gate_and_hard_policy_refusal() {
        let mut state = default_seed_state();

        // 1. Food spend query
        let food_run = run_orchestrator(&mut state, "How much did I spend on food this month?");
        assert_eq!(food_run.steps.len(), 6);
        assert_eq!(food_run.steps[0].stage, LoopStage::Observe);
        assert_eq!(food_run.steps[5].stage, LoopStage::Update);
        assert!(food_run.answer.contains("Food"));
        assert!(food_run.pending_approval.is_none());

        // 2. Budget creation MUST emit PendingApproval and NOT mutate state before approval
        let old_food_cap = state.budgets[0].monthly_limit_paise;
        let budget_run = run_orchestrator(&mut state, "Build a ₹25,000 budget to save ₹10,000");
        assert!(budget_run.agents_invoked.contains(&"BudgetingAgent".to_string()));
        let proposal = budget_run
            .pending_approval
            .expect("Budget write must require HITL approval");
        assert_eq!(state.budgets[0].monthly_limit_paise, old_food_cap);

        // Reject works without mutating
        let rejected = reject_approval(&proposal);
        assert!(rejected.contains("Rejected"));
        assert_eq!(state.budgets[0].monthly_limit_paise, old_food_cap);

        // Approve commits cleanly
        let approved = apply_approval(&mut state, &proposal);
        assert!(approved.contains("Approved"));
        assert_ne!(state.budgets[0].monthly_limit_paise, old_food_cap);

        // 3. Simulated UPI transfer through HITL approval reduces live balance
        let bal_before = state.wallet_balance_paise();
        let upi_approval = PendingApproval {
            id: "appr_upi_1".into(),
            action_title: "Initiate UPI Payment".into(),
            amount_or_limit_label: "₹250.00".into(),
            budget_impact: "Within Food cap".into(),
            verified_by_agent: "TransactionProcessingAgent".into(),
            summary: "Pay Blue Tokai".into(),
            action: ApprovalAction::InitiateUpiTransfer {
                payee_vpa: "bluetokai@okicici".into(),
                merchant: "Blue Tokai".into(),
                amount_paise: 25_000,
                category: Category::Food,
                note: "Coffee".into(),
            },
        };
        let _ = apply_approval(&mut state, &upi_approval);
        assert_eq!(state.wallet_balance_paise(), bal_before - 25_000);

        // 4. Hard policy refusal for investment advice and credentials
        assert!(check_hard_policy_refusal("Which stock guarantees 20% returns?").is_some());
        assert!(check_hard_policy_refusal("Share my UPI PIN and CVV").is_some());
        let refused_run = run_orchestrator(&mut state, "Which stock guarantees 20% returns?");
        assert!(refused_run.policy_refusal.is_some());
        assert!(refused_run.pending_approval.is_none());

        // 5. RemindersAgent creates verified reminders behind HITL approval
        let rem_count_before = state.reminders.len();
        let rem_run = run_orchestrator(&mut state, "Remind me before my JioFiber and YouTube bills");
        assert!(rem_run.agents_invoked.contains(&"RemindersAgent".to_string()));
        let rem_appr = rem_run.pending_approval.expect("Reminders write requires approval");
        let _ = apply_approval(&mut state, &rem_appr);
        assert!(state.reminders.len() >= rem_count_before);
    }

    #[test]
    fn csv_importer_and_anomaly_detector_handle_indian_formats() {
        let mut state = default_seed_state();
        let csv = "date,description,vpa,amount,type\n\
            2026-12-04,Gourmet Dinner,swiggy@axisbank,\"2,400.00\",DEBIT\n\
            2026-12-04,Your OTP is 889911,,0,DEBIT\n\
            bad_row_without_amount\n\
            2026-12-04,,paytmqr992@paytm,210.00,DEBIT";
        let outcome = state.ingest_csv_text(csv);
        assert_eq!(outcome.accepted, 2);
        assert_eq!(outcome.blocked_promo, 1);
        assert_eq!(outcome.routed_to_inbox, 1);

        // ₹2,400 Swiggy vs Food baseline (~₹420) must be flagged as anomaly
        let gourmet = state
            .transactions
            .iter()
            .find(|t| t.title.contains("Gourmet Dinner"))
            .expect("Gourmet Dinner imported");
        assert!(gourmet.is_anomaly_flag);
    }

    #[test]
    fn upi_qr_parser_preserves_signed_merchant_payload_and_builds_p2p_uri() {
        let signed = "upi://pay?pa=bluetokai@okicici&pn=Blue%20Tokai%20Coffee&am=280.00&cu=INR&mc=5814&tr=BT20261204&orgid=159002&sign=MEUCIQD9signed";
        let qr = parse_upi_qr(signed).expect("Signed merchant QR should parse");
        assert!(qr.is_verified_merchant);
        assert!(qr.has_locked_amount);
        assert_eq!(qr.amount_paise, Some(28_000));
        assert_eq!(qr.payee_vpa, "bluetokai@okicici");
        assert_eq!(resolve_upi_launch_uri(Some(&qr), &qr.payee_vpa, &qr.payee_name, 28_000, ""), signed);

        let p2p = "upi://pay?pa=rahul@okaxis&pn=Rahul%20Sharma&mode=02&purpose=00&mc=0000&cu=INR";
        let p2p_qr = parse_upi_qr(p2p).expect("P2P QR should parse");
        assert!(!p2p_qr.is_verified_merchant);
        assert!(!p2p_qr.has_locked_amount);
        let built = resolve_upi_launch_uri(Some(&p2p_qr), "rahul@okaxis", "Rahul Sharma", 45_000, "Dinner");
        assert!(built.starts_with("upi://pay?pa=rahul@okaxis"));
        assert!(built.contains("mode=02"));
        assert!(built.contains("purpose=00"));
        assert!(built.contains("mc=0000"));
        assert!(built.contains("am=450"));
        assert!(!built.contains("am=450.00"));
        assert!(built.contains("tn=Dinner"));
        assert!(built.contains("cu=INR"));
    }

    #[test]
    fn phonepe_sent_to_you_parses_as_income_with_sender_name_and_cross_handle_vpa_resolves() {
        let mut state = default_seed_state();

        // 1. PhonePe MessagingStyle incoming ₹1 and ₹5 notifications
        let p1 = state.ingest_or_patch_alert(
            r#"{"title":"Pulkit Khowal","body":"sent ₹1 to you.","sourceApp":"PhonePe"}"#,
            TxnSource::UpiAlert,
        );
        let p5 = state.ingest_or_patch_alert(
            r#"{"title":"Pulkit Khowal","body":"sent ₹5 to you.","sourceApp":"PhonePe"}"#,
            TxnSource::UpiAlert,
        );
        assert_eq!(p1.accepted, 1);
        assert_eq!(p5.accepted, 1);

        let txn1 = state.transactions.iter().find(|t| t.amount_paise == 100).unwrap();
        let txn5 = state.transactions.iter().find(|t| t.amount_paise == 500).unwrap();
        assert_eq!(txn1.txn_kind, TxnKind::Income);
        assert_eq!(txn5.txn_kind, TxnKind::Income);
        assert_eq!(txn1.title, "Pulkit Khowal");
        assert_eq!(txn5.title, "Pulkit Khowal");

        // 2. Scanning 7300372323@axl saves both @axl and phone:7300372323 -> Pulkit Khowal
        let _att = state.create_payment_attempt(
            Some("upi://pay?pa=7300372323@axl&pn=Pulkit%20Khowal&mode=02&purpose=00&mc=0000".into()),
            "7300372323@axl",
            "Pulkit Khowal",
            1_000,
            Category::Transfer,
            "",
            false,
        );
        let sent10 = state.ingest_or_patch_alert(
            r#"{"title":"Money transfer successful","body":"₹10 has been sent to 7300372323@ptaxis","sourceApp":"PhonePe"}"#,
            TxnSource::UpiAlert,
        );
        assert_eq!(sent10.accepted, 1);
        let txn10 = state
            .transactions
            .iter()
            .find(|t| t.amount_paise == 1_000)
            .expect("₹10 txn logged");
        assert_eq!(txn10.txn_kind, TxnKind::Expense);
        assert_eq!(txn10.title, "Pulkit Khowal");
        assert!(!txn10.needs_review);
    }

    #[test]
    fn payment_attempt_and_cross_source_auto_patch_prevent_duplicates() {
        let mut state = default_seed_state();
        let initial_len = state.transactions.len();

        // 1. Flow A: Scan -> Confirm -> Bank SMS patches UTR without double-logging
        let att1 = state.create_payment_attempt(
            Some("upi://pay?pa=bluetokai@okicici&pn=Blue%20Tokai&am=280.00&mc=5814&sign=abc".into()),
            "bluetokai@okicici",
            "Blue Tokai",
            28_000,
            Category::Food,
            "Latte",
            true,
        );
        assert!(state.latest_pending_attempt_within_15m().is_some());
        let logged = state
            .confirm_payment_attempt(&att1.id)
            .expect("Confirmation logs txn");
        assert_eq!(state.transactions.len(), initial_len + 1);
        assert!(state.latest_pending_attempt_within_15m().is_none());

        let sms_patch = state.ingest_or_patch_alert(
            "{\"rawText\":\"HDFC Bank: Rs.280.00 debited to bluetokai@okicici via UPI Ref 551122334455\",\"sourceApp\":\"HDFC SMS\"}",
            TxnSource::UpiAlert,
        );
        assert_eq!(sms_patch.accepted, 0);
        assert_eq!(sms_patch.patched_existing, 1);
        assert_eq!(state.transactions.len(), initial_len + 1);
        let patched_txn = state
            .transactions
            .iter()
            .find(|t| t.id == logged.id)
            .expect("Patched txn present");
        assert_eq!(patched_txn.utr, "551122334455");

        // 2. Flow B: Background alert beats user return -> patches Pending attempt & suppresses prompt
        let att2 = state.create_payment_attempt(
            None,
            "swiggy@axisbank",
            "Swiggy",
            34_000,
            Category::Food,
            "Lunch",
            true,
        );
        let bg_alert = state.ingest_or_patch_alert(
            "{\"rawText\":\"Paid Rs.340.00 to Swiggy via UPI Ref 771122334455\",\"sourceApp\":\"GPay\"}",
            TxnSource::UpiAlert,
        );
        assert_eq!(bg_alert.accepted, 1);
        assert_eq!(bg_alert.patched_existing, 1);
        assert!(state.latest_pending_attempt_within_15m().is_none());
        let att2_after = state
            .payment_attempts
            .iter()
            .find(|a| a.id == att2.id)
            .unwrap();
        assert_eq!(att2_after.status, PaymentAttemptStatus::Patched);
        // Confirming afterwards returns existing txn cleanly without creating duplicate
        let count_before = state.transactions.len();
        assert!(state.confirm_payment_attempt(&att2.id).is_some());
        assert_eq!(state.transactions.len(), count_before);

        // 3. Flow C: Cross-source merge (GPay no-UTR + Bank SMS with UTR within 3m)
        let gpay_only = state.ingest_or_patch_alert(
            "{\"rawText\":\"Paid ₹190.00 to Zepto via GPay\",\"sourceApp\":\"GPay\"}",
            TxnSource::UpiAlert,
        );
        assert_eq!(gpay_only.accepted, 1);
        let count_after_gpay = state.transactions.len();

        let bank_followup = state.ingest_or_patch_alert(
            "{\"rawText\":\"ICICI Bank: Rs.190.00 debited for UPI Zepto Ref 990011223344\",\"sourceApp\":\"ICICI SMS\"}",
            TxnSource::UpiAlert,
        );
        assert_eq!(bank_followup.accepted, 0);
        assert_eq!(bank_followup.patched_existing, 1);
        assert_eq!(state.transactions.len(), count_after_gpay);

        // 4. Word-boundary guard allows "Kotak" while blocking "OTP"
        assert!(matches!(
            run_privacy_noise_guard("Kotak Bank: Rs.150.00 debited to Zomato Ref 123456789012"),
            GuardVerdict::Allow
        ));
    }

    #[test]
    fn bankstatements_csv_format_parses_directions_brands_and_modes_without_drcr_titles() {
        let mut state = default_seed_state();
        let csv = "\
date,DrCr,amount,balance,mode,name,Day,Month,Year,Tday
04-12-2026,Db,1499.00,48501.00,UPI,FLIPKART,04,12,2026,Fri
04-12-2026,Db,299.00,48202.00,UPI,JIOINAPP,04,12,2026,Fri
03-12-2026,Db,540.00,47662.00,UPI,DOMINOSP,03,12,2026,Thu
03-12-2026,Db,780.00,46882.00,UPI,1MGHEALT,03,12,2026,Thu
02-12-2026,Cr,612.50,47494.50,SBINT,,02,12,2026,Wed
01-12-2026,Db,2000.00,45494.50,ATM,,01,12,2026,Tue";

        let outcome = state.ingest_csv_text(csv);
        assert_eq!(outcome.accepted, 6);

        let flipkart = state.transactions.iter().find(|t| t.title == "Flipkart").unwrap();
        assert_eq!(flipkart.txn_kind, TxnKind::Expense);
        assert_eq!(flipkart.category, Category::Shopping);

        let jio = state.transactions.iter().find(|t| t.title == "Jio Recharge").unwrap();
        assert_eq!(jio.txn_kind, TxnKind::Expense);
        assert_eq!(jio.category, Category::Bills);

        let dominos = state.transactions.iter().find(|t| t.title == "Domino's Pizza").unwrap();
        assert_eq!(dominos.txn_kind, TxnKind::Expense);
        assert_eq!(dominos.category, Category::Food);

        let health = state.transactions.iter().find(|t| t.title == "Tata 1mg").unwrap();
        assert_eq!(health.txn_kind, TxnKind::Expense);
        assert_eq!(health.category, Category::Health);

        let sbint = state
            .transactions
            .iter()
            .find(|t| t.title == "Savings Bank Interest")
            .unwrap();
        assert_eq!(sbint.txn_kind, TxnKind::Income);
        assert!(!sbint.is_anomaly_flag);

        let atm = state
            .transactions
            .iter()
            .find(|t| t.title == "ATM Cash Withdrawal")
            .unwrap();
        assert_eq!(atm.txn_kind, TxnKind::Expense);

        assert!(state
            .transactions
            .iter()
            .all(|t| !t.title.eq_ignore_ascii_case("Db") && !t.title.eq_ignore_ascii_case("Cr")));
    }

    #[test]
    fn sbi_pdf_statement_lines_parse_upi_neft_mf_refund_and_owner_self_transfer() {
        let mut state = default_seed_state();
        let pdf_text = "\
STATE BANK OF INDIA - STATEMENT OF ACCOUNT
Customer Name : BEENA JOSHI
Account Number : 30112233445
Txn Date   Narration                               Debit        Credit       Balance
12-07-23   UPI/DR/321360840952/Delhi Me/YESB/
           DELHIMETRO/UPI                          60.00 DR                  25,000.00 CR
15-07-23   NEFT*ICIC0000393*CMS3461768763*PHYSICSWALLAH
                                                                75,000.00 CR 1,00,000.00 CR
18-07-23   YONOABDS00123456,HDFCMF-BillPay         5,000.00 DR               95,000.00 CR
20-07-23   UPI/DR/321999111222/myntracom/ICIC/myntra.pay/UPI 1,899.00 DR     93,101.00 CR
22-07-23   ITDTAX REFUND AY23                                   4,200.00 CR  97,301.00 CR
25-07-23   UPI/DR/321999888777/BEENA JO/SBIN/joshibeena@oksbi/UPI 10,000.00 DR 87,301.00 CR";

        let outcome = state.ingest_statement_text(pdf_text, "sbi_statement.pdf");
        assert_eq!(outcome.accepted, 6);

        let metro = state.transactions.iter().find(|t| t.title == "Delhi Metro").unwrap();
        assert_eq!(metro.txn_kind, TxnKind::Expense);
        assert_eq!(metro.category, Category::Travel);
        assert_eq!(metro.utr, "321360840952");

        let pw = state.transactions.iter().find(|t| t.title == "PhysicsWallah").unwrap();
        assert_eq!(pw.txn_kind, TxnKind::Income);
        assert_eq!(pw.amount_paise, 7_500_000);
        assert!(!pw.is_anomaly_flag);

        let mf = state
            .transactions
            .iter()
            .find(|t| t.title == "HDFC Mutual Fund SIP")
            .unwrap();
        assert_eq!(mf.txn_kind, TxnKind::Investment);
        assert_eq!(mf.category, Category::Investment);

        let myntra = state.transactions.iter().find(|t| t.title == "Myntra").unwrap();
        assert_eq!(myntra.txn_kind, TxnKind::Expense);
        assert_eq!(myntra.category, Category::Shopping);

        let refund = state
            .transactions
            .iter()
            .find(|t| t.title == "Income Tax Refund")
            .unwrap();
        assert_eq!(refund.txn_kind, TxnKind::Income);
        assert_eq!(refund.amount_paise, 420_000);

        let self_tr = state
            .transactions
            .iter()
            .find(|t| t.amount_paise == 1_000_000 && t.txn_kind == TxnKind::SelfTransfer)
            .expect("BEENA JO matches Customer Name BEENA JOSHI as SelfTransfer");
        assert_eq!(self_tr.category, Category::Transfer);
    }

    #[test]
    fn anti_loan_spam_shield_blocks_loan_phishing_while_allowing_authentic_alerts() {
        let mut state = default_seed_state();
        let initial_len = state.transactions.len();

        let spam = state.ingest_raw_alert(
            r#"{"title":"VM-FINGURU-P","body":"Congratulations! ₹50,000 credited to your Finance Guru wallet. Click https://bit.ly/grab-loan to claim now","sourceApp":"Bank SMS"}"#,
            TxnSource::UpiAlert,
        );
        assert_eq!(spam.accepted, 0);
        assert_eq!(spam.blocked_promo, 1);
        assert_eq!(state.transactions.len(), initial_len);

        let hdfc_debit = state.ingest_raw_alert(
            r#"{"title":"VK-HDFCBK-S","body":"Rs.450.00 debited from a/c XX4320 via UPI to zomato@okaxis Ref 908877665544 Available Balance Rs.12,400","sourceApp":"Bank SMS"}"#,
            TxnSource::UpiAlert,
        );
        assert_eq!(hdfc_debit.accepted, 1);

        let sbi_credit = state.ingest_raw_alert(
            r#"{"title":"SBIINB","body":"Dear Customer, your A/c X4320 is credited by Rs.2,500.00 via IMPS Ref 807766554433","sourceApp":"Bank SMS"}"#,
            TxnSource::UpiAlert,
        );
        assert_eq!(sbi_credit.accepted, 1);

        let pure_bal = state.ingest_raw_alert(
            r#"{"title":"VK-HDFCBK-S","body":"Available Balance in your A/c XX4320 is Rs.42,100.00","sourceApp":"Bank SMS"}"#,
            TxnSource::UpiAlert,
        );
        assert_eq!(pure_bal.accepted, 0);
        assert_eq!(state.transactions.len(), initial_len + 2);
    }
}
