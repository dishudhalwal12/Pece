use std::path::Path;

use pece_core::seed::default_seed_state;
use pece_core::types::{
    AgentRunRecord, AppSettings, Budget, Cadence, Category, Confidence, CopilotState,
    MerchantMapping, OutboxItem, OutboxStatus, PaymentAttempt, PaymentAttemptStatus,
    PrivacyStats, Reminder, ReminderStatus, Transaction, TxnKind, TxnSource,
};
use rusqlite::{params, Connection, Result as SqlResult};

pub struct Database {
    conn: Connection,
}

impl Database {
    pub fn open_at(path: &Path) -> SqlResult<Self> {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let conn = Connection::open(path)?;
        let mut db = Self { conn };
        db.init_schema()?;
        db.seed_if_empty()?;
        Ok(db)
    }

    pub fn open_in_memory() -> SqlResult<Self> {
        let conn = Connection::open_in_memory()?;
        let mut db = Self { conn };
        db.init_schema()?;
        db.seed_if_empty()?;
        Ok(db)
    }

    fn init_schema(&self) -> SqlResult<()> {
        self.conn.execute_batch(
            "
            PRAGMA journal_mode = WAL;
            PRAGMA foreign_keys = ON;

            CREATE TABLE IF NOT EXISTS transactions (
                id TEXT PRIMARY KEY,
                sort_order INTEGER NOT NULL DEFAULT 0,
                title TEXT NOT NULL,
                merchant TEXT NOT NULL,
                vpa TEXT NOT NULL DEFAULT '',
                amount_paise INTEGER NOT NULL,
                txn_kind TEXT NOT NULL,
                category TEXT NOT NULL,
                source TEXT NOT NULL,
                is_autopay INTEGER NOT NULL DEFAULT 0,
                is_duplicate_flag INTEGER NOT NULL DEFAULT 0,
                is_anomaly_flag INTEGER NOT NULL DEFAULT 0,
                confidence TEXT NOT NULL,
                needs_review INTEGER NOT NULL DEFAULT 0,
                idempotency_key TEXT NOT NULL UNIQUE,
                utr TEXT NOT NULL DEFAULT '',
                occurred_at_ist TEXT NOT NULL,
                notes TEXT NOT NULL DEFAULT '',
                brand_key TEXT NOT NULL DEFAULT 'upi'
            );

            CREATE TABLE IF NOT EXISTS payment_attempts (
                id TEXT PRIMARY KEY,
                sort_order INTEGER NOT NULL DEFAULT 0,
                raw_qr_payload TEXT,
                payee_vpa TEXT NOT NULL DEFAULT '',
                payee_name TEXT NOT NULL DEFAULT '',
                amount_paise INTEGER NOT NULL,
                category TEXT NOT NULL,
                note TEXT NOT NULL DEFAULT '',
                is_verified_merchant INTEGER NOT NULL DEFAULT 0,
                status TEXT NOT NULL,
                linked_txn_id TEXT,
                created_at_ist TEXT NOT NULL,
                updated_at_ist TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS merchant_mappings (
                vpa_or_key TEXT PRIMARY KEY,
                display_title TEXT NOT NULL,
                category TEXT NOT NULL,
                txn_kind TEXT NOT NULL,
                is_autopay INTEGER NOT NULL DEFAULT 0,
                updated_at TEXT NOT NULL,
                vendor_tag TEXT,
                match_aliases_json TEXT NOT NULL DEFAULT '[]'
            );

            CREATE TABLE IF NOT EXISTS budgets (
                id TEXT PRIMARY KEY,
                category TEXT NOT NULL UNIQUE,
                monthly_limit_paise INTEGER NOT NULL,
                goal_note TEXT NOT NULL DEFAULT '',
                alert_80_sent INTEGER NOT NULL DEFAULT 0,
                alert_95_sent INTEGER NOT NULL DEFAULT 0,
                updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS reminders (
                id TEXT PRIMARY KEY,
                title TEXT NOT NULL,
                merchant TEXT NOT NULL,
                amount_paise INTEGER NOT NULL,
                due_date TEXT NOT NULL,
                cadence TEXT NOT NULL,
                status TEXT NOT NULL,
                created_by_agent INTEGER NOT NULL DEFAULT 0,
                mandate_umn TEXT
            );

            CREATE TABLE IF NOT EXISTS sync_outbox (
                id TEXT PRIMARY KEY,
                sort_order INTEGER NOT NULL DEFAULT 0,
                payload_json TEXT NOT NULL,
                status TEXT NOT NULL,
                retry_count INTEGER NOT NULL DEFAULT 0,
                last_error TEXT NOT NULL DEFAULT '',
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS privacy_stats (
                id INTEGER PRIMARY KEY CHECK (id = 1),
                otps_blocked_count INTEGER NOT NULL DEFAULT 0,
                promos_blocked_count INTEGER NOT NULL DEFAULT 0
            );

            CREATE TABLE IF NOT EXISTS settings (
                id INTEGER PRIMARY KEY CHECK (id = 1),
                reference_now_ist TEXT NOT NULL,
                actual_bank_balance_paise INTEGER NOT NULL DEFAULT 0,
                opening_balance_paise INTEGER NOT NULL DEFAULT 0,
                gemini_api_key TEXT NOT NULL DEFAULT '',
                reconciled_month_locked INTEGER NOT NULL DEFAULT 0,
                preferred_upi_app TEXT NOT NULL DEFAULT 'system'
            );

            CREATE TABLE IF NOT EXISTS agent_runs (
                id TEXT PRIMARY KEY,
                sort_order INTEGER NOT NULL DEFAULT 0,
                query TEXT NOT NULL,
                trace_json TEXT NOT NULL,
                agents_invoked TEXT NOT NULL,
                created_at TEXT NOT NULL
            );
            ",
        )?;

        // Idempotent migration for pre-existing on-device SQLite databases.
        let _ = self
            .conn
            .execute("ALTER TABLE transactions ADD COLUMN utr TEXT NOT NULL DEFAULT ''", []);
        let _ = self.conn.execute(
            "ALTER TABLE settings ADD COLUMN preferred_upi_app TEXT NOT NULL DEFAULT 'system'",
            [],
        );
        let _ = self
            .conn
            .execute("ALTER TABLE merchant_mappings ADD COLUMN vendor_tag TEXT", []);
        let _ = self.conn.execute(
            "ALTER TABLE merchant_mappings ADD COLUMN match_aliases_json TEXT NOT NULL DEFAULT '[]'",
            [],
        );
        let _ = self
            .conn
            .execute("ALTER TABLE reminders ADD COLUMN mandate_umn TEXT", []);
        Ok(())
    }

    fn seed_if_empty(&mut self) -> SqlResult<()> {
        let count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM transactions", [], |r| r.get(0))?;
        if count == 0 {
            let seed = default_seed_state();
            self.save_state(&seed)?;
        }
        Ok(())
    }

    pub fn load_state(&self) -> SqlResult<CopilotState> {
        let (reference_now_ist, settings) = self.conn.query_row(
            "SELECT reference_now_ist, actual_bank_balance_paise, opening_balance_paise, gemini_api_key, reconciled_month_locked, preferred_upi_app FROM settings WHERE id = 1",
            [],
            |r| {
                let ref_now: String = r.get(0)?;
                let st = AppSettings {
                    actual_bank_balance_paise: r.get(1)?,
                    opening_balance_paise: r.get(2)?,
                    gemini_api_key: r.get(3)?,
                    reconciled_month_locked: r.get::<_, i64>(4)? != 0,
                    preferred_upi_app: r.get::<_, String>(5).unwrap_or_else(|_| "system".into()),
                };
                Ok((ref_now, st))
            },
        )?;

        let privacy_stats = self.conn.query_row(
            "SELECT otps_blocked_count, promos_blocked_count FROM privacy_stats WHERE id = 1",
            [],
            |r| {
                Ok(PrivacyStats {
                    otps_blocked_count: r.get::<_, u32>(0)?,
                    promos_blocked_count: r.get::<_, u32>(1)?,
                })
            },
        )?;

        let mut tx_stmt = self.conn.prepare(
            "SELECT id, title, merchant, vpa, amount_paise, txn_kind, category, source, is_autopay, is_duplicate_flag, is_anomaly_flag, confidence, needs_review, idempotency_key, utr, occurred_at_ist, notes, brand_key FROM transactions ORDER BY sort_order ASC",
        )?;
        let transactions = tx_stmt
            .query_map([], |r| {
                let kind_s: String = r.get(5)?;
                let cat_s: String = r.get(6)?;
                let src_s: String = r.get(7)?;
                let conf_s: String = r.get(11)?;
                Ok(Transaction {
                    id: r.get(0)?,
                    title: r.get(1)?,
                    merchant: r.get(2)?,
                    vpa: r.get(3)?,
                    amount_paise: r.get(4)?,
                    txn_kind: parse_txn_kind(&kind_s),
                    category: Category::from_lossy(&cat_s),
                    source: parse_source(&src_s),
                    is_autopay: r.get::<_, i64>(8)? != 0,
                    is_duplicate_flag: r.get::<_, i64>(9)? != 0,
                    is_anomaly_flag: r.get::<_, i64>(10)? != 0,
                    confidence: parse_confidence(&conf_s),
                    needs_review: r.get::<_, i64>(12)? != 0,
                    idempotency_key: r.get(13)?,
                    utr: r.get(14)?,
                    occurred_at_ist: r.get(15)?,
                    notes: r.get(16)?,
                    brand_key: r.get(17)?,
                })
            })?
            .collect::<SqlResult<Vec<_>>>()?;

        let mut pa_stmt = self.conn.prepare(
            "SELECT id, raw_qr_payload, payee_vpa, payee_name, amount_paise, category, note, is_verified_merchant, status, linked_txn_id, created_at_ist, updated_at_ist FROM payment_attempts ORDER BY sort_order ASC",
        )?;
        let payment_attempts = pa_stmt
            .query_map([], |r| {
                let cat_s: String = r.get(5)?;
                let status_s: String = r.get(8)?;
                Ok(PaymentAttempt {
                    id: r.get(0)?,
                    raw_qr_payload: r.get(1)?,
                    payee_vpa: r.get(2)?,
                    payee_name: r.get(3)?,
                    amount_paise: r.get(4)?,
                    category: Category::from_lossy(&cat_s),
                    note: r.get(6)?,
                    is_verified_merchant: r.get::<_, i64>(7)? != 0,
                    status: parse_payment_attempt_status(&status_s),
                    linked_txn_id: r.get(9)?,
                    created_at_ist: r.get(10)?,
                    updated_at_ist: r.get(11)?,
                })
            })?
            .collect::<SqlResult<Vec<_>>>()?;

        let mut map_stmt = self.conn.prepare(
            "SELECT vpa_or_key, display_title, category, txn_kind, is_autopay, updated_at, vendor_tag, match_aliases_json FROM merchant_mappings",
        )?;
        let merchant_mappings = map_stmt
            .query_map([], |r| {
                let cat_s: String = r.get(2)?;
                let kind_s: String = r.get(3)?;
                let vendor_tag: Option<String> = r.get(6)?;
                let aliases_json: String = r.get(7)?;
                let match_aliases: Vec<String> =
                    serde_json::from_str(&aliases_json).unwrap_or_default();
                Ok(MerchantMapping {
                    vpa_or_key: r.get(0)?,
                    display_title: r.get(1)?,
                    category: Category::from_lossy(&cat_s),
                    txn_kind: parse_txn_kind(&kind_s),
                    is_autopay: r.get::<_, i64>(4)? != 0,
                    updated_at: r.get(5)?,
                    vendor_tag,
                    match_aliases,
                })
            })?
            .collect::<SqlResult<Vec<_>>>()?;

        let mut bdg_stmt = self.conn.prepare(
            "SELECT id, category, monthly_limit_paise, goal_note, alert_80_sent, alert_95_sent, updated_at FROM budgets",
        )?;
        let budgets = bdg_stmt
            .query_map([], |r| {
                let cat_s: String = r.get(1)?;
                Ok(Budget {
                    id: r.get(0)?,
                    category: Category::from_lossy(&cat_s),
                    monthly_limit_paise: r.get(2)?,
                    goal_note: r.get(3)?,
                    alert_80_sent: r.get::<_, i64>(4)? != 0,
                    alert_95_sent: r.get::<_, i64>(5)? != 0,
                    updated_at: r.get(6)?,
                })
            })?
            .collect::<SqlResult<Vec<_>>>()?;

        let mut rem_stmt = self.conn.prepare(
            "SELECT id, title, merchant, amount_paise, due_date, cadence, status, created_by_agent, mandate_umn FROM reminders",
        )?;
        let reminders = rem_stmt
            .query_map([], |r| {
                let cad_s: String = r.get(5)?;
                let st_s: String = r.get(6)?;
                Ok(Reminder {
                    id: r.get(0)?,
                    title: r.get(1)?,
                    merchant: r.get(2)?,
                    amount_paise: r.get(3)?,
                    due_date: r.get(4)?,
                    cadence: if cad_s == "ONCE" {
                        Cadence::Once
                    } else {
                        Cadence::Monthly
                    },
                    status: match st_s.as_str() {
                        "VERIFIED" => ReminderStatus::Verified,
                        "PAID" => ReminderStatus::Paid,
                        "PAUSED" => ReminderStatus::Paused,
                        "CANCELLED" => ReminderStatus::Cancelled,
                        _ => ReminderStatus::Scheduled,
                    },
                    created_by_agent: r.get::<_, i64>(7)? != 0,
                    mandate_umn: r.get(8)?,
                })
            })?
            .collect::<SqlResult<Vec<_>>>()?;

        let mut out_stmt = self.conn.prepare(
            "SELECT id, payload_json, status, retry_count, last_error, created_at FROM sync_outbox ORDER BY sort_order ASC",
        )?;
        let sync_outbox = out_stmt
            .query_map([], |r| {
                let st_s: String = r.get(2)?;
                Ok(OutboxItem {
                    id: r.get(0)?,
                    payload_json: r.get(1)?,
                    status: parse_outbox_status(&st_s),
                    retry_count: r.get(3)?,
                    last_error: r.get(4)?,
                    created_at: r.get(5)?,
                })
            })?
            .collect::<SqlResult<Vec<_>>>()?;

        let mut run_stmt = self.conn.prepare(
            "SELECT id, query, trace_json, agents_invoked, created_at FROM agent_runs ORDER BY sort_order ASC",
        )?;
        let agent_runs = run_stmt
            .query_map([], |r| {
                Ok(AgentRunRecord {
                    id: r.get(0)?,
                    query: r.get(1)?,
                    trace_json: r.get(2)?,
                    agents_invoked: r.get(3)?,
                    created_at: r.get(4)?,
                })
            })?
            .collect::<SqlResult<Vec<_>>>()?;

        let mut state = CopilotState {
            reference_now_ist,
            transactions,
            payment_attempts,
            merchant_mappings,
            budgets,
            reminders,
            sync_outbox,
            privacy_stats,
            settings,
            agent_runs,
        };
        state.repair_legacy_alert_titles();
        Ok(state)
    }

    pub fn save_state(&mut self, state: &CopilotState) -> SqlResult<()> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM transactions", [])?;
        tx.execute("DELETE FROM payment_attempts", [])?;
        tx.execute("DELETE FROM merchant_mappings", [])?;
        tx.execute("DELETE FROM budgets", [])?;
        tx.execute("DELETE FROM reminders", [])?;
        tx.execute("DELETE FROM sync_outbox", [])?;
        tx.execute("DELETE FROM agent_runs", [])?;

        tx.execute(
            "INSERT OR REPLACE INTO settings (id, reference_now_ist, actual_bank_balance_paise, opening_balance_paise, gemini_api_key, reconciled_month_locked, preferred_upi_app) VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                state.reference_now_ist,
                state.settings.actual_bank_balance_paise,
                state.settings.opening_balance_paise,
                state.settings.gemini_api_key,
                i64::from(state.settings.reconciled_month_locked),
                state.settings.preferred_upi_app,
            ],
        )?;

        tx.execute(
            "INSERT OR REPLACE INTO privacy_stats (id, otps_blocked_count, promos_blocked_count) VALUES (1, ?1, ?2)",
            params![
                state.privacy_stats.otps_blocked_count,
                state.privacy_stats.promos_blocked_count,
            ],
        )?;

        for (idx, t) in state.transactions.iter().enumerate() {
            tx.execute(
                "INSERT INTO transactions (id, sort_order, title, merchant, vpa, amount_paise, txn_kind, category, source, is_autopay, is_duplicate_flag, is_anomaly_flag, confidence, needs_review, idempotency_key, utr, occurred_at_ist, notes, brand_key) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19)",
                params![
                    t.id,
                    idx as i64,
                    t.title,
                    t.merchant,
                    t.vpa,
                    t.amount_paise,
                    t.txn_kind.as_str(),
                    t.category.as_str(),
                    source_str(t.source),
                    i64::from(t.is_autopay),
                    i64::from(t.is_duplicate_flag),
                    i64::from(t.is_anomaly_flag),
                    confidence_str(t.confidence),
                    i64::from(t.needs_review),
                    t.idempotency_key,
                    t.utr,
                    t.occurred_at_ist,
                    t.notes,
                    t.brand_key,
                ],
            )?;
        }

        for (idx, pa) in state.payment_attempts.iter().enumerate() {
            tx.execute(
                "INSERT INTO payment_attempts (id, sort_order, raw_qr_payload, payee_vpa, payee_name, amount_paise, category, note, is_verified_merchant, status, linked_txn_id, created_at_ist, updated_at_ist) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
                params![
                    pa.id,
                    idx as i64,
                    pa.raw_qr_payload,
                    pa.payee_vpa,
                    pa.payee_name,
                    pa.amount_paise,
                    pa.category.as_str(),
                    pa.note,
                    i64::from(pa.is_verified_merchant),
                    pa.status.as_str(),
                    pa.linked_txn_id,
                    pa.created_at_ist,
                    pa.updated_at_ist,
                ],
            )?;
        }

        for m in &state.merchant_mappings {
            let aliases_json = serde_json::to_string(&m.match_aliases).unwrap_or_else(|_| "[]".into());
            tx.execute(
                "INSERT INTO merchant_mappings (vpa_or_key, display_title, category, txn_kind, is_autopay, updated_at, vendor_tag, match_aliases_json) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    m.vpa_or_key,
                    m.display_title,
                    m.category.as_str(),
                    m.txn_kind.as_str(),
                    i64::from(m.is_autopay),
                    m.updated_at,
                    m.vendor_tag,
                    aliases_json,
                ],
            )?;
        }

        for b in &state.budgets {
            tx.execute(
                "INSERT INTO budgets (id, category, monthly_limit_paise, goal_note, alert_80_sent, alert_95_sent, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    b.id,
                    b.category.as_str(),
                    b.monthly_limit_paise,
                    b.goal_note,
                    i64::from(b.alert_80_sent),
                    i64::from(b.alert_95_sent),
                    b.updated_at,
                ],
            )?;
        }

