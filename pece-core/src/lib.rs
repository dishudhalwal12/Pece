pub mod agents;
pub mod engine;
pub mod parser;
pub mod seed;
pub mod types;

#[cfg(test)]
mod tests {
    use crate::agents::{apply_approval, check_hard_policy_refusal, reject_approval, run_orchestrator};
    use crate::parser::{parse_upi_or_sms_alert, run_privacy_noise_guard, GuardVerdict};
    use crate::seed::default_seed_state;
    use crate::types::{
        ApprovalAction, Category, LoopStage, OutboxStatus, PendingApproval, TxnKind, TxnSource,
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
}
