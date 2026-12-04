use crate::parser::{
    extract_indian_phone_from_vpa, extract_utr_reference, infer_category_and_brand, is_dlt_header,
    is_placeholder_counterparty, parse_alert_or_mandate, parse_statement_document,
    parsed_alert_to_transaction, sha256_hex, AlertParseOutcome, GuardVerdict, MandateEventKind,
    ParsedMandate,
};
use crate::types::{
    BudgetUsage, Cadence, Category, CheckInSummary, Confidence, CopilotState, IngestOutcome,
    MerchantMapping, OutboxItem, OutboxStatus, PaymentAttempt, PaymentAttemptStatus,
    PeriodWindow, Reminder, ReminderStatus, Transaction, TxnKind, TxnSource,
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
        self.ingest_or_patch_alert(raw_input, source)
    }

    pub fn create_payment_attempt(
        &mut self,
        raw_qr_payload: Option<String>,
        payee_vpa: &str,
        payee_name: &str,
        amount_paise: i64,
        category: Category,
        note: &str,
        is_verified_merchant: bool,
    ) -> PaymentAttempt {
        let idx = self.payment_attempts.len() + 1;
        let clean_vpa = payee_vpa.trim().to_ascii_lowercase();
        let clean_name = if payee_name.trim().is_empty() {
            clean_vpa.clone()
        } else {
            payee_name.trim().to_string()
        };
        let hash = sha256_hex(&format!(
            "attempt:{idx}:{clean_vpa}:{amount_paise}:{}",
            self.reference_now_ist
        ));
        let attempt = PaymentAttempt {
            id: format!("pay_{idx}_{}", &hash[..6]),
            raw_qr_payload,
            payee_vpa: clean_vpa,
            payee_name: clean_name,
            amount_paise,
            category,
            note: note.trim().to_string(),
            is_verified_merchant,
            status: PaymentAttemptStatus::Pending,
            linked_txn_id: None,
            created_at_ist: self.reference_now_ist.clone(),
            updated_at_ist: self.reference_now_ist.clone(),
        };
        self.payment_attempts.insert(0, attempt.clone());
        if !attempt.payee_vpa.is_empty()
            && !attempt.payee_name.eq_ignore_ascii_case(&attempt.payee_vpa)
        {
            self.remember_vpa_mapping(
                &attempt.payee_vpa,
                &attempt.payee_name,
                category,
                TxnKind::Expense,
                false,
            );
        }
        attempt
    }

    pub fn latest_pending_attempt_within_15m(&self) -> Option<&PaymentAttempt> {
        let now_min = parse_ist_minutes(&self.reference_now_ist);
        self.payment_attempts.iter().find(|att| {
            if att.status != PaymentAttemptStatus::Pending {
                return false;
            }
            match (now_min, parse_ist_minutes(&att.created_at_ist)) {
                (Some(n), Some(c)) => (n - c).abs() <= 15,
                _ => true,
            }
        })
    }

    pub fn confirm_payment_attempt(&mut self, attempt_id: &str) -> Option<Transaction> {
        let pos = self
            .payment_attempts
            .iter()
            .position(|a| a.id == attempt_id)?;
        let att = self.payment_attempts[pos].clone();

        if att.status == PaymentAttemptStatus::Cancelled {
            return None;
        }
        if let Some(ref linked_id) = att.linked_txn_id {
            if let Some(existing) = self.transactions.iter().find(|t| t.id == *linked_id) {
                return Some(existing.clone());
            }
        }

        let clean_title = if att.payee_name.trim().is_empty() {
            att.payee_vpa.clone()
        } else {
            att.payee_name.clone()
        };
        let (_, brand_key, _) =
            infer_category_and_brand(&clean_title, &clean_title, &att.payee_vpa, TxnKind::Expense);
        let idx = self.transactions.len() + 1;
        let idem = sha256_hex(&format!("payment_attempt:{}:{idx}", att.id));
        let note_text = if att.note.trim().is_empty() {
            format!("UPI payment to {} · awaiting bank ref", att.payee_vpa)
        } else {
            att.note.clone()
        };
        let txn = Transaction {
            id: format!("txn_upi_{idx}_{}", &idem[..6]),
            title: clean_title.clone(),
            merchant: clean_title,
            vpa: att.payee_vpa.clone(),
            amount_paise: att.amount_paise,
            txn_kind: TxnKind::Expense,
            category: att.category,
            source: TxnSource::Manual,
            is_autopay: false,
            is_duplicate_flag: false,
            is_anomaly_flag: self.is_amount_anomaly_params(att.category, att.amount_paise),
            confidence: Confidence::High,
            needs_review: false,
            idempotency_key: idem,
            utr: String::new(),
            occurred_at_ist: self.reference_now_ist.clone(),
            notes: note_text,
            brand_key,
        };
        self.transactions.insert(0, txn.clone());
        self.refresh_budget_alert_flags();

        self.payment_attempts[pos].status = PaymentAttemptStatus::UserConfirmed;
        self.payment_attempts[pos].linked_txn_id = Some(txn.id.clone());
        self.payment_attempts[pos].updated_at_ist = self.reference_now_ist.clone();
        if !att.payee_vpa.is_empty() && !txn.title.eq_ignore_ascii_case(&att.payee_vpa) {
            self.remember_vpa_mapping(
                &att.payee_vpa,
                &txn.title,
                att.category,
                TxnKind::Expense,
                false,
            );
        }
        Some(txn)
    }

    pub fn cancel_payment_attempt(&mut self, attempt_id: &str) -> bool {
        let Some(att) = self
            .payment_attempts
            .iter_mut()
            .find(|a| a.id == attempt_id)
        else {
            return false;
        };
        if att.status == PaymentAttemptStatus::Pending {
            att.status = PaymentAttemptStatus::Cancelled;
            att.updated_at_ist = self.reference_now_ist.clone();
            return true;
        }
        false
    }

    fn is_amount_anomaly_params(&self, category: Category, amount_paise: i64) -> bool {
        let samples: Vec<i64> = self
            .transactions
            .iter()
            .filter(|t| t.txn_kind == TxnKind::Expense && t.category == category)
            .map(|t| t.amount_paise)
            .collect();
        if samples.is_empty() {
            return amount_paise >= 350_000;
        }
        let avg = samples.iter().sum::<i64>() as f64 / samples.len() as f64;
        (amount_paise as f64) > (avg * 1.8) && amount_paise >= 150_000
    }

    fn apply_mandate_lifecycle_event(&mut self, m: &ParsedMandate) -> IngestOutcome {
        let umn_opt = (!m.umn.is_empty()).then(|| m.umn.clone());
        let match_idx = self.reminders.iter().position(|r| {
            let umn_match = umn_opt
                .as_ref()
                .zip(r.mandate_umn.as_ref())
                .map(|(a, b)| !a.is_empty() && a.eq_ignore_ascii_case(b))
                .unwrap_or(false);
            let merch_match = !m.merchant.is_empty()
                && m.merchant != "UPI Mandate"
                && (r.merchant.eq_ignore_ascii_case(&m.merchant)
                    || r.title.to_ascii_lowercase().contains(&m.merchant.to_ascii_lowercase()));
            umn_match || merch_match
        });

        let msg = match m.event_kind {
            MandateEventKind::CreatedOrModified | MandateEventKind::PreDebit => {
                let title = if m.event_kind == MandateEventKind::PreDebit {
                    format!("{} · Upcoming Autopay", m.merchant)
                } else {
                    format!("{} · UPI Mandate", m.merchant)
                };
                if let Some(idx) = match_idx {
                    let r = &mut self.reminders[idx];
                    if m.amount_paise > 0 {
                        r.amount_paise = m.amount_paise;
                    }
                    r.due_date = m.due_date.clone();
                    r.status = ReminderStatus::Verified;
                    if let Some(ref umn) = umn_opt {
                        r.mandate_umn = Some(umn.clone());
                    }
                    if r.merchant == "UPI Mandate" && !m.merchant.is_empty() {
                        r.merchant = m.merchant.clone();
                        r.title = title.clone();
                    }
                    format!(
                        "Updated verified reminder for {} ({}).",
                        r.merchant, r.due_date
                    )
                } else {
                    let key_seed = umn_opt
                        .as_deref()
                        .filter(|s| !s.is_empty())
                        .unwrap_or(&m.merchant);
                    let rem_id = format!("rem_mandate_{}", &sha256_hex(key_seed)[..10]);
                    self.reminders.push(Reminder {
                        id: rem_id,
                        title: title.clone(),
                        merchant: m.merchant.clone(),
                        amount_paise: m.amount_paise,
                        due_date: m.due_date.clone(),
                        cadence: if m.cadence_monthly {
                            Cadence::Monthly
                        } else {
                            Cadence::Once
                        },
                        status: ReminderStatus::Verified,
                        created_by_agent: true,
                        mandate_umn: umn_opt,
                    });
                    format!(
                        "Tracked {} UPI Mandate (no balance deducted).",
                        m.merchant
                    )
                }
            }
            MandateEventKind::RevokedOrCancelled => {
                if let Some(idx) = match_idx {
                    self.reminders[idx].status = ReminderStatus::Cancelled;
                    format!("Cancelled UPI Mandate for {}.", self.reminders[idx].merchant)
                } else {
                    format!("Recorded UPI Mandate cancellation for {}.", m.merchant)
                }
            }
            MandateEventKind::Paused => {
                if let Some(idx) = match_idx {
                    self.reminders[idx].status = ReminderStatus::Paused;
                    format!("Paused UPI Mandate for {}.", self.reminders[idx].merchant)
                } else {
                    format!("Recorded UPI Mandate pause for {}.", m.merchant)
                }
            }
        };

        IngestOutcome {
            accepted: 0,
            blocked_otp: 0,
            blocked_promo: 0,
            deduplicated: 0,
            patched_existing: usize::from(match_idx.is_some()),
            flagged_duplicates: 0,
            routed_to_inbox: 0,
            isolated_investments: 0,
            isolated_transfers: 0,
            message: msg,
        }
    }

    pub fn ingest_or_patch_alert(&mut self, raw_input: &str, source: TxnSource) -> IngestOutcome {
        match parse_alert_or_mandate(raw_input, &self.merchant_mappings, &self.reference_now_ist) {
            Err(GuardVerdict::BlockOtp(reason)) => {
                self.privacy_stats.otps_blocked_count += 1;
                IngestOutcome {
                    accepted: 0,
                    blocked_otp: 1,
                    blocked_promo: 0,
                    deduplicated: 0,
                    patched_existing: 0,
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
                    patched_existing: 0,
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
                patched_existing: 0,
                flagged_duplicates: 0,
                routed_to_inbox: 0,
                isolated_investments: 0,
                isolated_transfers: 0,
                message: format!("Ignored: {reason}."),
            },
            Err(GuardVerdict::Allow) => unreachable!("Allow cannot be returned as Err"),
            Ok(AlertParseOutcome::Mandate(mandate)) => self.apply_mandate_lifecycle_event(&mandate),
            Ok(AlertParseOutcome::Transaction(parsed)) => {
                let source_app = parsed.source_app.clone();
                let cand_tail = parsed.account_tail.clone();
                let kind = parsed.txn_kind;
                let mut candidate =
                    parsed_alert_to_transaction(parsed, source, self.transactions.len() + 1);
                let cand_min = parse_ist_minutes(&candidate.occurred_at_ist);

                // Check 1: Exact idempotency_key OR non-empty matching UTR -> silent patch/dedupe.
                if let Some(ex) = self.transactions.iter_mut().find(|ex| {
                    ex.idempotency_key == candidate.idempotency_key
                        || (!candidate.utr.is_empty() && ex.utr == candidate.utr)
                }) {
                    if ex.utr.is_empty() && !candidate.utr.is_empty() {
                        ex.utr = candidate.utr.clone();
                    }
                    if ex.vpa.is_empty() && !candidate.vpa.is_empty() {
                        ex.vpa = candidate.vpa.clone();
                    }
                    if (ex.needs_review || is_generic_title(&ex.title)) && !candidate.needs_review {
                        ex.title = candidate.title.clone();
                        ex.merchant = candidate.merchant.clone();
                        ex.category = candidate.category;
                        ex.brand_key = candidate.brand_key.clone();
                        ex.needs_review = false;
                        ex.confidence = Confidence::High;
                    }
                    return IngestOutcome {
                        accepted: 0,
                        blocked_otp: 0,
                        blocked_promo: 0,
                        deduplicated: 1,
                        patched_existing: 0,
                        flagged_duplicates: 0,
                        routed_to_inbox: 0,
                        isolated_investments: 0,
                        isolated_transfers: 0,
                        message: "Already recorded (verified reference match).".into(),
                    };
                }

                // Check 2: Match open/confirmed PaymentAttempt (±10 min, exact amount, same payee/VPA).
                if candidate.txn_kind == TxnKind::Expense {
                    let att_idx = self.payment_attempts.iter().position(|att| {
                        let open = att.status == PaymentAttemptStatus::Pending
                            || att.status == PaymentAttemptStatus::UserConfirmed;
                        if !open || att.amount_paise != candidate.amount_paise {
                            return false;
                        }
                        let within_10m = match (cand_min, parse_ist_minutes(&att.created_at_ist)) {
                            (Some(cm), Some(am)) => (cm - am).abs() <= 10,
                            _ => true,
                        };
                        within_10m
                            && payees_match(
                                &att.payee_vpa,
                                &att.payee_name,
                                &candidate.vpa,
                                &candidate.merchant,
                            )
                    });

                    if let Some(pos) = att_idx {
                        let att = self.payment_attempts[pos].clone();
                        if att.status == PaymentAttemptStatus::UserConfirmed {
                            if let Some(ref linked_id) = att.linked_txn_id {
                                if let Some(ex) =
                                    self.transactions.iter_mut().find(|t| t.id == *linked_id)
                                {
                                    if !candidate.utr.is_empty() {
                                        ex.utr = candidate.utr.clone();
                                    }
                                    if ex.vpa.is_empty() && !candidate.vpa.is_empty() {
                                        ex.vpa = candidate.vpa.clone();
                                    }
                                    ex.source = source;
                                    ex.is_duplicate_flag = false;
                                    ex.needs_review = false;
                                    ex.confidence = Confidence::High;
                                    let channel = if source_app.is_empty() {
                                        "bank alert".to_string()
                                    } else {
                                        source_app.clone()
                                    };
                                    ex.notes = if ex.utr.is_empty() {
                                        format!("Verified via {channel}")
                                    } else {
                                        format!("Verified via {channel} · Ref {}", ex.utr)
                                    };
                                    let ex_title = ex.title.clone();
                                    self.payment_attempts[pos].status =
                                        PaymentAttemptStatus::Patched;
                                    self.payment_attempts[pos].updated_at_ist =
                                        candidate.occurred_at_ist.clone();
                                    return IngestOutcome {
                                        accepted: 0,
                                        blocked_otp: 0,
                                        blocked_promo: 0,
                                        deduplicated: 0,
                                        patched_existing: 1,
                                        flagged_duplicates: 0,
                                        routed_to_inbox: 0,
                                        isolated_investments: 0,
                                        isolated_transfers: 0,
                                        message: format!(
                                            "Verified '{ex_title}' with bank reference."
                                        ),
                                    };
                                }
                            }
                        }

                        // Pending PaymentAttempt matched by live alert: enrich and log once as Patched.
                        if !att.payee_name.trim().is_empty() {
                            candidate.title = att.payee_name.clone();
                            candidate.merchant = att.payee_name.clone();
                        }
                        if candidate.vpa.is_empty() && !att.payee_vpa.is_empty() {
                            candidate.vpa = att.payee_vpa.clone();
                        }
                        candidate.category = att.category;
                        candidate.needs_review = false;
                        candidate.confidence = Confidence::High;
                        let (_, brand_key, _) = infer_category_and_brand(
                            &candidate.title,
                            &candidate.merchant,
                            &candidate.vpa,
                            candidate.txn_kind,
                        );
                        candidate.brand_key = brand_key;
                        if !att.note.is_empty() {
                            candidate.notes = format!("{} · {}", att.note, candidate.notes);
                        }
                        let linked_id = candidate.id.clone();
                        let patched_title = candidate.title.clone();
                        self.transactions.insert(0, candidate);
                        self.refresh_budget_alert_flags();

                        self.payment_attempts[pos].status = PaymentAttemptStatus::Patched;
                        self.payment_attempts[pos].linked_txn_id = Some(linked_id);
                        self.payment_attempts[pos].updated_at_ist = self.reference_now_ist.clone();

                        return IngestOutcome {
                            accepted: 1,
                            blocked_otp: 0,
                            blocked_promo: 0,
                            deduplicated: 0,
                            patched_existing: 1,
                            flagged_duplicates: 0,
                            routed_to_inbox: 0,
                            isolated_investments: 0,
                            isolated_transfers: 0,
                            message: format!("Auto-logged verified payment to '{patched_title}'."),
                        };
                    }
                }

                // Check 3: Multi-source / Same-day Bank Mirror merge (UPI push ±5m OR Bank SMS mirror ±15m / same day + account tail).
                if let Some(ex) = self.transactions.iter_mut().find(|ex| {
                    if ex.txn_kind != candidate.txn_kind || ex.amount_paise != candidate.amount_paise
                    {
                        return false;
                    }
                    let compatible_utr =
                        ex.utr.is_empty() || candidate.utr.is_empty() || ex.utr == candidate.utr;
                    if !compatible_utr {
                        return false;
                    }
                    let diff_min = match (cand_min, parse_ist_minutes(&ex.occurred_at_ist)) {
                        (Some(cm), Some(em)) => Some((cm - em).abs()),
                        _ => None,
                    };
                    let same_day = candidate.occurred_at_ist.get(..10)
                        == ex.occurred_at_ist.get(..10);
                    let ex_tail = extract_note_account_tail(&ex.notes);
                    let same_tail = !cand_tail.is_empty()
                        && ex_tail.map(|t| t == cand_tail).unwrap_or(false);
                    let payee_hit =
                        payees_match(&ex.vpa, &ex.merchant, &candidate.vpa, &candidate.merchant);
                    let one_side_generic =
                        is_generic_title(&ex.title) || is_generic_title(&candidate.title);

                    if diff_min.map(|d| d <= 5).unwrap_or(false) && (payee_hit || one_side_generic) {
                        return true;
                    }
                    if diff_min.map(|d| d <= 15).unwrap_or(same_day)
                        && (payee_hit || (same_tail && same_day) || (one_side_generic && same_day))
                    {
                        return true;
                    }
                    false
                }) {
                    if ex.utr.is_empty() && !candidate.utr.is_empty() {
                        ex.utr = candidate.utr.clone();
                    }
                    if ex.vpa.is_empty() && !candidate.vpa.is_empty() {
                        ex.vpa = candidate.vpa.clone();
                    }
                    if (ex.needs_review || is_generic_title(&ex.title)) && !candidate.needs_review {
                        ex.title = candidate.title.clone();
                        ex.merchant = candidate.merchant.clone();
                        ex.category = candidate.category;
                        ex.brand_key = candidate.brand_key.clone();
                        ex.needs_review = false;
                        ex.confidence = Confidence::High;
                    }
                    let channel = if source_app.is_empty() {
                        "bank alert".to_string()
                    } else {
                        source_app
                    };
                    if !ex.notes.contains("Merged") {
                        ex.notes = format!("{} · Merged {channel}", ex.notes);
                    }
                    let merged_title = ex.title.clone();
                    return IngestOutcome {
                        accepted: 0,
                        blocked_otp: 0,
                        blocked_promo: 0,
                        deduplicated: 0,
                        patched_existing: 1,
                        flagged_duplicates: 0,
                        routed_to_inbox: 0,
                        isolated_investments: 0,
                        isolated_transfers: 0,
                        message: format!("Merged bank alert into '{merged_title}' (no duplicate)."),
                    };
                }

                // Mark matching active mandate reminder Paid when autopay executes
                if candidate.is_autopay {
                    if let Some(rem) = self.reminders.iter_mut().find(|r| {
                        r.status != ReminderStatus::Cancelled
                            && (r.merchant.eq_ignore_ascii_case(&candidate.merchant)
                                || candidate
                                    .title
                                    .to_ascii_lowercase()
                                    .contains(&r.merchant.to_ascii_lowercase()))
                    }) {
                        rem.status = ReminderStatus::Paid;
                    }
                }

                // Check 4: Resolve cross-handle phone VPA from earlier transactions if still unknown,
                // then insert standalone transaction with 10m duplicate & anomaly checks.
                if candidate.needs_review {
                    if let Some(phone) = extract_indian_phone_from_vpa(&candidate.vpa) {
                        if let Some(known) = self.transactions.iter().find(|ex| {
                            !ex.needs_review
                                && !ex.title.contains('@')
                                && !ex.title.eq_ignore_ascii_case("You")
                                && !ex.title.eq_ignore_ascii_case("Local Merchant")
                                && extract_indian_phone_from_vpa(&ex.vpa).as_deref()
                                    == Some(phone.as_str())
                        }) {
                            let resolved_name = known.title.clone();
                            candidate.title = resolved_name.clone();
                            candidate.merchant = resolved_name.clone();
                            candidate.needs_review = false;
                            candidate.confidence = Confidence::High;
                            let (_, brand_key, _) = infer_category_and_brand(
                                &candidate.title,
                                &candidate.vpa,
                                "",
                                candidate.txn_kind,
                            );
                            candidate.brand_key = brand_key;
                        }
                    }
                }
                let title = candidate.title.clone();
                let (added, was_dup, was_review) = self.insert_checked_transaction(candidate);
                if !added {
                    return IngestOutcome {
                        accepted: 0,
                        blocked_otp: 0,
                        blocked_promo: 0,
                        deduplicated: 1,
                        patched_existing: 0,
                        flagged_duplicates: 0,
                        routed_to_inbox: 0,
                        isolated_investments: 0,
                        isolated_transfers: 0,
                        message: "Duplicate import skipped cleanly.".into(),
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
                    patched_existing: 0,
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
        self.ingest_statement_text(csv_text, "statement.csv")
    }

    pub fn ingest_statement_text(&mut self, text: &str, filename: &str) -> IngestOutcome {
        let (rows, skipped_noise, malformed) = parse_statement_document(
            text,
            filename,
            &self.merchant_mappings,
            &self.reference_now_ist,
        );
        self.privacy_stats.promos_blocked_count += skipped_noise as u32;

        let mut accepted = 0usize;
        let mut deduplicated = 0usize;
        let mut flagged_duplicates = 0usize;
        let mut routed_to_inbox = 0usize;
        let mut isolated_investments = 0usize;
        let mut isolated_transfers = 0usize;
        let mut imported_ids: Vec<String> = Vec::with_capacity(rows.len());

        for parsed in rows {
            let kind = parsed.txn_kind;
            let txn =
                parsed_alert_to_transaction(parsed, TxnSource::Csv, self.transactions.len() + 1);
            let txn_id = txn.id.clone();
            if self.has_idempotency_key(&txn.idempotency_key) {
                deduplicated += 1;
                continue;
            }
            let (added, was_dup, was_review) = self.insert_checked_transaction(txn);
            if added {
                accepted += 1;
                imported_ids.push(txn_id);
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

        if !imported_ids.is_empty() {
            self.recalculate_expense_anomaly_baseline(&imported_ids);
        }

        let label = if filename.to_ascii_lowercase().ends_with(".pdf") {
            "Statement PDF"
        } else {
            "Statement"
        };

        IngestOutcome {
            accepted,
            blocked_otp: 0,
            blocked_promo: skipped_noise,
            deduplicated,
            patched_existing: 0,
            flagged_duplicates,
            routed_to_inbox,
            isolated_investments,
            isolated_transfers,
            message: format!(
                "{label} imported: {accepted} added, {routed_to_inbox} inbox, {deduplicated} deduped, {malformed} skipped."
            ),
        }
    }

    fn recalculate_expense_anomaly_baseline(&mut self, imported_ids: &[String]) {
        // Compute robust category baselines over EXPENSE items only (excluding each candidate from its own baseline).
        let expense_snapshot: Vec<(String, &'static str, i64)> = self
            .transactions
            .iter()
            .filter(|t| t.txn_kind == TxnKind::Expense)
            .map(|t| (t.id.clone(), t.category.as_str(), t.amount_paise))
            .collect();

        for t in &mut self.transactions {
            if !imported_ids.iter().any(|id| id == &t.id) {
                continue;
            }
            if t.txn_kind != TxnKind::Expense {
                t.is_anomaly_flag = false;
                continue;
            }
            let mut peer_vals: Vec<i64> = expense_snapshot
                .iter()
                .filter(|(id, cat, _)| id != &t.id && *cat == t.category.as_str())
                .map(|(_, _, amt)| *amt)
                .collect();
            if peer_vals.len() < 3 {
                // Sparse category fallback: flag only genuinely high outliers (> 3,500 INR)
                t.is_anomaly_flag = t.amount_paise >= 350_000;
                continue;
            }
            peer_vals.sort_unstable();
            let n = peer_vals.len();
            let median = peer_vals[n / 2];
            let p25 = peer_vals[n / 4];
            let p75 = peer_vals[((n * 3) / 4).min(n - 1)];
            let iqr = (p75 - p25).max(10_000);
            let threshold = ((median as f64) * 2.5)
                .max(p75 as f64 + 2.0 * (iqr as f64))
                .max(150_000.0);
            t.is_anomaly_flag = (t.amount_paise as f64) > threshold;
        }
    }

    pub fn set_preferred_upi_app(&mut self, app: &str) {
        let norm = match app.trim().to_ascii_lowercase().as_str() {
            "phonepe" | "gpay" | "paytm" | "bhim" => app.trim().to_ascii_lowercase(),
            _ => "system".to_string(),
        };
        self.settings.preferred_upi_app = norm;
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
            utr: String::new(),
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
            patched_existing: 0,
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

    fn upsert_mapping_key(
        &mut self,
        key: &str,
        display_title: &str,
        category: Category,
        txn_kind: TxnKind,
        is_autopay: bool,
        vendor_tag: Option<&str>,
        aliases: &[String],
    ) {
        let clean_key = key.trim().to_ascii_lowercase();
        let clean_title = display_title.trim();
        let clean_tag = vendor_tag
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        if clean_key.is_empty() || clean_title.is_empty() {
            return;
        }
        if let Some(existing) = self
            .merchant_mappings
            .iter_mut()
            .find(|m| m.vpa_or_key.eq_ignore_ascii_case(&clean_key))
        {
            existing.display_title = clean_title.to_string();
            existing.category = category;
            existing.txn_kind = txn_kind;
            existing.is_autopay = is_autopay;
            existing.updated_at = self.reference_now_ist.clone();
            if clean_tag.is_some() {
                existing.vendor_tag = clean_tag;
            }
            for al in aliases {
                let trimmed = al.trim().to_ascii_lowercase();
                if !trimmed.is_empty()
                    && !existing
                        .match_aliases
                        .iter()
                        .any(|e| e.eq_ignore_ascii_case(&trimmed))
                {
                    existing.match_aliases.push(trimmed);
                }
            }
        } else {
            let deduped_aliases: Vec<String> = aliases
                .iter()
                .map(|a| a.trim().to_ascii_lowercase())
                .filter(|a| !a.is_empty())
                .collect();
            self.merchant_mappings.push(MerchantMapping {
                vpa_or_key: clean_key,
                display_title: clean_title.to_string(),
                category,
                txn_kind,
                is_autopay,
                updated_at: self.reference_now_ist.clone(),
                vendor_tag: clean_tag,
                match_aliases: deduped_aliases,
            });
        }
    }

    pub fn remember_vpa_mapping(
        &mut self,
        vpa_or_key: &str,
        display_title: &str,
        category: Category,
        txn_kind: TxnKind,
        is_autopay: bool,
    ) {
        self.remember_vendor_rule(
            vpa_or_key,
            display_title,
            category,
            txn_kind,
            None,
            is_autopay,
            &[],
        );
    }

    pub fn remember_vendor_rule(
        &mut self,
        vpa_or_key: &str,
        display_title: &str,
        category: Category,
        txn_kind: TxnKind,
        vendor_tag: Option<&str>,
        is_autopay: bool,
        aliases: &[String],
    ) {
        let clean_title = display_title.trim();
        if clean_title.is_empty()
            || clean_title.contains('@')
            || clean_title.eq_ignore_ascii_case("You")
            || clean_title.eq_ignore_ascii_case("Local Merchant")
        {
            return;
        }
        self.upsert_mapping_key(
            vpa_or_key,
            clean_title,
            category,
            txn_kind,
            is_autopay,
            vendor_tag,
            aliases,
        );
        if let Some(phone) = extract_indian_phone_from_vpa(vpa_or_key) {
            self.upsert_mapping_key(
                &format!("phone:{phone}"),
                clean_title,
                category,
                txn_kind,
                is_autopay,
                vendor_tag,
                aliases,
            );
        }
    }

    /// Repairs legacy on-device alert rows where older parser bugs stored "You", "Local Merchant",
    /// raw DLT sender headers (`Ax-sbipsg-t`, `Ad-sbipsg-t`), `"Rs"`, or raw `"Upi/reversal/..."`,
    /// and removes legacy multi-DLT duplicate rows on load.
    pub fn repair_legacy_alert_titles(&mut self) -> bool {
        let mut changed = false;
        let snapshot = self.transactions.clone();
        for t in &mut self.transactions {
            if t.source != TxnSource::UpiAlert && t.source != TxnSource::SimulatedUpi {
                continue;
            }
            let raw_t = t.title.trim();
            let raw_m = t.merchant.trim();
            let lower_t = raw_t.to_ascii_lowercase();
            let lower_n = t.notes.to_ascii_lowercase();

            let is_bad_you = raw_t.eq_ignore_ascii_case("you") || raw_m.eq_ignore_ascii_case("you");
            let is_local_merchant = raw_t.eq_ignore_ascii_case("local merchant")
                || raw_m.eq_ignore_ascii_case("local merchant");
            let is_bad_rs = raw_t.eq_ignore_ascii_case("rs") || raw_m.eq_ignore_ascii_case("rs");
            let is_dlt_garbage = is_dlt_header(raw_t)
                || is_dlt_header(raw_m)
                || lower_t.contains("sbipsg")
                || lower_t.contains("sbiinb")
                || lower_t.contains("hdfcbk")
                || lower_t.contains("icicit")
                || lower_t.contains("axisbk");
            let is_raw_reversal = lower_t.starts_with("upi/reversal")
                || lower_t.starts_with("upi reversal")
                || lower_n.contains("upi/reversal");

            if is_raw_reversal
                && (t.title != "UPI Reversal · Refund"
                    || t.txn_kind != TxnKind::Income
                    || t.utr.is_empty())
            {
                if t.utr.is_empty() {
                    if let Some(utr) = extract_utr_reference(&format!("{} {}", t.title, t.notes)) {
                        t.utr = utr;
                    }
                }
                t.title = "UPI Reversal · Refund".into();
                t.merchant = "UPI Reversal".into();
                t.txn_kind = TxnKind::Income;
                t.category = Category::Transfer;
                t.brand_key = "bank_in".into();
                t.needs_review = false;
                t.confidence = Confidence::High;
                changed = true;
                continue;
            }

            if !is_bad_you && !is_local_merchant && !is_bad_rs && !is_dlt_garbage {
                continue;
            }

            if is_bad_you && t.txn_kind == TxnKind::Expense {
                t.txn_kind = TxnKind::Income;
                t.category = Category::Salary;
            }

            let vpa_lower = t.vpa.trim().to_ascii_lowercase();
            let phone_opt = extract_indian_phone_from_vpa(&vpa_lower);
            let mapped = self
                .merchant_mappings
                .iter()
                .find(|m| !vpa_lower.is_empty() && m.vpa_or_key.eq_ignore_ascii_case(&vpa_lower))
                .or_else(|| {
                    phone_opt.as_ref().and_then(|p| {
                        let pk = format!("phone:{p}");
                        self.merchant_mappings
                            .iter()
                            .find(|m| m.vpa_or_key.eq_ignore_ascii_case(&pk))
                    })
                })
                .map(|m| (m.display_title.clone(), Some(m.category)))
                .or_else(|| {
                    phone_opt.as_ref().and_then(|p| {
                        snapshot
                            .iter()
                            .find(|o| {
                                !is_placeholder_counterparty(&o.title)
                                    && !o.title.contains('@')
                                    && extract_indian_phone_from_vpa(&o.vpa).as_deref()
                                        == Some(p.as_str())
                            })
                            .map(|o| (o.title.clone(), Some(o.category)))
                    })
                });

            if let Some((real_name, cat_opt)) = mapped {
                t.title = real_name.clone();
                t.merchant = real_name;
                if let Some(cat) = cat_opt {
                    t.category = cat;
                }
                t.needs_review = false;
                t.confidence = Confidence::High;
                changed = true;
            } else if !vpa_lower.is_empty() {
                t.title = vpa_lower.clone();
                t.merchant = vpa_lower;
                t.needs_review = true;
                changed = true;
            } else if is_bad_you {
                t.title = "UPI Sender".into();
                t.merchant = "UPI Sender".into();
                t.needs_review = true;
                changed = true;
            } else {
                // Bad DLT header or "Rs" -> honest fallback & review badge
                let bank_label = if lower_t.contains("sbi") || lower_n.contains("sbi") {
                    "Bank Transfer (SBI)"
                } else if lower_t.contains("hdfc") || lower_n.contains("hdfc") {
                    "Bank Transfer (HDFC)"
                } else if lower_t.contains("icic") || lower_n.contains("icic") {
                    "Bank Transfer (ICICI)"
                } else if lower_t.contains("axis") || lower_n.contains("axis") {
                    "Bank Transfer (Axis)"
                } else {
                    "Bank Transfer"
                };
                t.title = bank_label.into();
                t.merchant = bank_label.into();
                t.category = Category::Other;
                t.brand_key = "bank".into();
                t.needs_review = true;
                t.confidence = Confidence::Low;
                changed = true;
            }
        }

        // Remove duplicate legacy SMS rows sharing exact (utr, amount, kind) OR same-day bad-row mirror
        let mut keep = vec![true; self.transactions.len()];
        for i in 0..self.transactions.len() {
            if !keep[i] {
                continue;
            }
            for j in (i + 1)..self.transactions.len() {
                if !keep[j] {
                    continue;
                }
                let a = &self.transactions[i];
                let b = &self.transactions[j];
                if a.amount_paise != b.amount_paise || a.txn_kind != b.txn_kind {
                    continue;
                }
                let same_utr = !a.utr.is_empty() && a.utr == b.utr;
                let same_day = a.occurred_at_ist.get(..10) == b.occurred_at_ist.get(..10);
                let both_alert = a.source == TxnSource::UpiAlert && b.source == TxnSource::UpiAlert;
                let same_generic_or_title = a.title.eq_ignore_ascii_case(&b.title)
                    || (is_generic_title(&a.title) && is_generic_title(&b.title));
                if same_utr || (both_alert && same_day && same_generic_or_title) {
                    keep[j] = false;
                    changed = true;
                }
            }
        }
        if keep.iter().any(|&k| !k) {
            let mut idx = 0usize;
            self.transactions.retain(|_| {
                let k = keep[idx];
                idx += 1;
                k
            });
        }

        if changed {
            self.refresh_budget_alert_flags();
        }
        changed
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
        self.resolve_vendor_with_options(
            txn_id,
            display_title,
            category,
            txn_kind,
            None,
            is_autopay,
            true,
        )
    }

    pub fn resolve_vendor_with_options(
        &mut self,
        txn_id: &str,
        display_title: &str,
        category: Category,
        txn_kind: TxnKind,
        vendor_tag: Option<&str>,
        is_autopay: bool,
        remember_all: bool,
    ) -> usize {
        let clean_title = display_title.trim();
        if clean_title.is_empty() {
            return 0;
        }
        let clean_tag = vendor_tag
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);

        let Some((target_vpa, target_merchant, target_key)) = self
            .transactions
            .iter()
            .find(|t| t.id == txn_id)
            .map(|t| {
                let v = t.vpa.trim().to_ascii_lowercase();
                let m = t.merchant.trim().to_string();
                let key = if !v.is_empty() {
                    v.clone()
                } else {
                    format!("name:{}", m.to_ascii_lowercase())
                };
                (v, m, key)
            })
        else {
            return 0;
        };

        let (_, brand_key, _) =
            infer_category_and_brand(clean_title, &target_vpa, "", txn_kind);

        let target_phone = extract_indian_phone_from_vpa(&target_vpa);
        if remember_all {
            let mut aliases = Vec::new();
            if !target_vpa.is_empty() {
                aliases.push(target_vpa.clone());
            }
            if !target_merchant.is_empty() && !is_generic_title(&target_merchant) {
                aliases.push(target_merchant.clone());
                aliases.push(format!("name:{}", target_merchant.to_ascii_lowercase()));
            }
            if let Some(ref p) = target_phone {
                aliases.push(format!("phone:{p}"));
            }
            self.remember_vendor_rule(
                &target_key,
                clean_title,
                category,
                txn_kind,
                clean_tag.as_deref(),
                is_autopay,
                &aliases,
            );
        }

        let mut updated = 0usize;
        for t in &mut self.transactions {
            let matches_key = (!target_vpa.is_empty() && t.vpa.eq_ignore_ascii_case(&target_vpa))
                || (!target_merchant.is_empty()
                    && !is_generic_title(&target_merchant)
                    && t.merchant.eq_ignore_ascii_case(&target_merchant))
                || target_phone
                    .as_ref()
                    .map(|p| {
                        !t.vpa.is_empty()
                            && extract_indian_phone_from_vpa(&t.vpa).as_deref() == Some(p.as_str())
                    })
                    .unwrap_or(false);
            if t.id == txn_id || (remember_all && matches_key) {
                t.title = clean_title.to_string();
                t.merchant = clean_title.to_string();
                t.category = category;
                t.txn_kind = txn_kind;
                t.is_autopay = is_autopay;
                t.brand_key = brand_key.clone();
                t.confidence = Confidence::High;
                t.needs_review = false;
                if let Some(ref tag) = clean_tag {
                    if !t.notes.to_ascii_lowercase().contains(&tag.to_ascii_lowercase()) {
                        if t.notes.trim().is_empty() {
                            t.notes = tag.clone();
                        } else {
                            t.notes = format!("{tag} · {}", t.notes);
                        }
                    }
                }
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

fn is_generic_title(title: &str) -> bool {
    let lower = title.trim().to_ascii_lowercase();
    is_dlt_header(title)
        || lower.is_empty()
        || lower == "rs"
        || lower == "phonepe payment"
        || lower == "upi transfer"
        || lower == "bank transfer"
        || lower.starts_with("bank transfer (")
        || lower == "atm cash withdrawal"
        || lower == "card spend"
        || lower == "upi sender"
}

fn extract_note_account_tail(notes: &str) -> Option<&str> {
    if let Some(pos) = notes.find("A/C *") {
        let rest = &notes[pos + 5..];
        let tok = rest.split_whitespace().next().unwrap_or("").trim();
        if (3..=4).contains(&tok.len()) && tok.chars().all(|c| c.is_ascii_digit()) {
            return Some(tok);
        }
    }
    None
}

fn normalize_match_token(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

fn payees_match(a_vpa: &str, a_name: &str, b_vpa: &str, b_name: &str) -> bool {
    let va = a_vpa.trim().to_ascii_lowercase();
    let vb = b_vpa.trim().to_ascii_lowercase();
    if !va.is_empty() && !vb.is_empty() && va == vb {
        return true;
    }

    let ha = normalize_match_token(va.split('@').next().unwrap_or(""));
    let hb = normalize_match_token(vb.split('@').next().unwrap_or(""));
    let na = normalize_match_token(a_name);
    let nb = normalize_match_token(b_name);

    let pairs = [(&ha, &hb), (&ha, &nb), (&na, &hb), (&na, &nb)];
    pairs.iter().any(|(x, y)| {
        x.len() >= 3 && y.len() >= 3 && (x.contains(y.as_str()) || y.contains(x.as_str()))
    })
}