        for r in &state.reminders {
            tx.execute(
                "INSERT INTO reminders (id, title, merchant, amount_paise, due_date, cadence, status, created_by_agent, mandate_umn) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    r.id,
                    r.title,
                    r.merchant,
                    r.amount_paise,
                    r.due_date,
                    match r.cadence {
                        Cadence::Monthly => "MONTHLY",
                        Cadence::Once => "ONCE",
                    },
                    match r.status {
                        ReminderStatus::Scheduled => "SCHEDULED",
                        ReminderStatus::Verified => "VERIFIED",
                        ReminderStatus::Paid => "PAID",
                        ReminderStatus::Paused => "PAUSED",
                        ReminderStatus::Cancelled => "CANCELLED",
                    },
                    i64::from(r.created_by_agent),
                    r.mandate_umn,
                ],
            )?;
        }

        for (idx, o) in state.sync_outbox.iter().enumerate() {
            tx.execute(
                "INSERT INTO sync_outbox (id, sort_order, payload_json, status, retry_count, last_error, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    o.id,
                    idx as i64,
                    o.payload_json,
                    outbox_status_str(o.status),
                    o.retry_count,
                    o.last_error,
                    o.created_at,
                ],
            )?;
        }

        for (idx, run) in state.agent_runs.iter().enumerate() {
            tx.execute(
                "INSERT INTO agent_runs (id, sort_order, query, trace_json, agents_invoked, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    run.id,
                    idx as i64,
                    run.query,
                    run.trace_json,
                    run.agents_invoked,
                    run.created_at,
                ],
            )?;
        }

        tx.commit()
    }

    pub fn reset_to_seed(&mut self) -> SqlResult<CopilotState> {
        let seed = default_seed_state();
        self.save_state(&seed)?;
        Ok(seed)
    }
}

