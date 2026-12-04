use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TxnKind {
    Expense,
    Income,
    SelfTransfer,
    Investment,
}

impl TxnKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Expense => "EXPENSE",
            Self::Income => "INCOME",
            Self::SelfTransfer => "SELF_TRANSFER",
            Self::Investment => "INVESTMENT",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Category {
    Food,
    Travel,
    Shopping,
    Entertainment,
    Bills,
    Health,
    Other,
    Salary,
    Investment,
    Transfer,
}

impl Category {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Food => "Food",
            Self::Travel => "Travel",
            Self::Shopping => "Shopping",
            Self::Entertainment => "Entertainment",
            Self::Bills => "Bills",
            Self::Health => "Health",
            Self::Other => "Other",
            Self::Salary => "Salary",
            Self::Investment => "Investment",
            Self::Transfer => "Transfer",
        }
    }

    pub fn from_lossy(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "food" | "dining" | "cafe" | "groceries" => Self::Food,
            "travel" | "cab" | "commute" | "transport" | "fuel" => Self::Travel,
            "shopping" | "retail" | "ecommerce" => Self::Shopping,
            "entertainment" | "music" | "video" | "streaming" => Self::Entertainment,
            "bills" | "utility" | "utilities" | "broadband" | "subscription" => Self::Bills,
            "health" | "medical" | "pharmacy" | "hospital" | "medicine" | "clinic" => Self::Health,
            "salary" | "income" | "payroll" | "dividend" => Self::Salary,
            "investment" | "sip" | "mutual fund" => Self::Investment,
            "transfer" | "self_transfer" | "self transfer" => Self::Transfer,
            _ => Self::Other,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TxnSource {
    Seed,
    Manual,
    Csv,
    UpiAlert,
    SimulatedUpi,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Confidence {
    High,
    Medium,
    Low,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Transaction {
    pub id: String,
    pub title: String,
    pub merchant: String,
    pub vpa: String,
    pub amount_paise: i64,
    pub txn_kind: TxnKind,
    pub category: Category,
    pub source: TxnSource,
    pub is_autopay: bool,
    pub is_duplicate_flag: bool,
    pub is_anomaly_flag: bool,
    pub confidence: Confidence,
    pub needs_review: bool,
    pub idempotency_key: String,
    #[serde(default)]
    pub utr: String,
    pub occurred_at_ist: String,
    pub notes: String,
    pub brand_key: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PaymentAttemptStatus {
    Pending,
    UserConfirmed,
    Patched,
    Cancelled,
}

impl PaymentAttemptStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Pending => "PENDING",
            Self::UserConfirmed => "USER_CONFIRMED",
            Self::Patched => "PATCHED",
            Self::Cancelled => "CANCELLED",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PaymentAttempt {
    pub id: String,
    pub raw_qr_payload: Option<String>,
    pub payee_vpa: String,
    pub payee_name: String,
    pub amount_paise: i64,
    pub category: Category,
    #[serde(default)]
    pub note: String,
    pub is_verified_merchant: bool,
    pub status: PaymentAttemptStatus,
    pub linked_txn_id: Option<String>,
    pub created_at_ist: String,
    pub updated_at_ist: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MerchantMapping {
    pub vpa_or_key: String,
    pub display_title: String,
    pub category: Category,
    pub txn_kind: TxnKind,
    pub is_autopay: bool,
    pub updated_at: String,
    #[serde(default)]
    pub vendor_tag: Option<String>,
    #[serde(default)]
    pub match_aliases: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Budget {
    pub id: String,
    pub category: Category,
    pub monthly_limit_paise: i64,
    pub goal_note: String,
    pub alert_80_sent: bool,
    pub alert_95_sent: bool,
    pub updated_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Cadence {
    Monthly,
    Once,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ReminderStatus {
    Scheduled,
    Verified,
    Paid,
    Paused,
    Cancelled,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Reminder {
    pub id: String,
    pub title: String,
    pub merchant: String,
    pub amount_paise: i64,
    pub due_date: String,
    pub cadence: Cadence,
    pub status: ReminderStatus,
    pub created_by_agent: bool,
    #[serde(default)]
    pub mandate_umn: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OutboxStatus {
    Pending,
    Retrying,
    Failed,
    Done,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OutboxItem {
    pub id: String,
    pub payload_json: String,
    pub status: OutboxStatus,
    pub retry_count: u32,
    pub last_error: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PrivacyStats {
    pub otps_blocked_count: u32,
    pub promos_blocked_count: u32,
}

fn default_preferred_upi_app() -> String {
    "system".into()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettings {
    pub actual_bank_balance_paise: i64,
    pub opening_balance_paise: i64,
    pub gemini_api_key: String,
    pub reconciled_month_locked: bool,
    #[serde(default = "default_preferred_upi_app")]
    pub preferred_upi_app: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentRunRecord {
    pub id: String,
    pub query: String,
    pub trace_json: String,
    pub agents_invoked: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CopilotState {
    pub reference_now_ist: String,
    pub transactions: Vec<Transaction>,
    #[serde(default)]
    pub payment_attempts: Vec<PaymentAttempt>,
    pub merchant_mappings: Vec<MerchantMapping>,
    pub budgets: Vec<Budget>,
    pub reminders: Vec<Reminder>,
    pub sync_outbox: Vec<OutboxItem>,
    pub privacy_stats: PrivacyStats,
    pub settings: AppSettings,
    pub agent_runs: Vec<AgentRunRecord>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LoopStage {
    Observe,
    Analyse,
    Plan,
    Execute,
    Verify,
    Update,
}

impl LoopStage {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Observe => "OBSERVE",
            Self::Analyse => "ANALYSE",
            Self::Plan => "PLAN",
            Self::Execute => "EXECUTE",
            Self::Verify => "VERIFY",
            Self::Update => "UPDATE",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentStep {
    pub stage: LoopStage,
    pub agent_name: String,
    pub detail: String,
    pub duration_ms: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InsightCard {
    pub id: String,
    pub badge: String,
    pub headline: String,
    pub metric: String,
    pub subtitle: String,
    pub tone: String, // "crimson" | "neutral" | "success"
    pub action_label: String,
    pub related_txn_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ApprovalAction {
    UpsertBudgets {
        total_budget_paise: i64,
        savings_target_paise: i64,
        allocations: Vec<BudgetAllocation>,
    },
    CreateReminders {
        reminders: Vec<Reminder>,
    },
    InitiateUpiTransfer {
        payee_vpa: String,
        merchant: String,
        amount_paise: i64,
        category: Category,
        note: String,
    },
    FlagDuplicateDispute {
        txn_id: String,
        merchant: String,
        amount_paise: i64,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BudgetAllocation {
    pub category: Category,
    pub monthly_limit_paise: i64,
    pub goal_note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingApproval {
    pub id: String,
    pub action_title: String,
    pub amount_or_limit_label: String,
    pub budget_impact: String,
    pub verified_by_agent: String,
    pub summary: String,
    pub action: ApprovalAction,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentRunResult {
    pub run_id: String,
    pub query: String,
    pub steps: Vec<AgentStep>,
    pub agents_invoked: Vec<String>,
    pub answer: String,
    pub insight_cards: Vec<InsightCard>,
    pub pending_approval: Option<PendingApproval>,
    pub policy_refusal: Option<String>,
    pub anonymized_gemini_prompt: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BudgetUsage {
    pub category: Category,
    pub spent_paise: i64,
    pub limit_paise: i64,
    pub pct: f64,
    pub threshold_80: bool,
    pub threshold_95: bool,
    pub goal_note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CheckInSummary {
    pub opening_balance_paise: i64,
    pub income_paise: i64,
    pub expense_paise: i64,
    pub investment_paise: i64,
    pub self_transfer_paise: i64,
    pub expected_closing_paise: i64,
    pub actual_bank_balance_paise: i64,
    pub drift_paise: i64,
    pub is_locked: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IngestOutcome {
    pub accepted: usize,
    pub blocked_otp: usize,
    pub blocked_promo: usize,
    pub deduplicated: usize,
    #[serde(default)]
    pub patched_existing: usize,
    pub flagged_duplicates: usize,
    pub routed_to_inbox: usize,
    pub isolated_investments: usize,
    pub isolated_transfers: usize,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PeriodWindow {
    Day,
    Week,
    Month,
}

pub fn format_inr(paise: i64) -> String {
    let neg = paise < 0;
    let abs = paise.unsigned_abs();
    let rupees = abs / 100;
    let rem_paise = abs % 100;
    let formatted_int = format_indian_digits(rupees);
    if neg {
        format!("-₹{formatted_int}.{rem_paise:02}")
    } else {
        format!("₹{formatted_int}.{rem_paise:02}")
    }
}

pub fn format_inr_signed(paise: i64, kind: TxnKind) -> String {
    match kind {
        TxnKind::Income => format!("+{}", format_inr(paise.abs())),
        TxnKind::SelfTransfer => format_inr(paise.abs()),
        TxnKind::Expense | TxnKind::Investment => format!("-{}", format_inr(paise.abs())),
    }
}

pub fn format_indian_digits(n: u64) -> String {
    let s = n.to_string();
    let bytes = s.as_bytes();
    if bytes.len() <= 3 {
        return s;
    }
    let split = bytes.len() - 3;
    let prefix = &s[..split];
    let suffix = &s[split..];
    let mut grouped = String::new();
    let p_bytes = prefix.as_bytes();
    let mut i = 0;
    if p_bytes.len() % 2 == 1 {
        grouped.push(p_bytes[0] as char);
        i = 1;
        if i < p_bytes.len() {
            grouped.push(',');
        }
    }
    while i < p_bytes.len() {
        grouped.push(p_bytes[i] as char);
        grouped.push(p_bytes[i + 1] as char);
        i += 2;
        if i < p_bytes.len() {
            grouped.push(',');
        }
    }
    format!("{grouped},{suffix}")
}
