use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::classifier::{
    classify_indian_transaction, extract_structured_narration, normalize_title_case,
};
use crate::types::{Category, Confidence, MerchantMapping, Transaction, TxnKind, TxnSource};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuardVerdict {
    Allow,
    BlockOtp(&'static str),
    BlockPromo(&'static str),
    BlockNonTransaction(&'static str),
}

#[derive(Debug, Clone)]
pub struct ParsedAlert {
    pub title: String,
    pub merchant: String,
    pub vpa: String,
    pub amount_paise: i64,
    pub txn_kind: TxnKind,
    pub category: Category,
    pub is_autopay: bool,
    pub confidence: Confidence,
    pub needs_review: bool,
    pub reference_id: String,
    pub idempotency_key: String,
    pub source_app: String,
    pub occurred_at_ist: String,
    pub notes: String,
    pub brand_key: String,
    pub account_tail: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MandateEventKind {
    CreatedOrModified,
    PreDebit,
    RevokedOrCancelled,
    Paused,
}

#[derive(Debug, Clone)]
pub struct ParsedMandate {
    pub event_kind: MandateEventKind,
    pub umn: String,
    pub merchant: String,
    pub amount_paise: i64,
    pub due_date: String,
    pub cadence_monthly: bool,
    pub occurred_at_ist: String,
    pub source_app: String,
}

#[derive(Debug, Clone)]
pub enum AlertParseOutcome {
    Transaction(ParsedAlert),
    Mandate(ParsedMandate),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParsedUpiQr {
    pub raw_payload: String,
    pub payee_vpa: String,
    pub payee_name: String,
    pub amount_paise: Option<i64>,
    pub note: String,
    pub mc: String,
    pub tr: String,
    pub orgid: String,
    pub sign: String,
    pub is_verified_merchant: bool,
    pub has_locked_amount: bool,
    pub launch_uri: String,
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let h1 = (bytes[i + 1] as char).to_digit(16);
            let h2 = (bytes[i + 2] as char).to_digit(16);
            if let (Some(a), Some(b)) = (h1, h2) {
                out.push(((a << 4) | b) as u8);
                i += 3;
                continue;
            }
        } else if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn format_upi_amount_param(paise: i64) -> String {
    let rupees = paise / 100;
    let rem = paise % 100;
    if rem == 0 {
        format!("{rupees}")
    } else {
        format!("{rupees}.{rem:02}")
    }
}

pub fn encode_upi_vpa(vpa: &str) -> String {
    let mut out = String::with_capacity(vpa.len());
    for byte in vpa.trim().as_bytes() {
        let ch = *byte as char;
        if ch.is_ascii_alphanumeric() || matches!(ch, '@' | '-' | '_' | '.' | '~') {
            out.push(ch);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

pub fn extract_indian_phone_from_vpa(vpa: &str) -> Option<String> {
    let handle = vpa.trim().split('@').next()?.trim();
    let digits: String = handle.chars().filter(|c| c.is_ascii_digit()).collect();
    if handle.len() == 10
        && digits.len() == 10
        && matches!(digits.chars().next(), Some('6'..='9'))
    {
        return Some(digits);
    }
    if handle.len() == 12
        && digits.len() == 12
        && digits.starts_with("91")
        && matches!(digits.chars().nth(2), Some('6'..='9'))
    {
        return Some(digits[2..].to_string());
    }
    None
}
pub fn encode_uri_component(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.as_bytes() {
        let ch = *byte as char;
        if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.' | '~') {
            out.push(ch);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

pub fn parse_upi_qr(raw: &str) -> Option<ParsedUpiQr> {
    let trimmed = raw.trim();
    if !trimmed.to_ascii_lowercase().starts_with("upi://pay") {
        return None;
    }
    let query = trimmed.split_once('?').map(|(_, q)| q).unwrap_or("");
    let mut payee_vpa = String::new();
    let mut payee_name = String::new();
    let mut amount_str = String::new();
    let mut note = String::new();
    let mut mc = String::new();
    let mut tr = String::new();
    let mut orgid = String::new();
    let mut sign = String::new();

    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            let key = k.trim().to_ascii_lowercase();
            let val = percent_decode(v.trim());
            match key.as_str() {
                "pa" => payee_vpa = val.to_ascii_lowercase(),
                "pn" => payee_name = val,
                "am" => amount_str = val,
                "tn" => note = val,
                "mc" => mc = val,
                "tr" => tr = val,
                "orgid" => orgid = val,
                "sign" => sign = val,
                _ => {}
            }
        }
    }

    if payee_vpa.is_empty() {
        return None;
    }

    let amount_paise = if amount_str.trim().is_empty() {
        None
    } else {
        parse_indian_amount_to_paise(&amount_str)
    };
    let is_verified_merchant = !mc.is_empty() && mc != "0000" && !sign.is_empty();
    let has_locked_amount = is_verified_merchant && amount_paise.is_some();

    if payee_name.trim().is_empty() {
        payee_name = payee_vpa
            .split('@')
            .next()
            .map(clean_title_case)
            .unwrap_or_else(|| "UPI Merchant".into());
    }

    let launch_uri = if is_verified_merchant {
        trimmed.to_string()
    } else {
        build_standard_upi_uri(
            &payee_vpa,
            &payee_name,
            amount_paise.unwrap_or(0),
            &note,
        )
    };

    Some(ParsedUpiQr {
        raw_payload: trimmed.to_string(),
        payee_vpa,
        payee_name,
        amount_paise,
        note,
        mc,
        tr,
        orgid,
        sign,
        is_verified_merchant,
        has_locked_amount,
        launch_uri,
    })
}

pub fn build_standard_upi_uri(
    payee_vpa: &str,
    payee_name: &str,
    amount_paise: i64,
    note: &str,
) -> String {
    let mut uri = format!(
        "upi://pay?pa={}&pn={}&cu=INR",
        encode_upi_vpa(payee_vpa),
        encode_uri_component(payee_name.trim())
    );
    if amount_paise > 0 {
        uri.push_str(&format!("&am={}", format_upi_amount_param(amount_paise)));
    }
    if !note.trim().is_empty() {
        uri.push_str(&format!("&tn={}", encode_uri_component(note.trim())));
    }
    uri
}

pub fn resolve_upi_launch_uri(
    qr: Option<&ParsedUpiQr>,
    edited_vpa: &str,
    edited_name: &str,
    edited_paise: i64,
    edited_note: &str,
) -> String {
    if let Some(parsed_qr) = qr {
        if parsed_qr.is_verified_merchant {
            if parsed_qr.has_locked_amount || edited_paise <= 0 {
                return parsed_qr.raw_payload.clone();
            }
            let sep = if parsed_qr.raw_payload.contains('?') { "&" } else { "?" };
            return format!(
                "{}{}am={}",
                parsed_qr.raw_payload,
                sep,
                format_upi_amount_param(edited_paise)
            );
        }
        // Personal P2P QR: preserve original pa (literal @), pn, cu=INR, mode/purpose/mc/orgid,
        // clean decimal am, and omit tr so unsigned P2P QRs avoid fake/stale reference validation failures.
        if let Some((base, query)) = parsed_qr.raw_payload.split_once('?') {
            let mut pairs: Vec<(String, String)> = Vec::new();
            let mut has_am = false;
            let mut has_tn = false;
            let mut has_cu = false;
            for pair in query.split('&') {
                if pair.is_empty() {
                    continue;
                }
                let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
                let key_lower = k.trim().to_ascii_lowercase();
                match key_lower.as_str() {
                    "pa" => {
                        let raw_pa = percent_decode(v);
                        let clean_pa = if raw_pa.is_empty() { edited_vpa } else { raw_pa.as_str() };
                        pairs.push((k.trim().to_string(), encode_upi_vpa(clean_pa)));
                    }
                    "am" => {
                        if edited_paise > 0 {
                            pairs.push((k.trim().to_string(), format_upi_amount_param(edited_paise)));
                            has_am = true;
                        }
                    }
                    "tn" => {
                        if !edited_note.trim().is_empty() {
                            pairs.push((k.trim().to_string(), encode_uri_component(edited_note.trim())));
                            has_tn = true;
                        }
                    }
                    "tr" => {
                        // Omit unsigned/stale tr on personal P2P QR intents
                    }
                    "cu" => {
                        has_cu = true;
                        pairs.push((k.trim().to_string(), v.trim().to_string()));
                    }
                    _ => pairs.push((k.trim().to_string(), v.trim().to_string())),
                }
            }
            if !has_cu {
                pairs.push(("cu".into(), "INR".into()));
            }
            if edited_paise > 0 && !has_am {
                pairs.push(("am".into(), format_upi_amount_param(edited_paise)));
            }
            if !edited_note.trim().is_empty() && !has_tn {
                pairs.push(("tn".into(), encode_uri_component(edited_note.trim())));
            }
            let query_out: Vec<String> =
                pairs.into_iter().map(|(k, v)| format!("{k}={v}")).collect();
            return format!("{base}?{}", query_out.join("&"));
        }
    }
    build_standard_upi_uri(edited_vpa, edited_name, edited_paise, edited_note)
}

#[derive(Debug, Deserialize)]
struct ShortcutPayload {
    #[serde(alias = "rawText", alias = "text", default)]
    raw_text: String,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    body: Option<String>,
    #[serde(alias = "sourceApp", alias = "packageName", default)]
    source_app: Option<String>,
    #[serde(default)]
    timestamp: Option<String>,
}

fn contains_word(hay_lower: &str, needle: &str) -> bool {
    if needle.contains(' ') {
        return hay_lower.contains(needle);
    }
    hay_lower
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|tok| tok == needle)
}

pub fn normalize_dlt_sender(sender: &str) -> String {
    let mut s = sender.trim().to_ascii_uppercase();
    if s.is_empty() {
        return s;
    }
    let bytes = s.as_bytes();
    if bytes.len() > 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1].is_ascii_alphabetic()
        && bytes[2] == b'-'
    {
        s = s[3..].to_string();
    }
    if s.len() > 2 {
        let tail = s.as_bytes();
        let n = tail.len();
        if tail[n - 2] == b'-' && matches!(tail[n - 1], b'T' | b'S' | b'G' | b'P') {
            s.truncate(n - 2);
        }
    }
    s.trim().to_string()
}

pub fn is_promotional_sender(sender: &str) -> bool {
    let clean = sender.trim();
    if clean.is_empty() {
        return false;
    }
    if clean.to_ascii_uppercase().ends_with("-P") {
        return true;
    }
    let digits_only = clean.strip_prefix('+').unwrap_or(clean);
    (5..=15).contains(&digits_only.len()) && digits_only.chars().all(|c| c.is_ascii_digit())
}

pub fn is_dlt_header(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.contains(' ') {
        return false;
    }
    let upper = trimmed.to_ascii_uppercase();
    let b = upper.as_bytes();
    // Raw DLT sender format like AX-SBIPSG-T, AD-SBIPSG-T, VM-HDFCBK-S
    if b.len() >= 7
        && b.len() <= 16
        && b[0].is_ascii_alphabetic()
        && b[1].is_ascii_alphabetic()
        && b[2] == b'-'
        && (upper.ends_with("-T")
            || upper.ends_with("-S")
            || upper.ends_with("-G")
            || upper.ends_with("-P"))
    {
        return true;
    }
    let norm = normalize_dlt_sender(&upper);
    matches!(
        norm.as_str(),
        "SBIPSG"
            | "SBIINB"
            | "SBICRD"
            | "SBIUPI"
            | "SBIYNO"
            | "HDFCBK"
            | "HDFCBL"
            | "HDFCCC"
            | "ICICIB"
            | "ICICIT"
            | "AXISBK"
            | "AXISBN"
            | "KOTAKB"
            | "KOTAKM"
            | "PNBSMS"
            | "PNBBNK"
            | "BOBSMS"
            | "BOBTXN"
            | "CNRB"
            | "CNRBNK"
            | "IDFCFB"
            | "IDFCBK"
            | "INDBNK"
            | "INDUSB"
            | "YESBNK"
            | "FEDBNK"
            | "FEDB"
            | "AIRBNK"
            | "IPPB"
            | "PAYTMB"
            | "JIOBNK"
            | "FIOMON"
            | "JUPITR"
            | "SLICEB"
            | "ONECARD"
            | "SBIBNK"
            | "SBIBANK"
            | "UBOI"
            | "BOISMS"
            | "CENTBK"
            | "IABANK"
    )
}

fn is_mandate_lifecycle_text(lower: &str) -> bool {
    let has_mandate = lower.contains("upi mandate")
        || lower.contains("upi-mandate")
        || lower.contains("e-mandate")
        || lower.contains("emandate")
        || contains_word(lower, "mandate")
        || contains_word(lower, "autopay")
        || lower.contains("umn:");
    if !has_mandate {
        return false;
    }
    lower.contains("will be debited")
        || lower.contains("pre-debit")
        || lower.contains("pre debit")
        || lower.contains("created")
        || lower.contains("modified")
        || lower.contains("set up")
        || lower.contains("revoked")
        || lower.contains("cancelled")
        || lower.contains("canceled")
        || lower.contains("paused")
        || lower.contains("suspended")
        || lower.contains("deactivated")
        || lower.contains("terminated")
        || lower.contains("debited")
}

/// On-device privacy & 3-layer Anti-Loan / Promo Spam Shield executed BEFORE parsing/storage.
pub fn run_privacy_noise_guard(raw_text: &str) -> GuardVerdict {
    let trimmed = raw_text.trim();
    let lower = trimmed.to_ascii_lowercase();
    if lower.is_empty() {
        return GuardVerdict::BlockNonTransaction("Empty alert text");
    }

    if let Some((prefix, _)) = trimmed.split_once(" · ") {
        if is_promotional_sender(prefix) {
            return GuardVerdict::BlockPromo("Blocked promotional or numeric SMS sender");
        }
    }

    const URL_MARKERS: &[&str] = &[
        "http://",
        "https://",
        "bit.ly",
        "tinyurl",
        "wa.me",
        "click here",
        "tap here",
        "download app",
    ];
    if URL_MARKERS.iter().any(|k| lower.contains(k)) {
        return GuardVerdict::BlockPromo("Blocked link/phishing spam alert before storage");
    }

    const OTP_KEYWORDS: &[&str] = &[
        "otp",
        "one time password",
        "one-time password",
        "verification code",
        "verify your",
        "security code",
        "login code",
        "do not share",
        "never share this code",
        "valid for 5 min",
        "valid for 10 min",
    ];
    if OTP_KEYWORDS.iter().any(|k| contains_word(&lower, k)) {
        return GuardVerdict::BlockOtp("Blocked OTP / verification code before storage");
    }

    let is_mandate = is_mandate_lifecycle_text(&lower);
    let is_genuine_cashback = lower.contains("cashback")
        && ["credited", "deposited", "received"]
            .iter()
            .any(|v| contains_word(&lower, v))
        && ["a/c", "acct", "account", "upi", "bank", "wallet"]
            .iter()
            .any(|c| lower.contains(c));

    const HARD_COLLECT_AND_SPAM: &[&str] = &[
        "has requested",
        "requesting",
        "collect request",
        "requested rs",
        "requested ₹",
        "requested inr",
        "pre-approved",
        "preapproved",
        "loan",
        "apply now",
        "grab",
        "claim now",
        "credit limit",
        "disbursal",
        "instant cash",
        "wallet bonus",
        "offer",
        "win",
        "reward",
        "congratulations",
        "kyc update",
        "verify now",
        "scratch card",
        "use code",
        "coupon",
        "declined",
        "failed",
        "unsuccessful",
        "insufficient",
    ];
    if HARD_COLLECT_AND_SPAM
        .iter()
        .any(|k| contains_word(&lower, k))
    {
        return GuardVerdict::BlockPromo("Blocked promo, loan bait, collect request, or failed alert");
    }

    if !is_mandate
        && ["due on", "reminder", "due reminder"]
            .iter()
            .any(|k| contains_word(&lower, k))
    {
        return GuardVerdict::BlockPromo("Blocked non-transaction reminder notice");
    }

    if contains_word(&lower, "cashback") && !is_genuine_cashback {
        return GuardVerdict::BlockPromo("Blocked promotional cashback offer");
    }

    let is_pure_balance_or_stmt = ["available balance", "avail bal", "e-statement"]
        .iter()
        .any(|k| contains_word(&lower, k));
    let has_action_verb = [
        "debited", "credited", "spent", "paid", "withdrawn", "deposited", "refunded",
    ]
    .iter()
    .any(|v| contains_word(&lower, v));
    if !is_mandate && is_pure_balance_or_stmt && !has_action_verb {
        return GuardVerdict::BlockPromo("Blocked non-transaction balance/statement notice");
    }

    GuardVerdict::Allow
}

pub fn sha256_hex(input: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(input.as_bytes());
    let digest = hasher.finalize();
    let mut out = String::with_capacity(64);
    for byte in digest {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

pub fn classify_txn_kind(raw_text: &str, vpa: &str, is_credit: bool) -> TxnKind {
    classify_indian_transaction(raw_text, "", vpa, "", is_credit, None).txn_kind
}

pub fn infer_category_and_brand(
    merchant: &str,
    vpa: &str,
    raw_text: &str,
    kind: TxnKind,
) -> (Category, String, bool) {
    let is_credit = kind == TxnKind::Income;
    let c = classify_indian_transaction(raw_text, merchant, vpa, "", is_credit, None);
    match kind {
        TxnKind::Investment => (Category::Investment, c.brand_key, true),
        TxnKind::SelfTransfer => (Category::Transfer, "transfer".into(), false),
        TxnKind::Income => {
            let b = if c.brand_key == "clave"
                || c.brand_key == "bank_in"
                || c.brand_key == "sip"
            {
                c.brand_key
            } else {
                "salary".into()
            };
            (Category::Salary, b, false)
        }
        TxnKind::Expense => (c.category, c.brand_key, c.is_autopay),
    }
}

pub fn parse_indian_amount_to_paise(text: &str) -> Option<i64> {
    let lower = text.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let chars: Vec<char> = text.chars().collect();
    let lower_chars: Vec<char> = lower.chars().collect();

    // First look for explicit currency tokens: ₹, rs., rs, inr
    for i in 0..lower_chars.len() {
        let is_currency = lower_chars[i] == '₹'
            || (i + 2 < lower_chars.len()
                && lower_chars[i] == 'i'
                && lower_chars[i + 1] == 'n'
                && lower_chars[i + 2] == 'r')
            || (i + 1 < lower_chars.len()
                && lower_chars[i] == 'r'
                && lower_chars[i + 1] == 's'
                && (i + 2 >= lower_chars.len()
                    || lower_chars[i + 2] == '.'
                    || lower_chars[i + 2].is_whitespace()
                    || lower_chars[i + 2].is_ascii_digit()));

        if is_currency {
            let mut j = i + 1;
            if lower_chars[i] == 'i' {
                j = i + 3;
            } else if lower_chars[i] == 'r' {
                j = i + 2;
                if j < lower_chars.len() && lower_chars[j] == '.' {
                    j += 1;
                }
            }
            while j < chars.len() && (chars[j].is_whitespace() || chars[j] == ':') {
                j += 1;
            }
            if let Some(paise) = extract_number_at(&chars, j) {
                if paise > 0 {
                    return Some(paise);
                }
            }
        }
    }

    // SBI-style action verb followed directly by amount without Rs/INR prefix: "debited by 245.00"
    let lbytes = lower.as_bytes();
    for verb in ["debited by ", "credited by ", "debited for ", "credited for ", "debited with ", "credited with "] {
        if let Some(pos) = lower.find(verb) {
            let mut j = pos + verb.len();
            while j < lbytes.len() && lbytes[j].is_ascii_whitespace() {
                j += 1;
            }
            let char_idx = lower[..j].chars().count();
            if let Some(paise) = extract_number_at(&chars, char_idx) {
                if paise > 0 {
                    return Some(paise);
                }
            }
        }
    }

    // Fallback for clean numeric string (e.g., CSV amount column like "1,36,500.00" or "-485.00")
    let trimmed = text.trim();
    if trimmed.chars().all(|c| {
        c.is_ascii_digit() || c == ',' || c == '.' || c == '-' || c == '+' || c == '₹' || c == ' '
    }) {
        let cleaned: String = trimmed
            .chars()
            .filter(|c| c.is_ascii_digit() || *c == '.')
            .collect();
        if !cleaned.is_empty() {
            return parse_decimal_rupees(&cleaned);
        }
    }
    let _ = bytes;
    None
}

fn extract_number_at(chars: &[char], start: usize) -> Option<i64> {
    if start >= chars.len() || !chars[start].is_ascii_digit() {
        return None;
    }
    let mut num = String::new();
    let mut seen_dot = false;
    let mut k = start;
    while k < chars.len() {
        let ch = chars[k];
        if ch.is_ascii_digit() {
            num.push(ch);
        } else if ch == ',' {
            // Skip Indian/Western grouping commas
        } else if ch == '.' && !seen_dot {
            seen_dot = true;
            num.push('.');
        } else {
            break;
        }
        k += 1;
    }
    parse_decimal_rupees(&num)
}

fn parse_decimal_rupees(raw: &str) -> Option<i64> {
    let raw = raw.trim_end_matches('.');
    if raw.is_empty() {
        return None;
    }
    if let Some((int_part, frac_part)) = raw.split_once('.') {
        let rupees: i64 = int_part.parse().ok()?;
        let mut frac = frac_part.chars().take(2).collect::<String>();
        while frac.len() < 2 {
            frac.push('0');
        }
        let paise: i64 = frac.parse().ok()?;
        Some(rupees * 100 + paise)
    } else {
        let rupees: i64 = raw.parse().ok()?;
        Some(rupees * 100)
    }
}

pub fn extract_vpa(text: &str) -> Option<String> {
    for token in text.split(|c: char| {
        c.is_whitespace() || matches!(c, ',' | ';' | '(' | ')' | '[' | ']' | '<' | '>' | '"' | '\'')
    }) {
        let clean = token.trim_matches(|c: char| c == '.' || c == ':');
        if let Some((left, right)) = clean.split_once('@') {
            if left.len() >= 2
                && right.len() >= 2
                && !left.contains('@')
                && !right.contains('@')
                && !right.contains('.') // UPI handles rarely have dots except bank domains; keep email out if gmail/yahoo
                && left.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
                && right.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
            {
                return Some(clean.to_ascii_lowercase());
            }
        }
    }
    None
}

pub fn extract_account_tail(text: &str) -> String {
    let lower = text.to_ascii_lowercase();
    for tok in lower.split(|c: char| {
        c.is_whitespace() || matches!(c, ',' | ';' | '.' | '(' | ')' | '[' | ']' | ':' | '-')
    }) {
        let clean = tok.trim();
        if clean.len() >= 4 && (clean.starts_with('x') || clean.starts_with('*')) {
            let trimmed_x = clean.trim_start_matches(|c| c == 'x' || c == '*');
            if (3..=4).contains(&trimmed_x.len())
                && trimmed_x.chars().all(|c| c.is_ascii_digit())
            {
                return trimmed_x.to_string();
            }
        }
    }
    // Check "a/c ending 1234" or "card ending 4512"
    for marker in ["ending ", "card *", "a/c no. ", "a/c no "] {
        if let Some(pos) = lower.find(marker) {
            let rest = lower[pos + marker.len()..].trim();
            let digits: String = rest
                .trim_start_matches(|c| c == 'x' || c == '*')
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect();
            if (3..=4).contains(&digits.len()) {
                return digits;
            }
        }
    }
    String::new()
}

pub fn extract_mandate_umn(text: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    for marker in ["umn:", "umn "] {
        if let Some(pos) = lower.find(marker) {
            let rest = text[pos + marker.len()..].trim_start();
            let umn: String = rest
                .chars()
                .take_while(|c| !c.is_whitespace() && !matches!(c, ',' | ')' | ']' | ';' | '"'))
                .collect();
            let umn = umn.trim_end_matches('.');
            if umn.len() >= 6 {
                return Some(umn.to_string());
            }
        }
    }
    None
}

pub fn extract_utr_reference(text: &str) -> Option<String> {
    let upper = text.to_ascii_uppercase();

    // 1. [UPI/REVERSAL/<utr>/<hhmm>] or UPI/CR/<utr> / UPI/DR/<utr> / UPI/REV/<utr>
    for prefix in ["UPI/REVERSAL/", "UPI/REV/", "UPI/CR/", "UPI/DR/"] {
        if let Some(pos) = upper.find(prefix) {
            let rest = &text[pos + prefix.len()..];
            let seg = rest
                .split(|c: char| matches!(c, '/' | ']' | ' ' | ',' | ';'))
                .next()
                .unwrap_or("")
                .trim();
            if seg.len() >= 8 && seg.chars().all(|c| c.is_ascii_alphanumeric()) {
                return Some(seg.to_string());
            }
        }
    }

    // 2. Explicit labels: IMPS Ref#, Refno, Ref No, UTR, Txn ID
    let lower = text.to_ascii_lowercase();
    for marker in [
        "imps ref#",
        "imps ref no",
        "imps ref",
        "refno",
        "ref no.",
        "ref no",
        "ref#",
        "utr:",
        "utr no",
        "utr ",
        "txn id",
        "transaction id",
        "rrn",
    ] {
        if let Some(pos) = lower.find(marker) {
            let mut rest = &text[pos + marker.len()..];
            rest = rest.trim_start_matches(|c: char| {
                c.is_whitespace() || matches!(c, ':' | '#' | '.' | '-' | '/')
            });
            let tok: String = rest
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric())
                .collect();
            if tok.len() >= 8
                && (tok.chars().all(|c| c.is_ascii_digit())
                    || tok.to_ascii_uppercase().starts_with("CMS")
                    || (tok.len() >= 11 && tok.chars().filter(|c| c.is_ascii_digit()).count() >= 8))
            {
                return Some(tok);
            }
        }
    }

    // 3. NEFT*IFSC*CMS123456*ENTITY
    for tok in text.split(|c: char| c.is_whitespace() || matches!(c, '*' | '/' | ',' | ')' | '(')) {
        let up = tok.trim().to_ascii_uppercase();
        if up.starts_with("CMS") && up.len() >= 8 && up[3..].chars().all(|c| c.is_ascii_digit()) {
            return Some(tok.trim().to_string());
        }
    }

    // 4. Fallback: exact 12-digit UPI RRN/UTR
    for token in text.split(|c: char| !c.is_ascii_alphanumeric()) {
        if token.len() == 12 && token.chars().all(|c| c.is_ascii_digit()) {
            return Some(token.to_string());
        }
    }
    None
}

pub fn is_placeholder_counterparty(name: &str) -> bool {
    let trimmed = name.trim();
    if trimmed.is_empty() || is_dlt_header(trimmed) {
        return true;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.ends_with(" bank")
        || lower.ends_with(" bank a")
        || lower.ends_with(" bank a/c")
        || lower.ends_with(" payments bank")
        || lower.ends_with(" payments bank a")
        || lower.contains("bank a/c")
    {
        return true;
    }
    if parse_indian_amount_to_paise(trimmed).is_some()
        || lower.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | ',' | '-' | '/' | 'x' | '*'))
        || ((lower.starts_with('x') || lower.starts_with('*'))
            && lower.chars().filter(|c| c.is_ascii_digit()).count() >= 3
            && !lower.contains(' '))
    {
        return true;
    }
    matches!(
        lower.as_str(),
        "" | "you"
            | "your"
            | "your account"
            | "your a/c"
            | "your a"
            | "me"
            | "self"
            | "local merchant"
            | "upi merchant"
            | "unknown upi payee"
            | "rs"
            | "rs."
            | "inr"
            | "rupees"
            | "rupee"
            | "amount"
            | "amt"
            | "bank"
            | "sbi"
            | "sbi bank"
            | "hdfc"
            | "hdfc bank"
            | "icici"
            | "icici bank"
            | "axis"
            | "axis bank"
            | "kotak"
            | "kotak bank"
            | "pnb"
            | "bob"
            | "canara"
            | "idfc"
            | "indusind"
            | "yes bank"
            | "federal"
            | "a/c"
            | "acct"
            | "account"
            | "transfer"
            | "by transfer"
            | "by a/c"
            | "debit"
            | "debited"
            | "credit"
            | "credited"
            | "credit for"
            | "has credit"
            | "upi"
            | "imps"
            | "neft"
            | "rtgs"
            | "atm"
            | "pos"
            | "mandate"
            | "upi mandate"
            | "autopay"
            | "ref"
            | "refno"
            | "ref no"
            | "utr"
            | "txns"
            | "txn"
            | "bal"
            | "avl bal"
            | "available balance"
            | "mobile"
            | "linked to"
            | "a/c linked"
            | "customer"
            | "dear customer"
            | "user"
            | "bank sms"
            | "not done"
            | "if not done"
    )
}

pub fn is_generic_notification_title(title: &str) -> bool {
    let trimmed = title.trim();
    if trimmed.is_empty() || is_dlt_header(trimmed) {
        return true;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.ends_with(" bank")
        || lower.ends_with(" bank a")
        || lower.ends_with(" bank a/c")
        || lower.ends_with(" payments bank")
        || lower.ends_with(" payments bank a")
        || lower.contains("bank a/c")
    {
        return true;
    }
    [
        "phonepe",
        "gpay",
        "google pay",
        "paytm",
        "bhim",
        "cred",
        "amazon pay",
        "whatsapp",
        "bank sms",
        "money transfer successful",
        "payment successful",
        "payment received",
        "transaction alert",
        "alert",
        "upi",
        "sbi",
        "state bank of india",
        "hdfc bank",
        "icici bank",
        "axis bank",
        "kotak bank",
    ]
    .iter()
    .any(|g| lower == *g || lower.starts_with(&format!("{g} ")))
}

fn trim_trailing_bank_clauses(s: &str) -> &str {
    let lower = s.to_ascii_lowercase();
    let mut end_idx = s.len();
    for stop in [
        " via ",
        " on ",
        " refno",
        " ref no",
        " ref#",
        " ref ",
        " (imps",
        " (ref",
        " (utr",
        " upi ",
        " utr ",
        " bal ",
        " avl ",
        " avbl",
        " available bal",
        " if not done",
        " not you",
        " -sbi",
        " -hdfc",
        " -icici",
        " -axis",
        " -kotak",
        " sms block",
    ] {
        if let Some(pos) = lower.find(stop) {
            end_idx = end_idx.min(pos);
        }
    }
    s[..end_idx]
        .trim()
        .trim_matches(|c: char| matches!(c, '.' | ',' | ';' | '-' | ')' | '('))
        .trim()
}

fn extract_bank_sms_counterparty(body: &str) -> String {
    let lower = body.to_ascii_lowercase();

    // 1. Reversal tags stay empty so classifier assigns clean "UPI Reversal · Refund"
    if lower.contains("upi/reversal") || lower.contains("upi/rev/") {
        return String::new();
    }

    // 2. SBI IMPS/credit linked mobile: "by a/c linked to mobile 1XXXXXX111-MYNTRA DES (IMPS Ref# 633819761716)"
    for marker in ["linked to mobile ", "a/c linked to ", "linked to "] {
        if let Some(pos) = lower.find(marker) {
            let rest = body[pos + marker.len()..].trim();
            if let Some((_, rhs)) = rest.split_once('-') {
                let first_seg = rhs
                    .split(&['\n', '|', ';'][..])
                    .next()
                    .unwrap_or("")
                    .trim();
                let cleaned = trim_trailing_bank_clauses(first_seg);
                let cleaned = cleaned.strip_suffix(" DES").unwrap_or(cleaned).trim();
                if !cleaned.is_empty() && !is_placeholder_counterparty(cleaned) {
                    return clean_title_case(cleaned);
                }
            }
        }
    }

    // 3. SBI / ICICI / HDFC explicit transfer target: "trf to <NAME> Refno", "transfer to <NAME> Ref"
    for marker in ["trf to ", "transferred to ", "transfer to "] {
        if let Some(pos) = lower.find(marker) {
            let rest = body[pos + marker.len()..].trim();
            let cand = rest
                .split(&['.', '\n', '|', ';'][..])
                .next()
                .unwrap_or("")
                .trim();
            let sliced = trim_trailing_bank_clauses(cand);
            if !sliced.is_empty()
                && sliced.len() <= 48
                && !sliced.contains('@')
                && !is_placeholder_counterparty(sliced)
            {
                return clean_title_case(sliced);
            }
        }
    }

    // 4. VPA with friendly name in parens: "VPA swiggy@axisbank (Swiggy)"
    if let Some(vpa_pos) = lower.find("vpa ") {
        let rest = &body[vpa_pos + 4..];
        if let Some(lp) = rest.find('(') {
            if lp < 56 {
                if let Some(rp) = rest[lp + 1..].find(')') {
                    let inside = trim_trailing_bank_clauses(&rest[lp + 1..lp + 1 + rp]);
                    if !inside.is_empty() && !is_placeholder_counterparty(inside) {
                        return clean_title_case(inside);
                    }
                }
            }
        }
    }

    // 5. "Info: UPI/<utr>/<NAME>" or "Info: <NAME>"
    for marker in ["info:", "info "] {
        if let Some(pos) = lower.find(marker) {
            let rest = body[pos + marker.len()..].trim();
            let first = rest
                .split(&['.', '\n', '|', ';'][..])
                .next()
                .unwrap_or("")
                .trim();
            if first.to_ascii_uppercase().starts_with("UPI/") || first.to_ascii_uppercase().starts_with("UPI-") {
                let structured = extract_structured_narration(first);
                if !structured.counterparty.is_empty()
                    && !is_placeholder_counterparty(&structured.counterparty)
                {
                    return normalize_title_case(&structured.counterparty);
                }
            } else {
                let sliced = trim_trailing_bank_clauses(first);
                if !sliced.is_empty() && !is_placeholder_counterparty(sliced) && !sliced.contains('@') {
                    return clean_title_case(sliced);
                }
            }
        }
    }

    // 6. Embedded NEFT* / IMPS* / RTGS*
    for prefix in ["NEFT*", "IMPS*", "RTGS*"] {
        if let Some(pos) = body.to_ascii_uppercase().find(prefix) {
            let rest = body[pos..]
                .split(&[' ', '.', ',', ';', '\n'][..])
                .next()
                .unwrap_or("");
            let structured = extract_structured_narration(rest);
            if !structured.counterparty.is_empty()
                && !is_placeholder_counterparty(&structured.counterparty)
            {
                return normalize_title_case(&structured.counterparty);
            }
        }
    }

    // 7. Card / POS merchant: "spent at <MERCHANT> on" / "at <MERCHANT> on"
    for marker in ["spent at ", "used at ", " at "] {
        if let Some(pos) = lower.find(marker) {
            let rest = body[pos + marker.len()..].trim();
            let cand = rest
                .split(&['.', '\n', '|', ';'][..])
                .next()
                .unwrap_or("")
                .trim();
            let sliced = trim_trailing_bank_clauses(cand);
            if !sliced.is_empty()
                && sliced.len() <= 48
                && !sliced.contains('@')
                && !is_placeholder_counterparty(sliced)
            {
                return clean_title_case(sliced);
            }
        }
    }

    String::new()
}

fn extract_merchant_phrase(text: &str) -> String {
    let bank_extracted = extract_bank_sms_counterparty(text);
    if !bank_extracted.is_empty() {
        return bank_extracted;
    }

    let lower = text.to_ascii_lowercase();
    let is_cred = detect_credit(text);
    // On debits, "from <My Bank A/c>" is the user's own account, never the merchant!
    let markers: &[&str] = if is_cred {
        &[" received from ", " from ", " by ", " towards ", " to ", " at ", " vpa ", " for "]
    } else {
        &[" paid to ", " sent to ", " towards ", " to ", " at ", " vpa ", " for "]
    };
    // Never extract currency tokens ("Rs 15,000.00") after "for " / "of "
    for marker in markers {
        let mut search_from = 0usize;
        while let Some(rel_pos) = lower[search_from..].find(marker) {
            let pos = search_from + rel_pos;
            let start = pos + marker.len();
            search_from = start;
            let rest = &text[start..];
            let candidate = rest
                .split(&['.', '\n', '|', ';'][..])
                .next()
                .unwrap_or("")
                .trim();
            let sliced = trim_trailing_bank_clauses(candidate);
            if !sliced.is_empty()
                && sliced.len() <= 48
                && !sliced.contains('@')
                && !sliced.to_ascii_lowercase().starts_with("rs")
                && !sliced.to_ascii_lowercase().starts_with("inr")
                && !sliced.starts_with('₹')
                && !is_placeholder_counterparty(sliced)
            {
                return clean_title_case(sliced);
            }
        }
    }
    String::new()
}

fn clean_title_case(s: &str) -> String {
    s.split_whitespace()
        .map(|w| {
            let lower = w.to_ascii_lowercase();
            let mut cs = lower.chars();
            match cs.next() {
                None => String::new(),
                Some(first) => first.to_uppercase().collect::<String>() + cs.as_str(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn detect_credit(raw_text: &str) -> bool {
    let lower = raw_text.to_ascii_lowercase();

    // Explicit credit, reversal & refund markers ALWAYS override generic debit words
    const EXPLICIT_CREDIT_MARKERS: &[&str] = &[
        "has credit",
        "credit for",
        "credited by",
        "credited with",
        "credited to",
        "is credited",
        "has been credited",
        "credited in",
        "credited",
        "upi/reversal",
        "reversal",
        "refunded",
        "refund",
        "cashback credited",
        "cashback deposited",
        "to you",
        "sent you",
        "paid you",
        "received from",
        "received ₹",
        "received rs",
        "received inr",
        "money received",
        "got ₹",
        "got rs",
        "salary",
        "deposited",
    ];
    if EXPLICIT_CREDIT_MARKERS.iter().any(|k| lower.contains(k)) {
        return true;
    }

    if lower.contains("credit card") {
        return false;
    }

    let has_credit = lower.contains("received");
    let has_debit = [
        "has been sent to",
        "sent to ",
        "has a debit",
        "debited",
        "spent",
        "paid",
        "sent ",
        "transferred to",
        "autopay",
    ]
    .iter()
    .any(|k| lower.contains(k));
    has_credit && !has_debit
}

fn month_num_from_abbr(tok: &str) -> Option<u32> {
    match tok.trim().to_ascii_lowercase().get(..3)? {
        "jan" => Some(1),
        "feb" => Some(2),
        "mar" => Some(3),
        "apr" => Some(4),
        "may" => Some(5),
        "jun" => Some(6),
        "jul" => Some(7),
        "aug" => Some(8),
        "sep" => Some(9),
        "oct" => Some(10),
        "nov" => Some(11),
        "dec" => Some(12),
        _ => None,
    }
}

pub fn normalize_indian_date_str(raw: &str) -> Option<String> {
    let t = raw
        .trim()
        .split_whitespace()
        .next()
        .unwrap_or(raw.trim())
        .trim_end_matches(&['.', ',', ';'][..]);
    if !t.is_ascii() {
        return None;
    }
    if t.len() >= 10 && t.chars().nth(4) == Some('-') {
        let base = &t[..10];
        let y: u32 = base[..4].parse().ok()?;
        let m: u32 = base[5..7].parse().ok()?;
        let d: u32 = base[8..10].parse().ok()?;
        if (1990..=2099).contains(&y) && (1..=12).contains(&m) && (1..=31).contains(&d) {
            return Some(format!("{y:04}-{m:02}-{d:02}T12:00:00+05:30"));
        }
    }

    // Compact SBI format: 04Dec26 or 04Dec2026
    if (t.len() == 7 || t.len() == 9)
        && t[..2].chars().all(|c| c.is_ascii_digit())
        && t[2..5].chars().all(|c| c.is_ascii_alphabetic())
        && t[5..].chars().all(|c| c.is_ascii_digit())
    {
        let d: u32 = t[..2].parse().ok()?;
        let m: u32 = month_num_from_abbr(&t[2..5])?;
        let raw_y: u32 = t[5..].parse().ok()?;
        let y = if raw_y < 100 { 2000 + raw_y } else { raw_y };
        if (1990..=2099).contains(&y) && (1..=12).contains(&m) && (1..=31).contains(&d) {
            return Some(format!("{y:04}-{m:02}-{d:02}T12:00:00+05:30"));
        }
    }

    // DD-MM-YYYY, DD/MM/YYYY, DD-MM-YY, DD/MM/YY, DD-MMM-YYYY, DD-MMM-YY
    let sep = if t.contains('-') {
        '-'
    } else if t.contains('/') {
        '/'
    } else {
        return None;
    };
    let parts: Vec<&str> = t.split(sep).map(str::trim).collect();
    if parts.len() != 3 {
        return None;
    }
    let d: u32 = parts[0].parse().ok()?;
    let m: u32 = if let Ok(num) = parts[1].parse::<u32>() {
        num
    } else {
        month_num_from_abbr(parts[1])?
    };
    let raw_y: u32 = parts[2].parse().ok()?;
    let y = if raw_y < 100 {
        if raw_y <= 50 { 2000 + raw_y } else { 1900 + raw_y }
    } else {
        raw_y
    };
    if (1990..=2099).contains(&y) && (1..=12).contains(&m) && (1..=31).contains(&d) {
        Some(format!("{y:04}-{m:02}-{d:02}T12:00:00+05:30"))
    } else {
        None
    }
}

fn normalize_timestamp_ist(ts: Option<&str>, fallback: &str) -> String {
    match ts.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) if raw.contains("+05:30") => raw.to_string(),
        Some(raw) if raw.contains('T') => {
            let base = raw.trim_end_matches('Z');
            format!("{base}+05:30")
        }
        Some(raw) => {
            // Try DD Mon YYYY (space separated)
            let space_parts: Vec<&str> = raw.split_whitespace().collect();
            if space_parts.len() >= 3 {
                if let (Ok(d), Some(m), Ok(raw_y)) = (
                    space_parts[0].parse::<u32>(),
                    month_num_from_abbr(space_parts[1]),
                    space_parts[2].parse::<u32>(),
                ) {
                    let y = if raw_y < 100 { 2000 + raw_y } else { raw_y };
                    if (1990..=2099).contains(&y) && (1..=12).contains(&m) && (1..=31).contains(&d) {
                        return format!("{y:04}-{m:02}-{d:02}T12:00:00+05:30");
                    }
                }
            }
            normalize_indian_date_str(raw).unwrap_or_else(|| fallback.to_string())
        }
        None => fallback.to_string(),
    }
}

fn extract_body_date_ist(body: &str) -> Option<String> {
    let lower = body.to_ascii_lowercase();
    for marker in [" on ", " dt ", " date "] {
        if let Some(pos) = lower.find(marker) {
            let tok = body[pos + marker.len()..]
                .split_whitespace()
                .next()
                .unwrap_or("")
                .trim_matches(|c: char| matches!(c, '.' | ',' | ';' | ')' | '('));
            if let Some(iso) = normalize_indian_date_str(tok) {
                return Some(iso);
            }
        }
    }
    for tok in body.split_whitespace() {
        let clean = tok.trim_matches(|c: char| matches!(c, '.' | ',' | ';' | ')' | '('));
        if clean.contains('/') || clean.contains('-') || (clean.len() == 7 || clean.len() == 9) {
            if let Some(iso) = normalize_indian_date_str(clean) {
                return Some(iso);
            }
        }
    }
    None
}

fn extract_mandate_merchant(body: &str) -> String {
    let lower = body.to_ascii_lowercase();
    for marker in [" towards ", " for ", " to ", " by "] {
        if let Some(pos) = lower.find(marker) {
            let rest = body[pos + marker.len()..].trim();
            let mut slice = rest
                .split(&['.', '\n', '|', ';', '('][..])
                .next()
                .unwrap_or("")
                .trim();
            for tail in [" upi mandate", " e-mandate", " mandate", " autopay", " is ", " has ", " will "] {
                if let Some(tp) = slice.to_ascii_lowercase().find(tail) {
                    slice = slice[..tp].trim();
                }
            }
            let slice = trim_trailing_bank_clauses(slice);
            if !slice.is_empty()
                && slice.len() <= 48
                && !slice.to_ascii_lowercase().starts_with("your ")
                && !is_placeholder_counterparty(slice)
            {
                return clean_title_case(slice);
            }
        }
    }
    String::new()
}

fn try_parse_mandate_notice(
    clean_body: &str,
    raw_text: &str,
    source_app: &str,
    occurred_at_ist: &str,
) -> Option<ParsedMandate> {
    let lower = clean_body.to_ascii_lowercase();
    let has_mandate_marker = lower.contains("upi mandate")
        || lower.contains("upi-mandate")
        || lower.contains("e-mandate")
        || lower.contains("emandate")
        || contains_word(&lower, "mandate")
        || contains_word(&lower, "autopay")
        || lower.contains("umn:");
    if !has_mandate_marker {
        return None;
    }

    let is_pre_debit = lower.contains("will be debited")
        || lower.contains("pre-debit")
        || lower.contains("pre debit")
        || (lower.contains("upcoming") && lower.contains("mandate"));

    let is_executed_debit = !is_pre_debit
        && [
            "debited by",
            "has been debited",
            "debited from",
            "debited for",
            "auto-debited",
            "charged",
            "deducted",
        ]
        .iter()
        .any(|v| lower.contains(v));

    if is_executed_debit {
        return None;
    }

    let event_kind = if is_pre_debit {
        MandateEventKind::PreDebit
    } else if [
        "revoked",
        "cancelled",
        "canceled",
        "terminated",
        "deactivated",
        "deleted",
    ]
    .iter()
    .any(|v| contains_word(&lower, v))
    {
        MandateEventKind::RevokedOrCancelled
    } else if contains_word(&lower, "paused") || contains_word(&lower, "suspended") {
        MandateEventKind::Paused
    } else if [
        "created",
        "modified",
        "set up",
        "setup",
        "successfully",
        "approved",
        "active",
    ]
    .iter()
    .any(|v| lower.contains(v))
    {
        MandateEventKind::CreatedOrModified
    } else {
        return None;
    };

    let umn = extract_mandate_umn(raw_text)
        .or_else(|| extract_vpa(raw_text))
        .unwrap_or_default();
    let amount_paise = parse_indian_amount_to_paise(clean_body).unwrap_or(0);
    let due_date = extract_body_date_ist(clean_body)
        .unwrap_or_else(|| occurred_at_ist.to_string())
        .get(..10)
        .unwrap_or("2026-12-15")
        .to_string();

    let party_hint = extract_mandate_merchant(clean_body);
    let classified = classify_indian_transaction(raw_text, &party_hint, "", "", false, None);
    let merchant = if !party_hint.is_empty() && !is_placeholder_counterparty(&party_hint) {
        if classified.needs_review {
            party_hint
        } else {
            classified.merchant
        }
    } else if !classified.merchant.is_empty() && !classified.merchant.starts_with("Bank Transfer") {
        classified.merchant
    } else {
        "UPI Mandate".into()
    };

    Some(ParsedMandate {
        event_kind,
        umn,
        merchant,
        amount_paise,
        due_date,
        cadence_monthly: !lower.contains("one-time") && !lower.contains("once"),
        occurred_at_ist: occurred_at_ist.to_string(),
        source_app: source_app.to_string(),
    })
}

fn mapping_matches_candidate(
    m: &MerchantMapping,
    vpa: &str,
    phone_key: Option<&str>,
    extracted_name: &str,
    clean_body_lower: &str,
) -> bool {
    if !vpa.is_empty() && m.vpa_or_key.eq_ignore_ascii_case(vpa) {
        return true;
    }
    if let Some(pk) = phone_key {
        if m.vpa_or_key.eq_ignore_ascii_case(pk) {
            return true;
        }
    }
    if !extracted_name.is_empty() && m.vpa_or_key.eq_ignore_ascii_case(extracted_name) {
        return true;
    }
    let name_key = if !extracted_name.is_empty() {
        Some(format!("name:{}", extracted_name.to_ascii_lowercase()))
    } else {
        None
    };
    if let Some(ref nk) = name_key {
        if m.vpa_or_key.eq_ignore_ascii_case(nk) {
            return true;
        }
    }
    for alias in &m.match_aliases {
        let al = alias.trim();
        if al.is_empty() {
            continue;
        }
        if !vpa.is_empty() && al.eq_ignore_ascii_case(vpa) {
            return true;
        }
        if let Some(pk) = phone_key {
            if al.eq_ignore_ascii_case(pk) {
                return true;
            }
        }
        if !extracted_name.is_empty() && al.eq_ignore_ascii_case(extracted_name) {
            return true;
        }
        if let Some(ref nk) = name_key {
            if al.eq_ignore_ascii_case(nk) {
                return true;
            }
        }
        if al.len() >= 5 && clean_body_lower.contains(&al.to_ascii_lowercase()) {
            return true;
        }
    }
    false
}

pub fn parse_alert_or_mandate(
    raw_input: &str,
    mappings: &[MerchantMapping],
    now_ist: &str,
) -> Result<AlertParseOutcome, GuardVerdict> {
    let trimmed = raw_input.trim();
    let (notif_title, body_text, raw_text, source_app, ts_opt) = if trimmed.starts_with('{') {
        match serde_json::from_str::<ShortcutPayload>(trimmed) {
            Ok(p) => {
                let t = p.title.unwrap_or_default().trim().to_string();
                let b = p.body.unwrap_or_default().trim().to_string();
                let combined = if !p.raw_text.trim().is_empty() {
                    p.raw_text
                } else {
                    match (t.is_empty(), b.is_empty()) {
                        (false, false) => format!("{t} · {b}"),
                        (false, true) => t.clone(),
                        _ => b.clone(),
                    }
                };
                (
                    t,
                    b,
                    combined,
                    p.source_app.unwrap_or_else(|| "iOS_Shortcut".into()),
                    p.timestamp,
                )
            }
            Err(_) => (String::new(), String::new(), trimmed.to_string(), "UPI_ALERT".into(), None),
        }
    } else {
        (String::new(), String::new(), trimmed.to_string(), "UPI_ALERT".into(), None)
    };

    // Separate DLT sender prefix from SMS body without ever letting DLT headers pollute titles or idempotency keys
    let raw_title = if !notif_title.is_empty() {
        notif_title
    } else if let Some((prefix, _)) = raw_text.split_once(" · ") {
        prefix.trim().to_string()
    } else {
        String::new()
    };
    let effective_body = if !body_text.is_empty() {
        body_text
    } else if let Some((_, rest)) = raw_text.split_once(" · ") {
        rest.trim().to_string()
    } else {
        raw_text.clone()
    };
    let normalized_sender = if is_dlt_header(&raw_title) {
        normalize_dlt_sender(&raw_title)
    } else {
        raw_title.clone()
    };
    let sanitized_raw = if !normalized_sender.is_empty() && !effective_body.is_empty() {
        if raw_title == effective_body {
            effective_body.clone()
        } else {
            format!("{normalized_sender} · {effective_body}")
        }
    } else {
        effective_body.clone()
    };

    match run_privacy_noise_guard(&raw_text) {
        GuardVerdict::Allow => {}
        verdict => return Err(verdict),
    }

    let is_sms_source = source_app.to_ascii_lowercase().contains("sms") || is_dlt_header(&raw_title);
    let occurred_at_ist = if ts_opt.is_some() {
        normalize_timestamp_ist(ts_opt.as_deref(), now_ist)
    } else {
        extract_body_date_ist(&effective_body).unwrap_or_else(|| now_ist.to_string())
    };

    // 1. Check UPI Mandate lifecycle events (Created / Pre-debit / Revoked / Paused) BEFORE balance debit parsing
    if let Some(mandate) =
        try_parse_mandate_notice(&effective_body, &sanitized_raw, &source_app, &occurred_at_ist)
    {
        return Ok(AlertParseOutcome::Mandate(mandate));
    }

    if is_sms_source {
        let lower = effective_body.to_ascii_lowercase();
        let has_cue = [
            "a/c",
            " ac ",
            "acct",
            "account",
            "upi",
            "utr",
            "neft",
            "imps",
            "rtgs",
            "avl bal",
            "available bal",
            "debited",
            "credited",
            "has credit",
            "credit for",
            "has a debit",
            "spent",
            "withdrawn",
            "paid",
            "sent rs",
            "sent inr",
            "sent ₹",
            "deposited",
            "refunded",
            "reversal",
        ]
        .iter()
        .any(|k| lower.contains(k));
        if !has_cue {
            return Err(GuardVerdict::BlockPromo("Blocked non-transaction SMS alert"));
        }
    }

    let amount_paise = parse_indian_amount_to_paise(&effective_body)
        .or_else(|| parse_indian_amount_to_paise(&sanitized_raw))
        .ok_or(GuardVerdict::BlockNonTransaction("No valid ₹ amount detected"))?;
    if amount_paise <= 0 {
        return Err(GuardVerdict::BlockNonTransaction("Zero amount ignored"));
    }

    let structured = extract_structured_narration(&effective_body);
    let is_credit = structured
        .is_credit
        .unwrap_or_else(|| detect_credit(&effective_body));
    let vpa = extract_vpa(&effective_body)
        .or_else(|| (!structured.vpa.is_empty()).then(|| structured.vpa.clone()))
        .unwrap_or_default();
    let phone_key = extract_indian_phone_from_vpa(&vpa).map(|p| format!("phone:{p}"));
    let reference_id = extract_utr_reference(&effective_body)
        .or_else(|| (!structured.utr.is_empty()).then(|| structured.utr.clone()))
        .unwrap_or_default();
    let account_tail = extract_account_tail(&effective_body);

    let extracted_from_body = extract_merchant_phrase(&effective_body);
    let extracted_name = if !structured.counterparty.is_empty()
        && !is_placeholder_counterparty(&structured.counterparty)
    {
        normalize_title_case(&structured.counterparty)
    } else if !extracted_from_body.is_empty() {
        extracted_from_body
    } else if !is_generic_notification_title(&raw_title)
        && !is_placeholder_counterparty(&raw_title)
        && !raw_title.contains('@')
        && parse_indian_amount_to_paise(&raw_title).is_none()
    {
        clean_title_case(&raw_title)
    } else {
        String::new()
    };

    let clean_body_lower = effective_body.to_ascii_lowercase();
    let mapping_hit = mappings.iter().find(|m| {
        mapping_matches_candidate(
            m,
            &vpa,
            phone_key.as_deref(),
            &extracted_name,
            &clean_body_lower,
        )
    });

    let (title, merchant, category, txn_kind, is_autopay, needs_review, confidence, brand_key, tag_note) =
        if let Some(m) = mapping_hit {
            let kind = if is_credit && m.txn_kind == TxnKind::Expense {
                TxnKind::Income
            } else {
                m.txn_kind
            };
            let brand = infer_category_and_brand(&m.display_title, &vpa, &sanitized_raw, kind).1;
            (
                m.display_title.clone(),
                m.display_title.clone(),
                m.category,
                kind,
                m.is_autopay,
                false,
                Confidence::High,
                brand,
                m.vendor_tag.clone(),
            )
        } else {
            let classified = classify_indian_transaction(
                &sanitized_raw,
                &extracted_name,
                &vpa,
                "",
                is_credit,
                None,
            );
            let is_cryptic_vpa =
                !vpa.is_empty() && (classified.needs_review || vpa.starts_with("paytmqr"));
            let review = classified.needs_review || is_cryptic_vpa;
            let final_title = if classified.title.is_empty() && !vpa.is_empty() {
                vpa.clone()
            } else {
                classified.title
            };
            let conf = if !review && (!reference_id.is_empty() || !vpa.is_empty()) {
                Confidence::High
            } else if review {
                Confidence::Low
            } else {
                Confidence::Medium
            };
            (
                final_title.clone(),
                if classified.merchant.is_empty() {
                    final_title
                } else {
                    classified.merchant
                },
                classified.category,
                classified.txn_kind,
                classified.is_autopay,
                review,
                conf,
                classified.brand_key,
                None,
            )
        };

    // Strip raw SMS/OTP text: keep only scrubbed summary + optional vendor tag + account tail
    let mut note_parts = vec![source_app.clone()];
    if let Some(tag) = tag_note.filter(|t| !t.trim().is_empty()) {
        note_parts.push(tag);
    }
    if !account_tail.is_empty() {
        note_parts.push(format!("A/C *{account_tail}"));
    }
    if !reference_id.is_empty() {
        note_parts.push(format!("Ref {reference_id}"));
    } else if !vpa.is_empty() {
        note_parts.push(vpa.clone());
    } else {
        note_parts.push("scrubbed on-device".into());
    }
    let scrubbed_note = note_parts.join(" · ");

    let idem_seed = if !reference_id.is_empty() {
        format!("utr:{reference_id}:{amount_paise}:{}", txn_kind.as_str())
    } else {
        let day_bucket = occurred_at_ist.get(..10).unwrap_or(&occurred_at_ist);
        let tail_key = if account_tail.is_empty() { &normalized_sender } else { &account_tail };
        format!(
            "alert:{}:{amount_paise}:{}:{day_bucket}:{}",
            tail_key.to_ascii_lowercase(),
            vpa,
            effective_body.trim()
        )
    };
    let idempotency_key = sha256_hex(&idem_seed);

    Ok(AlertParseOutcome::Transaction(ParsedAlert {
        title,
        merchant,
        vpa,
        amount_paise,
        txn_kind,
        category,
        is_autopay,
        confidence,
        needs_review,
        reference_id,
        idempotency_key,
        source_app,
        occurred_at_ist,
        notes: scrubbed_note,
        brand_key,
        account_tail,
    }))
}

pub fn parse_upi_or_sms_alert(
    raw_input: &str,
    mappings: &[MerchantMapping],
    now_ist: &str,
) -> Result<ParsedAlert, GuardVerdict> {
    match parse_alert_or_mandate(raw_input, mappings, now_ist)? {
        AlertParseOutcome::Transaction(parsed) => Ok(parsed),
        AlertParseOutcome::Mandate(_) => Err(GuardVerdict::BlockNonTransaction(
            "UPI mandate lifecycle notice tracked in reminders",
        )),
    }
}

pub fn parsed_alert_to_transaction(parsed: ParsedAlert, source: TxnSource, seq: usize) -> Transaction {
    Transaction {
        id: format!("txn_{}_{}", &parsed.idempotency_key[..10], seq),
        title: parsed.title,
        merchant: parsed.merchant,
        vpa: parsed.vpa,
        amount_paise: parsed.amount_paise,
        txn_kind: parsed.txn_kind,
        category: parsed.category,
        source,
        is_autopay: parsed.is_autopay,
        is_duplicate_flag: false,
        is_anomaly_flag: false,
        confidence: parsed.confidence,
        needs_review: parsed.needs_review,
        idempotency_key: parsed.idempotency_key,
        utr: parsed.reference_id,
        occurred_at_ist: parsed.occurred_at_ist,
        notes: parsed.notes,
        brand_key: parsed.brand_key,
    }
}

fn split_csv_row(line: &str) -> Vec<String> {
    let mut cols = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    for ch in line.chars() {
        match ch {
            '"' => in_quotes = !in_quotes,
            ',' if !in_quotes => {
                cols.push(cur.trim().to_string());
                cur.clear();
            }
            _ => cur.push(ch),
        }
    }
    cols.push(cur.trim().to_string());
    cols
}

fn run_statement_row_guard(row: &str) -> GuardVerdict {
    let lower = row.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return GuardVerdict::BlockNonTransaction("Empty row");
    }
    if lower.contains("http://") || lower.contains("https://") || lower.contains("bit.ly") {
        return GuardVerdict::BlockPromo("URL spam row skipped");
    }
    if contains_word(&lower, "otp")
        || contains_word(&lower, "verification code")
        || contains_word(&lower, "one time password")
        || contains_word(&lower, "do not share")
    {
        return GuardVerdict::BlockOtp("OTP noise row skipped");
    }
    if contains_word(&lower, "congratulations")
        || contains_word(&lower, "claim now")
        || contains_word(&lower, "apply now")
        || contains_word(&lower, "collect request")
    {
        return GuardVerdict::BlockPromo("Promo row skipped");
    }
    GuardVerdict::Allow
}

fn parse_dr_cr_flag(raw: &str) -> Option<bool> {
    let lower = raw.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return None;
    }
    if matches!(lower.as_str(), "cr" | "credit" | "c" | "dep" | "deposit" | "income")
        || lower.starts_with("cr")
    {
        return Some(true);
    }
    if matches!(lower.as_str(), "db" | "dr" | "debit" | "d" | "w" | "withdrawal")
        || lower.starts_with("db")
        || lower.starts_with("dr")
        || lower.contains("debit")
    {
        return Some(false);
    }
    None
}

pub fn parse_csv_statement(
    csv_text: &str,
    mappings: &[MerchantMapping],
    now_ist: &str,
) -> (Vec<ParsedAlert>, usize, usize) {
    let mut lines = csv_text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty());
    let Some(first_line) = lines.next() else {
        return (Vec::new(), 0, 0);
    };

    let headers: Vec<String> = split_csv_row(first_line)
        .into_iter()
        .map(|h| h.trim_start_matches('\u{feff}').to_ascii_lowercase())
        .collect();

    let has_header = headers.iter().any(|h| {
        h.contains("amount")
            || h.contains("debit")
            || h.contains("credit")
            || h.contains("withdrawal")
            || h.contains("deposit")
            || h.contains("drcr")
            || h.contains("dr/cr")
            || h.contains("description")
            || h.contains("narration")
            || h.contains("particular")
            || h.contains("date")
            || h.contains("merchant")
            || h.contains("mode")
    });

    let mut date_idx = None;
    let mut desc_idx = None;
    let mut name_idx = None;
    let mut mode_idx = None;
    let mut vpa_idx = None;
    let mut ref_idx = None;
    let mut amount_idx = None;
    let mut balance_idx = None;
    let mut debit_idx = None;
    let mut credit_idx = None;
    let mut drcr_idx = None;
    let mut cat_idx = None;

    if has_header {
        for (i, h) in headers.iter().enumerate() {
            let h_clean: String = h.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
            if h_clean == "date" || h_clean == "txndate" || h_clean == "transactiondate" || (date_idx.is_none() && h.contains("date") && !h.contains("value")) {
                date_idx = Some(i);
            } else if h_clean == "valuedate" && date_idx.is_none() {
                date_idx = Some(i);
            } else if h_clean == "drcr" || h_clean == "type" || h_clean == "kind" || h_clean == "txntype" {
                drcr_idx = Some(i);
            } else if h_clean == "mode" || h_clean == "channel" {
                mode_idx = Some(i);
            } else if h_clean == "name" || h_clean == "merchant" || h_clean == "counterparty" {
                name_idx = Some(i);
            } else if h.contains("desc") || h.contains("narration") || h.contains("particular") || h.contains("remark") || h_clean == "title" {
                desc_idx = Some(i);
            } else if h.contains("vpa") || h_clean == "upiid" {
                vpa_idx = Some(i);
            } else if h.contains("ref") || h.contains("utr") || h.contains("chq") {
                ref_idx = Some(i);
            } else if h.contains("debit") || h.contains("withdrawal") || h_clean == "dr" {
                debit_idx = Some(i);
            } else if h.contains("credit") || h.contains("deposit") || h_clean == "cr" {
                credit_idx = Some(i);
            } else if h_clean == "amount" || h.contains("amount") {
                amount_idx = Some(i);
            } else if h.contains("balance") {
                balance_idx = Some(i);
            } else if h.contains("cat") {
                cat_idx = Some(i);
            }
        }
    }

    let rows_iter: Box<dyn Iterator<Item = &str>> = if has_header {
        Box::new(lines)
    } else {
        Box::new(std::iter::once(first_line).chain(lines))
    };

    let mut parsed = Vec::new();
    let mut skipped_noise = 0usize;
    let mut malformed = 0usize;

    for (row_idx, row) in rows_iter.enumerate() {
        if !matches!(run_statement_row_guard(row), GuardVerdict::Allow) {
            skipped_noise += 1;
            continue;
        }
        let cols = split_csv_row(row);
        if cols.len() < 2 {
            malformed += 1;
            continue;
        }

        let explicit_name = name_idx
            .and_then(|i| cols.get(i))
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        let mode_str = mode_idx
            .and_then(|i| cols.get(i))
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        let desc = desc_idx
            .and_then(|i| cols.get(i))
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                if !explicit_name.is_empty() {
                    explicit_name.clone()
                } else if desc_idx.is_none() && name_idx.is_none() && cols.len() >= 2 {
                    // Headerless fallback only when col[1] isn't just DrCr marker
                    let c1 = cols[1].trim();
                    if parse_dr_cr_flag(c1).is_some() {
                        String::new()
                    } else {
                        c1.to_string()
                    }
                } else {
                    String::new()
                }
            });

        let vpa_col = vpa_idx
            .and_then(|i| cols.get(i))
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .or_else(|| extract_vpa(row))
            .unwrap_or_default();
        let ref_col = ref_idx
            .and_then(|i| cols.get(i))
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .or_else(|| extract_utr_reference(row))
            .unwrap_or_default();
        let bal_col = balance_idx
            .and_then(|i| cols.get(i))
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        let date_col = date_idx
            .and_then(|i| cols.get(i))
            .map(String::as_str)
            .or_else(|| cols.first().map(String::as_str));

        let (amount_paise, inferred_credit) = if let (Some(di), Some(ci)) = (debit_idx, credit_idx) {
            let d_val = cols.get(di).and_then(|s| parse_indian_amount_to_paise(s));
            let c_val = cols.get(ci).and_then(|s| parse_indian_amount_to_paise(s));
            match (d_val, c_val) {
                (Some(d), _) if d > 0 => (d, false),
                (_, Some(c)) if c > 0 => (c, true),
                _ => {
                    malformed += 1;
                    continue;
                }
            }
        } else {
            let amt_str = amount_idx
                .and_then(|i| cols.get(i))
                .or_else(|| cols.get(2))
                .map(String::as_str)
                .unwrap_or("");
            let Some(amt) = parse_indian_amount_to_paise(amt_str) else {
                malformed += 1;
                continue;
            };
            if amt <= 0 {
                malformed += 1;
                continue;
            }
            let drcr_credit = drcr_idx
                .and_then(|i| cols.get(i))
                .and_then(|s| parse_dr_cr_flag(s));
            let is_cr = drcr_credit.unwrap_or_else(|| detect_credit(&format!("{desc} {mode_str}")));
            (amt, is_cr)
        };

        let effective_party = if !explicit_name.is_empty() {
            explicit_name.as_str()
        } else {
            desc.as_str()
        };

        let mut classified = classify_indian_transaction(
            &desc,
            effective_party,
            &vpa_col,
            &mode_str,
            inferred_credit,
            None,
        );

        let mapping_hit = mappings.iter().find(|m| {
            (!vpa_col.is_empty() && m.vpa_or_key.eq_ignore_ascii_case(&vpa_col))
                || (!classified.vpa.is_empty() && m.vpa_or_key.eq_ignore_ascii_case(&classified.vpa))
                || (!effective_party.is_empty() && m.vpa_or_key.eq_ignore_ascii_case(effective_party))
        });

        if let Some(m) = mapping_hit {
            classified.txn_kind = if inferred_credit { TxnKind::Income } else { m.txn_kind };
            classified.category = m.category;
            classified.merchant = m.display_title.clone();
            if classified.title.trim().is_empty()
                || classified.title.contains('@')
                || classified.title.to_ascii_lowercase().contains("paytmqr")
            {
                classified.title = m.display_title.clone();
            }
            classified.brand_key =
                infer_category_and_brand(&m.display_title, &vpa_col, &desc, classified.txn_kind).1;
            classified.is_autopay = m.is_autopay;
            classified.needs_review = false;
        } else if let Some(ci) = cat_idx.and_then(|i| cols.get(i)) {
            if !ci.trim().is_empty() && classified.txn_kind == TxnKind::Expense {
                classified.category = Category::from_lossy(ci);
            }
        }

        // Preserve richer raw title if CSV gave a human title (e.g., "Gourmet Dinner")
        if !desc.trim().is_empty()
            && !desc.contains('/')
            && !desc.contains('*')
            && desc.len() > classified.title.len()
            && !desc.to_ascii_lowercase().contains("unknown")
            && parse_dr_cr_flag(&desc).is_none()
            && !desc.chars().all(|c| !c.is_ascii_lowercase())
        {
            classified.title = desc.trim().to_string();
        }

        let occurred_at_ist = normalize_timestamp_ist(date_col, now_ist);
        let utr_final = if !ref_col.is_empty() {
            ref_col
        } else {
            classified.utr.clone()
        };
        let vpa_final = if !vpa_col.is_empty() {
            vpa_col.to_ascii_lowercase()
        } else {
            classified.vpa.clone()
        };

        let idem_seed = if !utr_final.is_empty() {
            format!("csv:utr:{utr_final}:{amount_paise}:{}", classified.txn_kind.as_str())
        } else {
            format!(
                "csv:{row_idx}:{}:{amount_paise}:{}:{}:{bal_col}:{}",
                occurred_at_ist.get(..10).unwrap_or(""),
                classified.txn_kind.as_str(),
                classified.merchant.to_ascii_lowercase(),
                mode_str.to_ascii_lowercase()
            )
        };
        let idem_key = sha256_hex(&idem_seed);

        let note = if !utr_final.is_empty() {
            format!("CSV · Ref {utr_final}")
        } else if !mode_str.is_empty() {
            format!("CSV · {}", mode_str.trim())
        } else {
            "CSV Statement Import".into()
        };

        parsed.push(ParsedAlert {
            title: classified.title,
            merchant: classified.merchant,
            vpa: vpa_final,
            amount_paise,
            txn_kind: classified.txn_kind,
            category: classified.category,
            is_autopay: classified.is_autopay,
            confidence: if classified.needs_review {
                Confidence::Low
            } else {
                Confidence::High
            },
            needs_review: classified.needs_review,
            reference_id: utr_final,
            idempotency_key: idem_key,
            source_app: "CSV".into(),
            occurred_at_ist,
            notes: note,
            brand_key: classified.brand_key,
            account_tail: String::new(),
        });
    }

    (parsed, skipped_noise, malformed)
}

fn find_leading_date_token(line: &str) -> Option<(String, &str)> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    let first = trimmed.split_whitespace().next()?;
    if let Some(norm) = normalize_indian_date_str(first) {
        let rest = trimmed[first.len()..].trim_start();
        return Some((norm, rest));
    }
    // Also handle "04 Dec 2024 ..." / "4 Dec 24 ..."
    let parts: Vec<&str> = trimmed.split_whitespace().collect();
    if parts.len() >= 3 {
        let maybe = format!("{} {} {}", parts[0], parts[1], parts[2]);
        if parts[0].chars().all(|c| c.is_ascii_digit())
            && month_num_from_abbr(parts[1]).is_some()
            && parts[2].chars().all(|c| c.is_ascii_digit())
        {
            let norm = normalize_timestamp_ist(Some(&maybe), "");
            if !norm.is_empty() {
                if let Some(idx) = trimmed.find(parts[2]) {
                    let rest = trimmed[idx + parts[2].len()..].trim_start();
                    return Some((norm, rest));
                }
            }
        }
    }
    None
}

fn extract_owner_name_from_statement(text: &str) -> Option<String> {
    for line in text.lines().take(45) {
        let clean = line.trim();
        let lower = clean.to_ascii_lowercase();
        for prefix in [
            "customer name",
            "account holder",
            "account name",
            "name :",
            "name:",
        ] {
            if let Some(pos) = lower.find(prefix) {
                let mut rest = clean[pos + prefix.len()..].trim();
                if let Some(stripped) = rest.strip_prefix(':') {
                    rest = stripped.trim();
                }
                // Stop before trailing metadata columns like "Account Number" or "CIF"
                let r_lower = rest.to_ascii_lowercase();
                let mut end = rest.len();
                for stop in ["account no", "account number", "cif", "branch", "address", "statement"] {
                    if let Some(s_pos) = r_lower.find(stop) {
                        end = end.min(s_pos);
                    }
                }
                let candidate = rest[..end].trim();
                if candidate.len() >= 4 && candidate.chars().any(|c| c.is_ascii_alphabetic()) {
                    return Some(candidate.to_string());
                }
            }
        }
    }
    None
}

fn is_statement_chrome_line(line: &str) -> bool {
    let lower = line.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return true;
    }
    [
        "txn date",
        "value date",
        "tran date",
        "date particulars",
        "opening balance",
        "closing balance",
        "brought forward",
        "carried forward",
        "page ",
        "page no",
        "this is a computer generated",
        "statement of account",
        "branch code",
        "ifsc code",
        "micr code",
        "account summary",
        "cleared balance",
    ]
    .iter()
    .any(|m| lower.starts_with(m) || lower.contains("computer generated statement"))
}

fn extract_statement_amount_and_direction(text: &str) -> Option<(i64, bool)> {
    // Scan whitespace tokens for explicit SBI-style "<amount> DR" / "<amount> CR" (last non-balance first),
    // falling back to decimal amounts before the final balance column.
    let tokens: Vec<&str> = text.split_whitespace().collect();
    let mut decimal_hits: Vec<(usize, i64, Option<bool>)> = Vec::new();

    for (i, tok) in tokens.iter().enumerate() {
        let clean_num = tok.trim_matches(|c: char| matches!(c, '₹' | ',' | ';'));
        let upper = clean_num.to_ascii_uppercase();
        let (num_slice, inline_dir) = if let Some(s) = upper.strip_suffix("DR") {
            (s.trim(), Some(false))
        } else if let Some(s) = upper.strip_suffix("CR") {
            (s.trim(), Some(true))
        } else {
            (upper.as_str(), None)
        };

        // Require decimal point so 12-digit UTRs / dates / ref numbers are never mistaken for amounts
        let has_dot = num_slice.contains('.');
        let looks_numeric = !num_slice.is_empty()
            && num_slice
                .chars()
                .all(|c| c.is_ascii_digit() || c == ',' || c == '.');
        if has_dot && looks_numeric {
            if let Some(paise) = parse_decimal_rupees(&num_slice.replace(',', "")) {
                if paise > 0 {
                    let next_dir = inline_dir.or_else(|| {
                        tokens.get(i + 1).and_then(|nxt| {
                            let n_up = nxt.trim_matches('.').to_ascii_uppercase();
                            match n_up.as_str() {
                                "DR" | "DB" => Some(false),
                                "CR" => Some(true),
                                _ => None,
                            }
                        })
                    });
                    decimal_hits.push((i, paise, next_dir));
                }
            }
        }
    }

    if decimal_hits.is_empty() {
        return None;
    }

    // If multiple decimal hits exist on a statement row, the LAST is typically the running Balance.
    if decimal_hits.len() >= 2 {
        // Prefer an explicit DR/CR non-last hit (e.g. "250.00 DR  18,450.00 CR")
        for hit in decimal_hits.iter().take(decimal_hits.len() - 1) {
            if let Some(dir) = hit.2 {
                return Some((hit.1, dir));
            }
        }
        // Else take the penultimate amount (Debit/Credit column) and infer direction from narration
        let chosen = decimal_hits[decimal_hits.len() - 2];
        let dir = chosen.2.unwrap_or_else(|| {
            let s = extract_structured_narration(text);
            s.is_credit.unwrap_or_else(|| detect_credit(text))
        });
        return Some((chosen.1, dir));
    }

    // Single decimal amount hit
    let only = decimal_hits[0];
    let dir = only.2.unwrap_or_else(|| {
        let s = extract_structured_narration(text);
        s.is_credit.unwrap_or_else(|| detect_credit(text))
    });
    Some((only.1, dir))
}

/// Splits PDF lines where two date-prefixed transactions were extracted onto a single physical line.
fn preprocess_statement_lines(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for raw in text.lines() {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        // Scan tokens for an embedded date boundary after we already saw an earlier numeric token
        let tokens: Vec<&str> = trimmed.split_whitespace().collect();
        let mut seen_amount_before = false;
        let mut start_idx = 0usize;
        for (i, tok) in tokens.iter().enumerate() {
            if i > start_idx
                && seen_amount_before
                && normalize_indian_date_str(tok).is_some()
            {
                let chunk = tokens[start_idx..i].join(" ");
                if !chunk.trim().is_empty() {
                    out.push(chunk);
                }
                start_idx = i;
                seen_amount_before = false;
            }
            let num_s = tok
                .trim_matches(|c: char| matches!(c, '₹' | ',' | ';'))
                .to_ascii_uppercase();
            let clean = num_s.trim_end_matches("DR").trim_end_matches("CR");
            if clean.contains('.') && clean.chars().all(|c| c.is_ascii_digit() || c == ',' || c == '.') {
                seen_amount_before = true;
            }
        }
        let tail = tokens[start_idx..].join(" ");
        if !tail.trim().is_empty() {
            out.push(tail);
        }
    }
    out
}

/// Parses raw PDF/text Indian bank statements (SBI wrapped rows, HDFC, ICICI, Axis, Kotak).
pub fn parse_bank_statement_text(
    text: &str,
    mappings: &[MerchantMapping],
    now_ist: &str,
) -> (Vec<ParsedAlert>, usize, usize) {
    let owner_name = extract_owner_name_from_statement(text);

    // Phase 1: Reconstruct wrapped multi-line rows triggered by leading transaction dates,
    // splitting rows where two date-led transactions landed inside one block cleanly.
    let logical_lines = preprocess_statement_lines(text);
    let mut blocks: Vec<(String, String)> = Vec::new();
    let mut cur_date: Option<String> = None;
    let mut cur_buf = String::new();

    for raw_line in &logical_lines {
        let line = raw_line.trim();
        if line.is_empty() || is_statement_chrome_line(line) {
            continue;
        }
        if let Some((date_ist, rest)) = find_leading_date_token(line) {
            if let Some(prev_date) = cur_date.take() {
                if !cur_buf.trim().is_empty() {
                    blocks.push((prev_date, cur_buf.trim().to_string()));
                }
            }
            cur_date = Some(date_ist);
            cur_buf.clear();
            cur_buf.push_str(rest);
        } else if cur_date.is_some() {
            if !cur_buf.is_empty() {
                cur_buf.push(' ');
            }
            cur_buf.push_str(line);
        }
    }
    if let Some(prev_date) = cur_date {
        if !cur_buf.trim().is_empty() {
            blocks.push((prev_date, cur_buf.trim().to_string()));
        }
    }

    let mut parsed = Vec::new();
    let mut skipped_noise = 0usize;
    let mut malformed = 0usize;

    // Fallback: if no date-prefixed statement rows matched, try line-by-line UPI/SMS alert parsing
    if blocks.is_empty() {
        for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
            match parse_upi_or_sms_alert(line, mappings, now_ist) {
                Ok(p) => parsed.push(p),
                Err(GuardVerdict::BlockOtp(_)) | Err(GuardVerdict::BlockPromo(_)) => skipped_noise += 1,
                Err(_) => {}
            }
        }
        return (parsed, skipped_noise, malformed);
    }

    for (idx, (date_ist, body)) in blocks.into_iter().enumerate() {
        if !matches!(run_statement_row_guard(&body), GuardVerdict::Allow) {
            skipped_noise += 1;
            continue;
        }
        let Some((amount_paise, is_credit)) = extract_statement_amount_and_direction(&body) else {
            malformed += 1;
            continue;
        };
        if amount_paise <= 0 {
            malformed += 1;
            continue;
        }

        // Strip trailing numeric amounts & DR/CR markers before extracting narration phrase
        let narration_only = body
            .split_whitespace()
            .take_while(|tok| {
                let cleaned = tok.trim_matches(|c: char| matches!(c, '₹' | ','));
                let upper = cleaned.to_ascii_uppercase();
                let num_s = upper.trim_end_matches("DR").trim_end_matches("CR");
                !(num_s.contains('.') && num_s.chars().all(|c| c.is_ascii_digit() || c == ',' || c == '.'))
            })
            .collect::<Vec<_>>()
            .join(" ");
        let narration = if narration_only.trim().is_empty() {
            body.clone()
        } else {
            narration_only
        };

        let mut classified = classify_indian_transaction(
            &narration,
            "",
            "",
            "",
            is_credit,
            owner_name.as_deref(),
        );

        let vpa = extract_vpa(&narration)
            .or_else(|| (!classified.vpa.is_empty()).then(|| classified.vpa.clone()))
            .unwrap_or_default();
        let utr = extract_utr_reference(&narration)
            .or_else(|| (!classified.utr.is_empty()).then(|| classified.utr.clone()))
            .unwrap_or_default();

        if let Some(m) = mappings
            .iter()
            .find(|m| !vpa.is_empty() && m.vpa_or_key.eq_ignore_ascii_case(&vpa))
        {
            classified.txn_kind = if is_credit { TxnKind::Income } else { m.txn_kind };
            classified.category = m.category;
            classified.merchant = m.display_title.clone();
            classified.title = m.display_title.clone();
            classified.brand_key =
                infer_category_and_brand(&m.display_title, &vpa, &narration, classified.txn_kind).1;
            classified.is_autopay = m.is_autopay;
            classified.needs_review = false;
        }

        let idem_seed = if !utr.is_empty() {
            format!("pdf:utr:{utr}:{amount_paise}:{}", classified.txn_kind.as_str())
        } else {
            format!(
                "pdf:{idx}:{}:{amount_paise}:{}:{}",
                date_ist.get(..10).unwrap_or(""),
                classified.txn_kind.as_str(),
                classified.merchant.to_ascii_lowercase()
            )
        };

        let note = if !utr.is_empty() {
            format!("Statement PDF · Ref {utr}")
        } else {
            "Statement PDF · On-device".into()
        };

        parsed.push(ParsedAlert {
            title: classified.title,
            merchant: classified.merchant,
            vpa,
            amount_paise,
            txn_kind: classified.txn_kind,
            category: classified.category,
            is_autopay: classified.is_autopay,
            confidence: if classified.needs_review {
                Confidence::Low
            } else {
                Confidence::High
            },
            needs_review: classified.needs_review,
            reference_id: utr,
            idempotency_key: sha256_hex(&idem_seed),
            source_app: "Statement".into(),
            occurred_at_ist: date_ist,
            notes: note,
            brand_key: classified.brand_key,
            account_tail: String::new(),
        });
    }

    (parsed, skipped_noise, malformed)
}

pub fn parse_statement_document(
    text: &str,
    filename: &str,
    mappings: &[MerchantMapping],
    now_ist: &str,
) -> (Vec<ParsedAlert>, usize, usize) {
    let lower_name = filename.trim().to_ascii_lowercase();
    let looks_like_csv = lower_name.ends_with(".csv")
        || (!lower_name.ends_with(".pdf")
            && text
                .lines()
                .next()
                .map(|l| l.matches(',').count() >= 2)
                .unwrap_or(false));

    if looks_like_csv {
        parse_csv_statement(text, mappings, now_ist)
    } else {
        parse_bank_statement_text(text, mappings, now_ist)
    }
}