fn parse_txn_kind(s: &str) -> TxnKind {
    match s {
        "INCOME" => TxnKind::Income,
        "SELF_TRANSFER" => TxnKind::SelfTransfer,
        "INVESTMENT" => TxnKind::Investment,
        _ => TxnKind::Expense,
    }
}

fn source_str(s: TxnSource) -> &'static str {
    match s {
        TxnSource::Seed => "SEED",
        TxnSource::Manual => "MANUAL",
        TxnSource::Csv => "CSV",
        TxnSource::UpiAlert => "UPI_ALERT",
        TxnSource::SimulatedUpi => "SIMULATED_UPI",
    }
}

fn parse_source(s: &str) -> TxnSource {
    match s {
        "MANUAL" => TxnSource::Manual,
        "CSV" => TxnSource::Csv,
        "UPI_ALERT" => TxnSource::UpiAlert,
        "SIMULATED_UPI" => TxnSource::SimulatedUpi,
        _ => TxnSource::Seed,
    }
}

fn confidence_str(c: Confidence) -> &'static str {
    match c {
        Confidence::High => "HIGH",
        Confidence::Medium => "MEDIUM",
        Confidence::Low => "LOW",
    }
}

fn parse_confidence(s: &str) -> Confidence {
    match s {
        "LOW" => Confidence::Low,
        "MEDIUM" => Confidence::Medium,
        _ => Confidence::High,
    }
}

