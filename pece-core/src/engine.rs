use crate::parser::{
    infer_category_and_brand, parse_csv_statement, parse_upi_or_sms_alert,
    parsed_alert_to_transaction, sha256_hex, GuardVerdict,
};
use crate::types::{
    BudgetUsage, Category, CheckInSummary, Confidence, CopilotState, IngestOutcome,
    MerchantMapping, OutboxItem, OutboxStatus, PeriodWindow, Transaction, TxnKind, TxnSource,
};

pub fn parse_ist_minutes(ts: &str) -> Option<i64> {
    // Expects "YYYY-MM-DDTHH:MM..."
    if ts.len() < 16 {
        return None;
    }
    let y: i64 = ts.get(0..4)?.parse().ok()?;
    let m: i64 = ts.get(5..7)?.parse().ok()?;
    let d: i64 = ts.get(8..10)?.parse().ok()?;
    let hh: i64 = ts.get(11..13)?.parse().ok()?;
    let mm: i64 = ts.get(14..16)?.parse().ok()?;
    let days = days_from_civil(y, m, d);
    Some(days * 1440 + hh * 60 + mm)
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = y - if m <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

impl CopilotState {
    pub fn current_month_prefix(&self) -> &str {
        self.reference_now_ist.get(0..7).unwrap_or("2026-12")
    }

    pub fn today_date_prefix(&self) -> &str {
        self.reference_now_ist.get(0..10).unwrap_or("2026-12-04")
    }

    pub fn compute_check_in(&self) -> CheckInSummary {
        let month = self.current_month_prefix();
        let mut income_paise = 0i64;
        let mut expense_paise = 0i64;
        let mut investment_paise = 0i64;
        let mut self_transfer_paise = 0i64;

        for t in &self.transactions {
            if !t.occurred_at_ist.starts_with(month) {
                continue;
            }
            match t.txn_kind {
                TxnKind::Income => income_paise += t.amount_paise,
                TxnKind::Expense => expense_paise += t.amount_paise,
                TxnKind::Investment => investment_paise += t.amount_paise,
                TxnKind::SelfTransfer => self_transfer_paise += t.amount_paise,
            }
        }

        let expected_closing_paise = self.settings.opening_balance_paise + income_paise
            - expense_paise
            - investment_paise;
        let drift_paise = self.settings.actual_bank_balance_paise - expected_closing_paise;

        CheckInSummary {
            opening_balance_paise: self.settings.opening_balance_paise,
            income_paise,
            expense_paise,
            investment_paise,
            self_transfer_paise,
            expected_closing_paise,
            actual_bank_balance_paise: self.settings.actual_bank_balance_paise,
            drift_paise,
            is_locked: self.settings.reconciled_month_locked,
        }
    }

    pub fn wallet_balance_paise(&self) -> i64 {
        self.compute_check_in().expected_closing_paise
    }

    pub fn spend_for_period(&self, period: PeriodWindow) -> (i64, usize) {
        let now_min = parse_ist_minutes(&self.reference_now_ist).unwrap_or(0);
        let today = self.today_date_prefix();
        let month = self.current_month_prefix();

        let mut total = 0i64;
        let mut count = 0usize;
        for t in &self.transactions {
            if t.txn_kind != TxnKind::Expense {
                continue;
            }
            let in_window = match period {
                PeriodWindow::Day => t.occurred_at_ist.starts_with(today),
                PeriodWindow::Week => parse_ist_minutes(&t.occurred_at_ist)
                    .map(|m| now_min - m >= 0 && now_min - m <= 7 * 1440)
                    .unwrap_or(false),
                PeriodWindow::Month => t.occurred_at_ist.starts_with(month),
            };
            if in_window {
                total += t.amount_paise;
                count += 1;
            }
        }
        (total, count)
    }

    pub fn category_spend_month(&self, category: Category) -> i64 {
        let month = self.current_month_prefix();
        self.transactions
            .iter()
            .filter(|t| {
                t.txn_kind == TxnKind::Expense
                    && t.category == category
                    && t.occurred_at_ist.starts_with(month)
            })
            .map(|t| t.amount_paise)
            .sum()
    }

    pub fn compute_budget_usage(&self) -> Vec<BudgetUsage> {
        self.budgets
            .iter()
            .map(|b| {
                let spent = self.category_spend_month(b.category);
                let pct = if b.monthly_limit_paise > 0 {
                    (spent as f64 / b.monthly_limit_paise as f64) * 100.0
                } else {
                    0.0
                };
                BudgetUsage {
                    category: b.category,
                    spent_paise: spent,
                    limit_paise: b.monthly_limit_paise,
                    pct,
                    threshold_80: pct >= 80.0,
                    threshold_95: pct >= 95.0,
                    goal_note: b.goal_note.clone(),
                }
            })
            .collect()
    }

    pub fn refresh_budget_alert_flags(&mut self) {
        let usages = self.compute_budget_usage();
        for b in &mut self.budgets {
            if let Some(u) = usages.iter().find(|u| u.category == b.category) {
                if u.threshold_80 {
                    b.alert_80_sent = true;
                }
                if u.threshold_95 {
                    b.alert_95_sent = true;
                }
            }
        }
    }

    pub fn needs_review_items(&self) -> Vec<&Transaction> {
        self.transactions.iter().filter(|t| t.needs_review).collect()
    }

    pub fn flagged_items(&self) -> Vec<&Transaction> {
        self.transactions
            .iter()
            .filter(|t| t.is_duplicate_flag || t.is_anomaly_flag)
            .collect()
    }

    pub fn has_idempotency_key(&self, key: &str) -> bool {
        self.transactions.iter().any(|t| t.idempotency_key == key)
    }

    pub fn is_near_duplicate(&self, candidate: &Transaction) -> bool {
        if candidate.txn_kind != TxnKind::Expense {
            return false;
        }
        let Some(cand_min) = parse_ist_minutes(&candidate.occurred_at_ist) else {
            return false;
        };
        let cand_m = candidate.merchant.trim().to_ascii_lowercase();
        self.transactions.iter().any(|existing| {
            existing.idempotency_key != candidate.idempotency_key
                && existing.txn_kind == TxnKind::Expense
                && existing.amount_paise == candidate.amount_paise
                && existing.merchant.trim().to_ascii_lowercase() == cand_m
                && parse_ist_minutes(&existing.occurred_at_ist)
                    .map(|em| (cand_min - em).abs() <= 10)
                    .unwrap_or(false)
        })
    }

    pub fn is_amount_anomaly(&self, candidate: &Transaction) -> bool {
        if candidate.txn_kind != TxnKind::Expense {
            return false;
        }
        let samples: Vec<i64> = self
            .transactions
            .iter()
            .filter(|t| {
                t.txn_kind == TxnKind::Expense
                    && t.category == candidate.category
                    && t.id != candidate.id
            })
            .map(|t| t.amount_paise)
            .collect();
        if samples.is_empty() {
            return candidate.amount_paise >= 350_000;
        }
        let avg = samples.iter().sum::<i64>() as f64 / samples.len() as f64;
        (candidate.amount_paise as f64) > (avg * 1.8) && candidate.amount_paise >= 150_000
    }

    fn insert_checked_transaction(&mut self, mut txn: Transaction) -> (bool, bool, bool) {
        if self.has_idempotency_key(&txn.idempotency_key) {
            return (false, false, false);
        }
        if self.is_near_duplicate(&txn) {
            txn.is_duplicate_flag = true;
            if !txn.notes.contains("Duplicate") {
                txn.notes = format!("{} · Possible duplicate within 10m", txn.notes);
            }
        }
        if self.is_amount_anomaly(&txn) {
            txn.is_anomaly_flag = true;
        }
        let was_dup = txn.is_duplicate_flag;
        let was_review = txn.needs_review;
        self.transactions.insert(0, txn);
        self.refresh_budget_alert_flags();
        (true, was_dup, was_review)
    }

    pub fn ingest_raw_alert(&mut self, raw_input: &str, source: TxnSource) -> IngestOutcome {
        match parse_upi_or_sms_alert(raw_input, &self.merchant_mappings, &self.reference_now_ist) {
            Err(GuardVerdict::BlockOtp(reason)) => {
                self.privacy_stats.otps_blocked_count += 1;
                IngestOutcome {
                    accepted: 0,
                    blocked_otp: 1,
                    blocked_promo: 0,
                    deduplicated: 0,
                    flagged_duplicates: 0,
                    routed_to_inbox: 0,
                    isolated_investments: 0,
                    isolated_transfers: 0,
                    message: format!("Privacy Guard: {reason}."),
                }
            }
            Err(GuardVerdict::BlockPromo(reason)) => {
                self.privacy_stats.promos_blocked_count += 1;
                IngestOutcome {
                    accepted: 0,
                    blocked_otp: 0,
                    blocked_promo: 1,
                    deduplicated: 0,
                    flagged_duplicates: 0,
                    routed_to_inbox: 0,
                    isolated_investments: 0,
                    isolated_transfers: 0,
                    message: format!("Noise Guard: {reason}."),
                }
            }
            Err(GuardVerdict::BlockNonTransaction(reason)) => IngestOutcome {
                accepted: 0,
                blocked_otp: 0,
                blocked_promo: 0,
                deduplicated: 0,
                flagged_duplicates: 0,
                routed_to_inbox: 0,
                isolated_investments: 0,
                isolated_transfers: 0,
                message: format!("Ignored: {reason}."),
            },
            Err(GuardVerdict::Allow) => unreachable!("Allow cannot be returned as Err"),
            Ok(parsed) => {
                let kind = parsed.txn_kind;
                let txn = parsed_alert_to_transaction(parsed, source, self.transactions.len() + 1);
                let title = txn.title.clone();
                let (added, was_dup, was_review) = self.insert_checked_transaction(txn);
                if !added {
                    return IngestOutcome {
                        accepted: 0,
                        blocked_otp: 0,
                        blocked_promo: 0,
                        deduplicated: 1,
                        flagged_duplicates: 0,
                        routed_to_inbox: 0,
                        isolated_investments: 0,
                        isolated_transfers: 0,
                        message: "Duplicate import skipped cleanly (SHA-256 idempotency).".into(),
                    };
                }
                let mut msg = if was_dup {
                    format!("Imported '{title}' — flagged as possible duplicate.")
                } else if was_review {
                    format!("Unknown VPA '{title}' routed to Receipt Inbox.")
                } else if kind == TxnKind::Investment {
                    format!("Auto-SIP '{title}' isolated as Investment.")
                } else if kind == TxnKind::SelfTransfer {
                    format!("Self-transfer '{title}' isolated from spend.")
                } else {
                    format!("Imported '{title}' cleanly.")
                };
                if !msg.ends_with('.') {
                    msg.push('.');
                }
                IngestOutcome {
                    accepted: 1,
                    blocked_otp: 0,
                    blocked_promo: 0,
                    deduplicated: 0,
                    flagged_duplicates: usize::from(was_dup),
                    routed_to_inbox: usize::from(was_review),
                    isolated_investments: usize::from(kind == TxnKind::Investment),
                    isolated_transfers: usize::from(kind == TxnKind::SelfTransfer),
                    message: msg,
                }
            }
        }
    }

    pub fn ingest_csv_text(&mut self, csv_text: &str) -> IngestOutcome {
        let (rows, skipped_noise, malformed) =
            parse_csv_statement(csv_text, &self.merchant_mappings, &self.reference_now_ist);
        self.privacy_stats.promos_blocked_count += skipped_noise as u32;

        let mut accepted = 0usize;
        let mut deduplicated = 0usize;
        let mut flagged_duplicates = 0usize;
        let mut routed_to_inbox = 0usize;
        let mut isolated_investments = 0usize;
        let mut isolated_transfers = 0usize;

        for parsed in rows {
            let kind = parsed.txn_kind;
            let txn =
                parsed_alert_to_transaction(parsed, TxnSource::Csv, self.transactions.len() + 1);
            let (added, was_dup, was_review) = self.insert_checked_transaction(txn);
            if added {
                accepted += 1;
                if was_dup {
                    flagged_duplicates += 1;
                }
                if was_review {
                    routed_to_inbox += 1;
                }
                if kind == TxnKind::Investment {
                    isolated_investments += 1;
                }
                if kind == TxnKind::SelfTransfer {
                    isolated_transfers += 1;
                }
            } else {
                deduplicated += 1;
            }
        }

        IngestOutcome {
            accepted,
            blocked_otp: 0,
            blocked_promo: skipped_noise,
            deduplicated,
            flagged_duplicates,
            routed_to_inbox,
            isolated_investments,
            isolated_transfers,
            message: format!(
                "CSV imported: {accepted} added, {routed_to_inbox} inbox, {deduplicated} deduped, {malformed} skipped."
            ),
        }
    }

    pub fn add_manual_transaction(
        &mut self,
        title: &str,
        amount_paise: i64,
        category: Category,
        txn_kind: TxnKind,
        is_autopay: bool,
    ) -> Option<Transaction> {
        if amount_paise <= 0 || title.trim().is_empty() {
            return None;
        }
        let clean_title = title.trim().to_string();
        let (_, brand_key, _) = infer_category_and_brand(&clean_title, "", "", txn_kind);
        let idx = self.transactions.len() + 1;
        let idem = sha256_hex(&format!(
            "manual:{clean_title}:{amount_paise}:{idx}:{}",
            self.reference_now_ist
        ));
        let txn = Transaction {
            id: format!("txn_manual_{idx}_{}", &idem[..6]),
            title: clean_title.clone(),
            merchant: clean_title,
            vpa: String::new(),
            amount_paise,
            txn_kind,
            category,
            source: TxnSource::Manual,
            is_autopay,
            is_duplicate_flag: false,
            is_anomaly_flag: false,
            confidence: Confidence::High,
            needs_review: false,
            idempotency_key: idem,
            occurred_at_ist: self.reference_now_ist.clone(),
            notes: "Manual entry".into(),
            brand_key,
        };
        self.insert_checked_transaction(txn.clone());
        Some(txn)
    }

    /// Demo trigger: injects duplicate Swiggy ₹485 debit, unknown VPA paytmqr992@paytm ₹320,
    /// Zerodha ₹5,000 SIP, and 1 failed FIFO outbox event (plus an OTP blocked event).
    pub fn simulate_upi_chaos_burst(&mut self) -> IngestOutcome {
        let mut outcome = IngestOutcome {
            accepted: 0,
            blocked_otp: 0,
            blocked_promo: 0,
            deduplicated: 0,
            flagged_duplicates: 0,
            routed_to_inbox: 0,
            isolated_investments: 0,
            isolated_transfers: 0,
            message: String::new(),
        };

        // 1. OTP noise intercepted before parsing/storage
        let otp = self.ingest_raw_alert(
            "HDFC Bank: 482910 is your OTP to verify card. Do not share this code.",
            TxnSource::SimulatedUpi,
        );
        outcome.blocked_otp += otp.blocked_otp;

        // 2. Duplicate Swiggy ₹485 debit (6 minutes after Yesterday's ₹485 Swiggy order, different UTR)
        let dup_swiggy = self.ingest_raw_alert(
            "{\"rawText\":\"Paid Rs.485.00 to Swiggy via UPI Ref 419823765112\",\"sourceApp\":\"PhonePe\",\"timestamp\":\"2026-12-03T20:31:00+05:30\"}",
            TxnSource::SimulatedUpi,
        );
        outcome.accepted += dup_swiggy.accepted;
        outcome.flagged_duplicates += dup_swiggy.flagged_duplicates;

        // 3. Unknown VPA routed to Receipt Inbox
        let unknown_vpa = self.ingest_raw_alert(
            "{\"rawText\":\"Debited Rs.320.00 to paytmqr992@paytm Ref 519082341199\",\"sourceApp\":\"GPay\",\"timestamp\":\"2026-12-04T19:42:00+05:30\"}",
            TxnSource::SimulatedUpi,
        );
        outcome.accepted += unknown_vpa.accepted;
        outcome.routed_to_inbox += unknown_vpa.routed_to_inbox;

        // 4. Zerodha ₹5,000 Auto-SIP isolated as INVESTMENT
        let zerodha_sip = self.ingest_raw_alert(
            "{\"rawText\":\"Rs.5,000.00 debited to ICCL Zerodha SIP via Mandate Ref 612398451002\",\"sourceApp\":\"HDFC SMS\",\"timestamp\":\"2026-12-04T19:43:00+05:30\"}",
            TxnSource::SimulatedUpi,
        );
        outcome.accepted += zerodha_sip.accepted;
        outcome.isolated_investments += zerodha_sip.isolated_investments;

        // 5. Simulated failed sync item preserved safely in FIFO outbox (never lost)
        let outbox_id = format!("outbox_sim_{}", self.sync_outbox.len() + 1);
        if !self.sync_outbox.iter().any(|o| o.id == outbox_id) {
            self.sync_outbox.push(OutboxItem {
                id: outbox_id,
                payload_json: r#"{"event":"zerodha_sip_sync","amount_paise":500000,"vpa":"iccl.zerodha@hdfcbank"}"#.into(),
                status: OutboxStatus::Failed,
                retry_count: 1,
                last_error: "Simulated network timeout — preserved in FIFO outbox".into(),
                created_at: self.reference_now_ist.clone(),
            });
        }

        outcome.message = format!(
            "Chaos Burst: {} dup flagged · {} Inbox VPA · {} SIP split · 1 Outbox queued · {} OTP blocked",
            outcome.flagged_duplicates,
            outcome.routed_to_inbox,
            outcome.isolated_investments,
            outcome.blocked_otp
        );
        outcome
    }

    /// Teaches VPA Auto-Memory and retroactively resolves matching pending Inbox transactions.
    pub fn resolve_inbox_item(
        &mut self,
        txn_id: &str,
        display_title: &str,
        category: Category,
        txn_kind: TxnKind,
        is_autopay: bool,
    ) -> usize {
        let clean_title = display_title.trim();
        if clean_title.is_empty() {
            return 0;
        }
        let Some(target_vpa_or_key) = self
            .transactions
            .iter()
            .find(|t| t.id == txn_id)
            .map(|t| {
                if !t.vpa.trim().is_empty() {
                    t.vpa.to_ascii_lowercase()
                } else {
                    t.merchant.to_ascii_lowercase()
                }
            })
        else {
            return 0;
        };

        let (_, brand_key, _) =
            infer_category_and_brand(clean_title, &target_vpa_or_key, "", txn_kind);

        if let Some(existing) = self
            .merchant_mappings
            .iter_mut()
            .find(|m| m.vpa_or_key.eq_ignore_ascii_case(&target_vpa_or_key))
        {
            existing.display_title = clean_title.to_string();
            existing.category = category;
            existing.txn_kind = txn_kind;
            existing.is_autopay = is_autopay;
            existing.updated_at = self.reference_now_ist.clone();
        } else {
            self.merchant_mappings.push(MerchantMapping {
                vpa_or_key: target_vpa_or_key.clone(),
                display_title: clean_title.to_string(),
                category,
                txn_kind,
                is_autopay,
                updated_at: self.reference_now_ist.clone(),
            });
        }

        let mut updated = 0usize;
        for t in &mut self.transactions {
            let matches_key = (!t.vpa.is_empty() && t.vpa.eq_ignore_ascii_case(&target_vpa_or_key))
                || t.merchant.eq_ignore_ascii_case(&target_vpa_or_key);
            if t.id == txn_id || (t.needs_review && matches_key) {
                t.title = clean_title.to_string();
                t.merchant = clean_title.to_string();
                t.category = category;
                t.txn_kind = txn_kind;
                t.is_autopay = is_autopay;
                t.brand_key = brand_key.clone();
                t.confidence = Confidence::High;
                t.needs_review = false;
                updated += 1;
            }
        }
        self.refresh_budget_alert_flags();
        updated
    }

    pub fn dismiss_duplicate_flag(&mut self, txn_id: &str) -> bool {
        if let Some(t) = self.transactions.iter_mut().find(|t| t.id == txn_id) {
            t.is_duplicate_flag = false;
            t.is_anomaly_flag = false;
            return true;
        }
        false
    }

    pub fn set_actual_bank_balance(&mut self, actual_paise: i64, lock_month: bool) -> CheckInSummary {
        self.settings.actual_bank_balance_paise = actual_paise.max(0);
        self.settings.reconciled_month_locked = lock_month;
        self.compute_check_in()
    }

    pub fn mark_reminder_paid(&mut self, reminder_id: &str) -> bool {
        use crate::types::ReminderStatus;
        if let Some(r) = self.reminders.iter_mut().find(|r| r.id == reminder_id) {
            r.status = match r.status {
                ReminderStatus::Paid => ReminderStatus::Verified,
                _ => ReminderStatus::Paid,
            };
            return true;
        }
        false
    }

    /// Simulates FIFO outbox flush: fails gracefully when `simulate_offline` is true
    /// (incrementing `retry_count` and preserving status=Failed — NEVER marking Done),
    /// and marks items Done sequentially when online.
    pub fn process_outbox_fifo(&mut self, simulate_offline: bool) -> (usize, usize) {
        let mut synced = 0usize;
        let mut failed = 0usize;
        for item in &mut self.sync_outbox {
            if item.status == OutboxStatus::Done {
                continue;
            }
            if simulate_offline {
                item.status = OutboxStatus::Failed;
                item.retry_count += 1;
                item.last_error = "Offline — retained safely in FIFO queue".into();
                failed += 1;
                // Strict FIFO ordering stops at first head-of-line failure
                break;
            } else {
                item.status = OutboxStatus::Retrying;
                item.retry_count += 1;
                item.status = OutboxStatus::Done;
                item.last_error.clear();
                synced += 1;
            }
        }
        (synced, failed)
    }
}
