use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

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
            return parsed_qr.raw_payload.clone();
        }
        // Preserve all scanned P2P QR parameters (mode, purpose, mc, orgid, cu, pa with literal @, etc.)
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

/// On-device privacy guard executed BEFORE any parsing or storage.
/// Rejects OTPs, verification codes, collect requests, promos, and failed payments.
pub fn run_privacy_noise_guard(raw_text: &str) -> GuardVerdict {
    let lower = raw_text.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return GuardVerdict::BlockNonTransaction("Empty alert text");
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

    const COLLECT_AND_PROMO_KEYWORDS: &[&str] = &[
        "has requested",
        "requesting",
        "collect request",
        "requested rs",
        "requested ₹",
        "requested inr",
        "cashback",
        "offer",
        "win",
        "reward",
        "scratch card",
        "use code",
        "coupon",
        "pre-approved loan",
        "loan offer",
        "credit limit increase",
        "e-statement",
        "due on",
        "reminder",
        "due reminder",
        "declined",
        "failed",
        "unsuccessful",
        "insufficient",
        "available balance",
        "avail bal",
    ];
    if COLLECT_AND_PROMO_KEYWORDS
        .iter()
        .any(|k| contains_word(&lower, k))
    {
        return GuardVerdict::BlockPromo("Blocked promo, collect request, or failed alert");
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
    let hay = format!("{raw_text} {vpa}").to_ascii_lowercase();

    const INVESTMENT_MARKERS: &[&str] = &[
        "zerodha",
        "iccl",
        "indian clearing corp",
        "bse star",
        "nse clearing",
        "coin by zerodha",
        "groww",
        "kuvera",
        "indmoney",
        "paytm money",
        "upstox",
        "angel one",
        "mfcentral",
        "cams",
        "kfintech",
        "mutual fund",
        "sip",
        "nps",
        "ppf",
    ];
    if INVESTMENT_MARKERS.iter().any(|m| hay.contains(m)) {
        return TxnKind::Investment;
    }

    const SELF_TRANSFER_MARKERS: &[&str] = &[
        "self transfer",
        "self-transfer",
        "own account",
        "own a/c",
        "own bank",
        "to self",
    ];
    if SELF_TRANSFER_MARKERS.iter().any(|m| hay.contains(m)) {
        return TxnKind::SelfTransfer;
    }

    if is_credit {
        TxnKind::Income
    } else {
        TxnKind::Expense
    }
}

pub fn infer_category_and_brand(
    merchant: &str,
    vpa: &str,
    raw_text: &str,
    kind: TxnKind,
) -> (Category, String, bool) {
    match kind {
        TxnKind::Investment => return (Category::Investment, "zerodha".into(), true),
        TxnKind::SelfTransfer => return (Category::Transfer, "transfer".into(), false),
        TxnKind::Income => {
            let hay = format!("{merchant} {raw_text}").to_ascii_lowercase();
            let brand = if hay.contains("clave") {
                "clave"
            } else {
                "salary"
            };
            return (Category::Salary, brand.into(), false);
        }
        TxnKind::Expense => {}
    }

    let hay = format!("{merchant} {vpa} {raw_text}").to_ascii_lowercase();
    if hay.contains("swiggy") {
        return (Category::Food, "swiggy".into(), false);
    }
    if hay.contains("zomato") || hay.contains("coffee") || hay.contains("cafe") || hay.contains("starbucks") || hay.contains("chai") {
        return (Category::Food, "coffee".into(), false);
    }
    if hay.contains("uber") || hay.contains("ola") || hay.contains("rapido") || hay.contains("metro") || hay.contains("indigo") || hay.contains("irctc") {
        return (Category::Travel, "uber".into(), false);
    }
    if hay.contains("youtube") {
        return (Category::Entertainment, "youtube".into(), true);
    }
    if hay.contains("spotify") {
        return (Category::Entertainment, "spotify".into(), true);
    }
    if hay.contains("netflix") || hay.contains("hotstar") || hay.contains("prime video") {
        return (Category::Entertainment, "youtube".into(), true);
    }
    if hay.contains("figma") {
        return (Category::Bills, "figma".into(), true);
    }
    if hay.contains("jio") || hay.contains("airtel") || hay.contains("broadband") || hay.contains("electricity") || hay.contains("bescom") || hay.contains("rent") {
        return (Category::Bills, "jio".into(), true);
    }
    if hay.contains("blinkit") || hay.contains("zepto") || hay.contains("amazon") || hay.contains("flipkart") || hay.contains("myntra") || hay.contains("aster") {
        return (Category::Shopping, "shopping".into(), false);
    }

    (Category::Other, "upi".into(), hay.contains("autopay") || hay.contains("mandate"))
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

pub fn extract_utr_reference(text: &str) -> Option<String> {
    for token in text.split(|c: char| !c.is_ascii_alphanumeric()) {
        if token.len() == 12 && token.chars().all(|c| c.is_ascii_digit()) {
            return Some(token.to_string());
        }
    }
    None
}

fn is_placeholder_counterparty(name: &str) -> bool {
    let lower = name.trim().to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "" | "you"
            | "your"
            | "your account"
            | "your a/c"
            | "me"
            | "self"
            | "local merchant"
            | "upi merchant"
            | "unknown upi payee"
    )
}

fn is_generic_notification_title(title: &str) -> bool {
    let lower = title.trim().to_ascii_lowercase();
    if lower.is_empty() {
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
    ]
    .iter()
    .any(|g| lower == *g || lower.starts_with(&format!("{g} ")))
}

fn extract_merchant_phrase(text: &str) -> String {
    let lower = text.to_ascii_lowercase();
    for marker in [" to ", " for ", " at ", " from ", " vpa ", " info "] {
        if let Some(pos) = lower.find(marker) {
            let start = pos + marker.len();
            let rest = &text[start..];
            let candidate = rest
                .split(&['.', '\n', '|', ';'][..])
                .next()
                .unwrap_or("")
                .trim();
            // Stop before trailing clauses like " via ", " on ", " ref", " upi"
            let mut end_idx = candidate.len();
            let cand_lower = candidate.to_ascii_lowercase();
            for stop in [" via ", " on ", " ref ", " upi ", " utr ", " bal ", " avl "] {
                if let Some(s_pos) = cand_lower.find(stop) {
                    end_idx = end_idx.min(s_pos);
                }
            }
            let sliced = candidate[..end_idx].trim();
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

fn clean_title_case(s: &str) -> String {
    s.split_whitespace()
        .map(|w| {
            let mut cs = w.chars();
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

    // Explicit incoming P2P / credit markers take precedence over generic "sent " keywords
    const EXPLICIT_CREDIT_MARKERS: &[&str] = &[
        "to you",
        "sent you",
        "paid you",
        "received from",
        "received ₹",
        "received rs",
        "received inr",
        "money received",
        "credited",
        "got ₹",
        "got rs",
        "salary",
        "refunded",
        "deposited",
    ];
    if EXPLICIT_CREDIT_MARKERS.iter().any(|k| lower.contains(k)) {
        return true;
    }

    let has_credit = lower.contains("received");
    let has_debit = [
        "has been sent to",
        "sent to ",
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

fn normalize_timestamp_ist(ts: Option<&str>, fallback: &str) -> String {
    match ts.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) if raw.contains("+05:30") => raw.to_string(),
        Some(raw) if raw.len() == 10 && raw.chars().nth(4) == Some('-') => {
            format!("{raw}T12:00:00+05:30")
        }
        Some(raw) if raw.contains('T') => {
            let base = raw.trim_end_matches('Z');
            format!("{base}+05:30")
        }
        _ => fallback.to_string(),
    }
}

pub fn parse_upi_or_sms_alert(
    raw_input: &str,
    mappings: &[MerchantMapping],
    now_ist: &str,
) -> Result<ParsedAlert, GuardVerdict> {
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

    // Infer title prefix from "Sender · body" when title wasn't separated
    let effective_title = if !notif_title.is_empty() {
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

    match run_privacy_noise_guard(&raw_text) {
        GuardVerdict::Allow => {}
        verdict => return Err(verdict),
    }

    let amount_paise = parse_indian_amount_to_paise(&raw_text)
        .ok_or(GuardVerdict::BlockNonTransaction("No valid ₹ amount detected"))?;
    if amount_paise <= 0 {
        return Err(GuardVerdict::BlockNonTransaction("Zero amount ignored"));
    }

    let is_credit = detect_credit(&raw_text);
    let vpa = extract_vpa(&raw_text).unwrap_or_default();
    let phone_key = extract_indian_phone_from_vpa(&vpa).map(|p| format!("phone:{p}"));
    let reference_id = extract_utr_reference(&raw_text).unwrap_or_default();
    let mut txn_kind = classify_txn_kind(&raw_text, &vpa, is_credit);

    let extracted_from_body = extract_merchant_phrase(&effective_body);
    let extracted_name = if !extracted_from_body.is_empty() {
        extracted_from_body
    } else if !is_generic_notification_title(&effective_title)
        && !is_placeholder_counterparty(&effective_title)
        && !effective_title.contains('@')
        && parse_indian_amount_to_paise(&effective_title).is_none()
    {
        clean_title_case(&effective_title)
    } else {
        extract_merchant_phrase(&raw_text)
    };

    let mapping_hit = mappings
        .iter()
        .find(|m| {
            (!vpa.is_empty() && m.vpa_or_key.eq_ignore_ascii_case(&vpa))
                || (!extracted_name.is_empty()
                    && m.vpa_or_key.eq_ignore_ascii_case(&extracted_name))
        })
        .or_else(|| {
            phone_key.as_ref().and_then(|pk| {
                mappings
                    .iter()
                    .find(|m| m.vpa_or_key.eq_ignore_ascii_case(pk))
            })
        });

    let (title, merchant, category, is_autopay, needs_review, confidence, brand_key) =
        if let Some(m) = mapping_hit {
            if !is_credit {
                txn_kind = m.txn_kind;
            }
            let brand = infer_category_and_brand(&m.display_title, &vpa, &raw_text, txn_kind).1;
            (
                m.display_title.clone(),
                m.display_title.clone(),
                m.category,
                m.is_autopay,
                false,
                Confidence::High,
                brand,
            )
        } else {
            let merchant_guess = if !extracted_name.is_empty() {
                extracted_name.clone()
            } else {
                String::new()
            };

            let is_cryptic_vpa = !vpa.is_empty()
                && (merchant_guess.is_empty()
                    || merchant_guess.contains("paytmqr")
                    || vpa.starts_with("paytmqr")
                    || vpa.chars().filter(|c| c.is_ascii_digit()).count() >= 3);

            let (cat, brand, autopay) =
                infer_category_and_brand(&merchant_guess, &vpa, &raw_text, txn_kind);

            let needs_review = merchant_guess.is_empty() || is_cryptic_vpa;
            let final_merchant = if !merchant_guess.is_empty() {
                merchant_guess.clone()
            } else if !vpa.is_empty() {
                vpa.clone()
            } else {
                "Unknown UPI".into()
            };

            let display_title = final_merchant.clone();

            let conf = if !needs_review && (!reference_id.is_empty() || !vpa.is_empty()) {
                Confidence::High
            } else if needs_review {
                Confidence::Low
            } else {
                Confidence::Medium
            };

            (
                display_title,
                final_merchant,
                cat,
                autopay,
                needs_review,
                conf,
                brand,
            )
        };

    let occurred_at_ist = normalize_timestamp_ist(ts_opt.as_deref(), now_ist);

    // Strip raw SMS/OTP text: keep only scrubbed note summary, never persist verbatim raw SMS
    let scrubbed_note = if !reference_id.is_empty() {
        format!("{source_app} · Ref {reference_id}")
    } else if !vpa.is_empty() {
        format!("{source_app} · {vpa}")
    } else {
        format!("{source_app} · scrubbed on-device")
    };

    let idem_seed = if !reference_id.is_empty() {
        format!("utr:{reference_id}:{amount_paise}:{}", txn_kind.as_str())
    } else {
        let day_bucket = occurred_at_ist.get(..16).unwrap_or(&occurred_at_ist);
        format!(
            "alert:{}:{amount_paise}:{}:{day_bucket}:{}",
            merchant.to_ascii_lowercase(),
            vpa,
            raw_text.trim()
        )
    };
    let idempotency_key = sha256_hex(&idem_seed);

    Ok(ParsedAlert {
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
    })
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
        .map(|h| h.to_ascii_lowercase())
        .collect();

    let has_header = headers.iter().any(|h| {
        h.contains("amount")
            || h.contains("debit")
            || h.contains("description")
            || h.contains("narration")
            || h.contains("date")
            || h.contains("merchant")
    });

    let mut date_idx = None;
    let mut desc_idx = None;
    let mut vpa_idx = None;
    let mut amount_idx = None;
    let mut debit_idx = None;
    let mut credit_idx = None;
    let mut type_idx = None;
    let mut cat_idx = None;

    if has_header {
        for (i, h) in headers.iter().enumerate() {
            if h.contains("date") {
                date_idx = Some(i);
            } else if h.contains("vpa") || h.contains("upi") {
                vpa_idx = Some(i);
            } else if h.contains("desc") || h.contains("narration") || h.contains("merchant") || h.contains("title") || h.contains("particular") {
                desc_idx = Some(i);
            } else if h.contains("debit") || h.contains("withdrawal") {
                debit_idx = Some(i);
            } else if h.contains("credit") || h.contains("deposit") {
                credit_idx = Some(i);
            } else if h.contains("amount") {
                amount_idx = Some(i);
            } else if h.contains("type") || h.contains("kind") || h.contains("dr/cr") {
                type_idx = Some(i);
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

    for row in rows_iter {
        if !matches!(run_privacy_noise_guard(row), GuardVerdict::Allow) {
            skipped_noise += 1;
            continue;
        }
        let cols = split_csv_row(row);
        if cols.len() < 2 {
            malformed += 1;
            continue;
        }

        let desc = desc_idx
            .and_then(|i| cols.get(i))
            .cloned()
            .or_else(|| cols.get(1).cloned())
            .unwrap_or_default();
        let vpa_col = vpa_idx
            .and_then(|i| cols.get(i))
            .cloned()
            .or_else(|| extract_vpa(row))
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
            let is_cr = type_idx
                .and_then(|i| cols.get(i))
                .map(|t| {
                    let tl = t.to_ascii_lowercase();
                    tl.contains("cr") || tl.contains("credit") || tl.contains("income")
                })
                .unwrap_or(false)
                || detect_credit(&desc);
            (amt, is_cr)
        };

        let synthetic_text = format!("{desc} {vpa_col}");
        let mut txn_kind = classify_txn_kind(&synthetic_text, &vpa_col, inferred_credit);

        let mapping_hit = mappings.iter().find(|m| {
            (!vpa_col.is_empty() && m.vpa_or_key.eq_ignore_ascii_case(&vpa_col))
                || (!desc.is_empty() && m.vpa_or_key.eq_ignore_ascii_case(&desc))
        });

        let (title, merchant, category, is_autopay, needs_review, brand_key) =
            if let Some(m) = mapping_hit {
                txn_kind = m.txn_kind;
                let brand = infer_category_and_brand(&m.display_title, &vpa_col, &desc, txn_kind).1;
                let title_to_use = if !desc.trim().is_empty()
                    && !desc.contains('@')
                    && !desc.to_ascii_lowercase().contains("paytmqr")
                    && !desc.to_ascii_lowercase().contains("unknown")
                {
                    clean_title_case(desc.trim())
                } else {
                    m.display_title.clone()
                };
                (
                    title_to_use,
                    m.display_title.clone(),
                    m.category,
                    m.is_autopay,
                    false,
                    brand,
                )
            } else {
                let (mut cat, brand, autopay) =
                    infer_category_and_brand(&desc, &vpa_col, row, txn_kind);
                if let Some(ci) = cat_idx.and_then(|i| cols.get(i)) {
                    if !ci.is_empty() && txn_kind == TxnKind::Expense {
                        cat = Category::from_lossy(ci);
                    }
                }
                let unknown = desc.trim().is_empty()
                    || desc.to_ascii_lowercase().contains("unknown")
                    || vpa_col.starts_with("paytmqr");
                let clean_m = if desc.trim().is_empty() {
                    vpa_col.clone()
                } else {
                    clean_title_case(desc.trim())
                };
                (
                    clean_m.clone(),
                    clean_m,
                    cat,
                    autopay,
                    unknown,
                    brand,
                )
            };

        let occurred_at_ist = normalize_timestamp_ist(date_col, now_ist);
        let idem_key = sha256_hex(&format!(
            "csv:{}:{amount_paise}:{}:{}",
            merchant.to_ascii_lowercase(),
            vpa_col,
            occurred_at_ist.get(..10).unwrap_or("")
        ));

        parsed.push(ParsedAlert {
            title,
            merchant,
            vpa: vpa_col,
            amount_paise,
            txn_kind,
            category,
            is_autopay,
            confidence: if needs_review {
                Confidence::Low
            } else {
                Confidence::High
            },
            needs_review,
            reference_id: extract_utr_reference(row).unwrap_or_default(),
            idempotency_key: idem_key,
            source_app: "CSV".into(),
            occurred_at_ist,
            notes: "CSV Statement Import".into(),
            brand_key,
        });
    }

    (parsed, skipped_noise, malformed)
}