fn outbox_status_str(s: OutboxStatus) -> &'static str {
    match s {
        OutboxStatus::Pending => "PENDING",
        OutboxStatus::Retrying => "RETRYING",
        OutboxStatus::Failed => "FAILED",
        OutboxStatus::Done => "DONE",
    }
}

fn parse_outbox_status(s: &str) -> OutboxStatus {
    match s {
        "PENDING" => OutboxStatus::Pending,
        "RETRYING" => OutboxStatus::Retrying,
        "DONE" => OutboxStatus::Done,
        _ => OutboxStatus::Failed,
    }
}

fn parse_payment_attempt_status(s: &str) -> PaymentAttemptStatus {
    match s {
        "USER_CONFIRMED" => PaymentAttemptStatus::UserConfirmed,
        "PATCHED" => PaymentAttemptStatus::Patched,
        "CANCELLED" => PaymentAttemptStatus::Cancelled,
        _ => PaymentAttemptStatus::Pending,
    }
}

#[cfg(test)]
mod tests {
    use super::Database;
    use pece_core::types::{Category, PaymentAttemptStatus, TxnSource};

    #[test]
    fn sqlite_seed_and_roundtrip_preserve_balances_and_mappings() {
        let mut db = Database::open_in_memory().expect("open in-memory sqlite");
        let mut loaded = db.load_state().expect("load seed state");
        assert_eq!(loaded.wallet_balance_paise(), 13_650_000);
        assert_eq!(loaded.budgets.len(), 5);
        assert_eq!(loaded.reminders.len(), 4);

        loaded.simulate_upi_chaos_burst();
        db.save_state(&loaded).expect("save mutated state");

        let reloaded = db.load_state().expect("reload state");
        assert_eq!(reloaded.transactions.len(), loaded.transactions.len());
        assert_eq!(reloaded.sync_outbox.len(), 1);
        assert_eq!(
            reloaded.privacy_stats.otps_blocked_count,
            loaded.privacy_stats.otps_blocked_count
        );
    }

    #[test]
    fn payment_attempt_and_utr_roundtrip_persists_cleanly() {
        let mut db = Database::open_in_memory().expect("open in-memory sqlite");
        let mut state = db.load_state().expect("load seed state");

        let att = state.create_payment_attempt(
            Some("upi://pay?pa=bluetokai@okicici&pn=Blue%20Tokai&am=280.00&mc=5814&sign=abc".into()),
            "bluetokai@okicici",
            "Blue Tokai",
            28_000,
            Category::Food,
            "Espresso",
            true,
        );
        let txn = state
            .confirm_payment_attempt(&att.id)
            .expect("confirm payment attempt");
        let outcome = state.ingest_or_patch_alert(
            "HDFC Bank: Rs.280.00 debited to bluetokai@okicici via UPI Ref 551122334455",
            TxnSource::UpiAlert,
        );
        assert_eq!(outcome.patched_existing, 1);

        db.save_state(&state).expect("save payment attempt state");
        let reloaded = db.load_state().expect("reload payment attempt state");
        assert_eq!(reloaded.payment_attempts.len(), 1);
        assert_eq!(reloaded.payment_attempts[0].status, PaymentAttemptStatus::Patched);
        assert_eq!(
            reloaded.payment_attempts[0].linked_txn_id.as_deref(),
            Some(txn.id.as_str())
        );
        let reloaded_txn = reloaded
            .transactions
            .iter()
            .find(|t| t.id == txn.id)
            .expect("reloaded txn present");
        assert_eq!(reloaded_txn.utr, "551122334455");
    }
}
