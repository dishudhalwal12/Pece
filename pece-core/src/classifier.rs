use crate::types::{Category, TxnKind};

#[derive(Debug, Clone)]
pub struct ClassifiedNarration {
    pub title: String,
    pub merchant: String,
    pub vpa: String,
    pub utr: String,
    pub category: Category,
    pub txn_kind: TxnKind,
    pub brand_key: String,
    pub is_autopay: bool,
    pub needs_review: bool,
}

#[derive(Debug, Clone)]
pub struct NarrationComponents {
    pub utr: String,
    pub counterparty: String,
    pub vpa: String,
    pub is_credit: Option<bool>,
    pub channel_label: Option<&'static str>,
}

pub fn normalize_title_case(raw: &str) -> String {
    raw.split_whitespace()
        .filter(|w| !w.is_empty())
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

fn contains_token_word(hay_lower: &str, token: &str) -> bool {
    if token.contains(' ') {
        return hay_lower.contains(token);
    }
    hay_lower
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|w| w == token)
}

fn compact_alnum_lower(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

pub fn matches_account_owner(
    owner_name: Option<&str>,
    narration: &str,
    counterparty: &str,
    vpa: &str,
) -> bool {
    let Some(owner_raw) = owner_name.map(str::trim).filter(|s| s.len() >= 4) else {
        return false;
    };
    let owner_clean: String = owner_raw
        .trim_start_matches(|c: char| !c.is_ascii_alphabetic())
        .to_string();
    let owner_tokens: Vec<String> = owner_clean
        .split_whitespace()
        .map(compact_alnum_lower)
        .filter(|t| t.len() >= 2 && !matches!(t.as_str(), "mr" | "ms" | "mrs" | "shri" | "smt" | "dr"))
        .collect();
    if owner_tokens.is_empty() {
        return false;
    }

    let owner_joined = owner_tokens.concat();
    let owner_rev: String = owner_tokens.iter().rev().cloned().collect::<Vec<_>>().concat();
    let hay_compact = compact_alnum_lower(&format!("{narration} {counterparty} {vpa}"));
    let party_compact = compact_alnum_lower(&format!("{counterparty} {vpa}"));

    if owner_joined.len() >= 6 && (hay_compact.contains(&owner_joined) || hay_compact.contains(&owner_rev)) {
        return true;
    }

    // Truncated bank column forms like "BEENA JO" matching owner "BEENA JOSHI"
    if owner_tokens.len() >= 2 {
        let first = &owner_tokens[0];
        let last = &owner_tokens[owner_tokens.len() - 1];
        if first.len() >= 4 && last.len() >= 2 {
            let trunc_6 = format!("{first}{}", &last[..2]);
            if party_compact.contains(&trunc_6) {
                return true;
            }
        }
    }

    false
}

/// Extract structured counterparty, VPA, UTR, and direction from Indian bank statement narrations
/// (UPI/DR/..., UPI/CR/..., NEFT*..., IMPS*..., ACHDr..., etc.).
pub fn extract_structured_narration(raw: &str) -> NarrationComponents {
    let trimmed = raw.trim();
    let upper = trimmed.to_ascii_uppercase();

    // 1. UPI/DR/321360840952/VIKRANT/UTIB/vik.bhat22/UPI (or UPI/CR/...)
    if upper.starts_with("UPI/") || upper.starts_with("UPIAR/") || upper.starts_with("UPIRR/") {
        let parts: Vec<&str> = trimmed.split('/').map(str::trim).collect();
        let mut is_credit = None;
        let mut utr = String::new();
        let mut counterparty = String::new();
        let mut vpa = String::new();

        if parts.len() >= 2 {
            match parts[1].to_ascii_uppercase().as_str() {
                "CR" => is_credit = Some(true),
                "DR" => is_credit = Some(false),
                _ => {}
            }
        }
        for (idx, part) in parts.iter().enumerate() {
            if utr.is_empty() && part.len() == 12 && part.chars().all(|c| c.is_ascii_digit()) {
                utr = (*part).to_string();
                if counterparty.is_empty() {
                    if let Some(p) = parts.get(idx + 1) {
                        if !p.is_empty() {
                            counterparty = (*p).to_string();
                        }
                    }
                }
            }
            if part.contains('@') && vpa.is_empty() {
                vpa = part.to_ascii_lowercase();
            }
        }
        // Standard SBI 6- or 7-segment UPI/DR/<utr>/<party>/<ifsc4>/<vpa_or_handle>/UPI
        if counterparty.is_empty() && parts.len() >= 4 {
            counterparty = parts[3].to_string();
        }
        if vpa.is_empty() && parts.len() >= 6 {
            let candidate = parts[5].trim();
            if !candidate.is_empty()
                && !candidate.eq_ignore_ascii_case("UPI")
                && !candidate.eq_ignore_ascii_case("P2P")
                && !candidate.eq_ignore_ascii_case("P2M")
            {
                vpa = candidate.to_ascii_lowercase();
            }
        }
        return NarrationComponents {
            utr,
            counterparty,
            vpa,
            is_credit,
            channel_label: Some("UPI"),
        };
    }

    // 2. NEFT*ICIC0000393*CMS3461768763*PHYSICSWALLAH / IMPS*... / RTGS*...
    if (upper.starts_with("NEFT") || upper.starts_with("IMPS") || upper.starts_with("RTGS"))
        && (trimmed.contains('*') || trimmed.contains('/'))
    {
        let sep = if trimmed.contains('*') { '*' } else { '/' };
        let parts: Vec<&str> = trimmed
            .split(sep)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        let channel = if upper.starts_with("IMPS") {
            Some("IMPS")
        } else if upper.starts_with("RTGS") {
            Some("RTGS")
        } else {
            Some("NEFT")
        };
        let mut ref_id = String::new();
        let mut candidate_names: Vec<&str> = Vec::new();
        for part in parts.iter().skip(1) {
            let p_up = part.to_ascii_uppercase();
            if p_up.len() == 11
                && p_up.get(..4).map(|s| s.chars().all(|c| c.is_ascii_alphabetic())).unwrap_or(false)
                && p_up.get(4..5) == Some("0")
            {
                continue; // IFSC code
            }
            if ref_id.is_empty()
                && ((part.len() >= 10 && part.chars().all(|c| c.is_ascii_digit()))
                    || p_up.starts_with("CMS")
                    || p_up.starts_with("N") && part.len() >= 12 && part[1..].chars().all(|c| c.is_ascii_digit()))
            {
                ref_id = (*part).to_string();
                continue;
            }
            if !p_up.starts_with("ATTN") && p_up != "SALARY" {
                candidate_names.push(part);
            }
        }
        let party = candidate_names
            .last()
            .copied()
            .or_else(|| parts.last().copied())
            .unwrap_or("")
            .to_string();
        return NarrationComponents {
            utr: ref_id,
            counterparty: party,
            vpa: String::new(),
            is_credit: None,
            channel_label: channel,
        };
    }

    NarrationComponents {
        utr: String::new(),
        counterparty: String::new(),
        vpa: String::new(),
        is_credit: None,
        channel_label: None,
    }
}

/// Generates descriptive human title when a CSV/PDF row has an empty `name`/`description`
/// and only provides a transaction `mode` (e.g., `bankstatements.csv`).
pub fn format_mode_fallback_title(mode: &str, is_credit: bool) -> String {
    let m = mode.trim().to_ascii_uppercase();
    if m.is_empty() {
        return if is_credit {
            "Bank Credit".into()
        } else {
            "Bank Debit".into()
        };
    }
    if m.contains("SBINT") || m.contains("INT.PD") || m.contains("INTEREST") {
        return "Savings Bank Interest".into();
    }
    if m.contains("DEBIT CARD ANNUAL") || m.contains("ATMCARD AMC") || m.contains("CARD AMC") {
        return "Debit Card Annual Fee".into();
    }
    if m.contains("SMS CH") {
        return "Bank SMS Charges".into();
    }
    if m.contains("STOCK CH") || m.contains("DEMAT") {
        return "Demat / Stock Charges".into();
    }
    if m.contains("ATM") || m.contains("ATW") || m.contains("NFS") {
        return "ATM Cash Withdrawal".into();
    }
    if m.contains("NEFT") {
        return "NEFT Transfer".into();
    }
    if m.contains("IMPS") {
        return "IMPS Transfer".into();
    }
    if m.contains("RTGS") {
        return "RTGS Transfer".into();
    }
    if m.contains("ECS") || m.contains("ACH") {
        return if is_credit {
            "ECS Dividend / Credit".into()
        } else {
            "ECS Auto-Debit".into()
        };
    }
    if m.contains("CHEQUE") || m.contains("CHQ") || m.contains("CLG") {
        return "Cheque Transfer".into();
    }
    if m.contains("UPI") {
        return if is_credit {
            "UPI Receipt".into()
        } else {
            "UPI Transfer".into()
        };
    }
    normalize_title_case(mode)
}

/// Core 100+ pattern Indian brand dictionary, category resolver & narration intelligence engine.
pub fn classify_indian_transaction(
    raw_narration: &str,
    explicit_name: &str,
    explicit_vpa: &str,
    mode_hint: &str,
    is_credit: bool,
    owner_name: Option<&str>,
) -> ClassifiedNarration {
    let structured = extract_structured_narration(raw_narration);

    let effective_credit = structured.is_credit.unwrap_or(is_credit);
    let effective_vpa = if !explicit_vpa.trim().is_empty() {
        explicit_vpa.trim().to_ascii_lowercase()
    } else {
        structured.vpa.clone()
    };
    let effective_utr = structured.utr.clone();

    let raw_party = if !explicit_name.trim().is_empty() {
        explicit_name.trim().to_string()
    } else if !structured.counterparty.trim().is_empty() {
        structured.counterparty.trim().to_string()
    } else {
        String::new()
    };

    let hay = format!(
        "{raw_narration} {raw_party} {effective_vpa} {mode_hint}"
    )
    .to_ascii_lowercase();

    // 1. Self-Transfer detection (keyword markers OR owner name match from statement header)
    const SELF_MARKERS: &[&str] = &[
        "self transfer",
        "self-transfer",
        "own account",
        "own a/c",
        "own bank",
        "to self",
    ];
    if SELF_MARKERS.iter().any(|m| hay.contains(m))
        || matches_account_owner(owner_name, raw_narration, &raw_party, &effective_vpa)
    {
        let label = if let Some(owner) = owner_name.filter(|s| !s.trim().is_empty()) {
            format!("Own Account · {}", normalize_title_case(owner))
        } else if !raw_party.is_empty() && !raw_party.contains('@') {
            format!("Self Transfer · {}", normalize_title_case(&raw_party))
        } else {
            "Own Account · Self Transfer".into()
        };
        return ClassifiedNarration {
            title: label.clone(),
            merchant: label,
            vpa: effective_vpa,
            utr: effective_utr,
            category: Category::Transfer,
            txn_kind: TxnKind::SelfTransfer,
            brand_key: "transfer".into(),
            is_autopay: false,
            needs_review: false,
        };
    }

    // 2. Reversal / Refund / Incoming Broker Payout Credits (before outgoing SIP rules!)
    if effective_credit || hay.contains("upi/reversal") {
        if hay.contains("itdtax")
            || hay.contains("income tax refund")
            || hay.contains("itd tax refund")
        {
            return ClassifiedNarration {
                title: "Income Tax Refund".into(),
                merchant: "Income Tax Department".into(),
                vpa: effective_vpa,
                utr: effective_utr,
                category: Category::Salary,
                txn_kind: TxnKind::Income,
                brand_key: "bank_in".into(),
                is_autopay: false,
                needs_review: false,
            };
        }
        if hay.contains("upi/reversal")
            || contains_token_word(&hay, "reversal")
            || contains_token_word(&hay, "refund")
            || hay.contains("refunded")
        {
            return ClassifiedNarration {
                title: "UPI Reversal · Refund".into(),
                merchant: "UPI Reversal".into(),
                vpa: effective_vpa,
                utr: effective_utr,
                category: Category::Transfer,
                txn_kind: TxnKind::Income,
                brand_key: "bank_in".into(),
                is_autopay: false,
                needs_review: false,
            };
        }
        if contains_token_word(&hay, "cashback") {
            return ClassifiedNarration {
                title: "Cashback · Refund".into(),
                merchant: "Cashback".into(),
                vpa: effective_vpa,
                utr: effective_utr,
                category: Category::Transfer,
                txn_kind: TxnKind::Income,
                brand_key: "bank_in".into(),
                is_autopay: false,
                needs_review: false,
            };
        }
        // Incoming investment payouts / withdrawals (e.g. NEXTBILLION / Groww / Zerodha)
        let is_dividend = hay.contains("fnldiv")
            || contains_token_word(&hay, "div")
            || hay.contains("dividend")
            || hay.contains("achcr");
        if !is_dividend {
            if hay.contains("nextbillion") || hay.contains("groww") {
                return ClassifiedNarration {
                    title: "Groww · Withdrawal / Payout".into(),
                    merchant: "Groww".into(),
                    vpa: effective_vpa,
                    utr: effective_utr,
                    category: Category::Salary,
                    txn_kind: TxnKind::Income,
                    brand_key: "bank_in".into(),
                    is_autopay: false,
                    needs_review: false,
                };
            }
            if hay.contains("zerodha") {
                return ClassifiedNarration {
                    title: "Zerodha · Withdrawal / Payout".into(),
                    merchant: "Zerodha".into(),
                    vpa: effective_vpa,
                    utr: effective_utr,
                    category: Category::Salary,
                    txn_kind: TxnKind::Income,
                    brand_key: "bank_in".into(),
                    is_autopay: false,
                    needs_review: false,
                };
            }
            if hay.contains("upstox") || hay.contains("angel one") || hay.contains("angelone")
                || hay.contains("kuvera") || hay.contains("indmoney") || contains_token_word(&hay, "dhan")
            {
                let label = if !raw_party.is_empty() {
                    format!("{} · Payout", normalize_title_case(&raw_party))
                } else {
                    "Investment Payout".into()
                };
                return ClassifiedNarration {
                    title: label.clone(),
                    merchant: label,
                    vpa: effective_vpa,
                    utr: effective_utr,
                    category: Category::Salary,
                    txn_kind: TxnKind::Income,
                    brand_key: "bank_in".into(),
                    is_autopay: false,
                    needs_review: false,
                };
            }
        }
    }

    // 2b. SIP / Mutual Fund / Broker Investment detection (outgoing) -> TxnKind::Investment
    let investment_brand: Option<&'static str> = if hay.contains("zerodha")
        || hay.contains("coin by zerodha")
        || contains_token_word(&hay, "kite")
    {
        Some("Zerodha · Kite / SIP")
    } else if hay.contains("hdfcmf") || hay.contains("hdfc mutual") {
        Some("HDFC Mutual Fund SIP")
    } else if hay.contains("canrobmfsip") || hay.contains("canara robeco") {
        Some("Canara Robeco MF SIP")
    } else if hay.contains("mirassmfsip") || hay.contains("mirae asset") {
        Some("Mirae Asset MF SIP")
    } else if hay.contains("nippon") {
        Some("Nippon India SIP")
    } else if hay.contains("bsestarmfr") || hay.contains("bse star") {
        Some("BSE Star MF SIP")
    } else if hay.contains("iccl-groww")
        || hay.contains("iccl.groww")
        || hay.contains("nextbillion")
        || hay.contains("groww")
    {
        if hay.contains("sip") || hay.contains("mutual fund") || hay.contains("mandate") {
            Some("Groww · Mutual Fund SIP")
        } else {
            Some("Groww · Investment")
        }
    } else if hay.contains("indiancl") || hay.contains("indianci") || hay.contains("indian clearing") || hay.contains("iccl") {
        Some("Indian Clearing Corp SIP")
    } else if hay.contains("kuvera") {
        Some("Kuvera SIP")
    } else if hay.contains("indmoney") {
        Some("INDmoney SIP")
    } else if hay.contains("paytm money") {
        Some("Paytm Money SIP")
    } else if hay.contains("upstox") {
        Some("Upstox · Investment")
    } else if hay.contains("angel one") || hay.contains("angelone") {
        Some("Angel One · Investment")
    } else if contains_token_word(&hay, "dhan") && (hay.contains("brok") || hay.contains("sec") || hay.contains("invest") || effective_vpa.contains("dhan")) {
        Some("Dhan · Investment")
    } else if hay.contains("mfcentral") || hay.contains("cams") || hay.contains("kfintech") {
        Some("Mutual Fund SIP")
    } else if contains_token_word(&hay, "nps") {
        Some("NPS Contribution")
    } else if contains_token_word(&hay, "ppf") {
        Some("PPF Contribution")
    } else if hay.contains("mfsip")
        || hay.contains("mutual fund")
        || contains_token_word(&hay, "sip")
    {
        Some("Mutual Fund SIP")
    } else {
        None
    };

    if let Some(inv_title) = investment_brand {
        let b_key = if inv_title.contains("Zerodha") || inv_title.contains("Coin") {
            "zerodha"
        } else {
            "sip"
        };
        return ClassifiedNarration {
            title: inv_title.to_string(),
            merchant: inv_title.to_string(),
            vpa: effective_vpa,
            utr: effective_utr,
            category: Category::Investment,
            txn_kind: TxnKind::Investment,
            brand_key: b_key.into(),
            is_autopay: true,
            needs_review: false,
        };
    }

    // 3. Credits: Salary, Tax Refunds, Dividends, Bank Interest, Merchant Refunds, P2P Receipts
    if effective_credit {
        if hay.contains("myntra") {
            return ClassifiedNarration {
                title: "Myntra".into(),
                merchant: "Myntra".into(),
                vpa: effective_vpa,
                utr: effective_utr,
                category: Category::Shopping,
                txn_kind: TxnKind::Income,
                brand_key: "myntra".into(),
                is_autopay: false,
                needs_review: false,
            };
        }
        if hay.contains("amazon") || hay.contains("flipkart") || hay.contains("ajio") || hay.contains("nykaa") {
            let (m, b) = if hay.contains("amazon") {
                ("Amazon", "amazon")
            } else if hay.contains("flipkart") {
                ("Flipkart", "flipkart")
            } else if hay.contains("ajio") {
                ("Ajio", "shopping")
            } else {
                ("Nykaa", "shopping")
            };
            return ClassifiedNarration {
                title: m.into(),
                merchant: m.into(),
                vpa: effective_vpa,
                utr: effective_utr,
                category: Category::Shopping,
                txn_kind: TxnKind::Income,
                brand_key: b.into(),
                is_autopay: false,
                needs_review: false,
            };
        }
        if hay.contains("swiggy") || hay.contains("zomato") {
            let m = if hay.contains("swiggy") { "Swiggy" } else { "Zomato" };
            return ClassifiedNarration {
                title: m.into(),
                merchant: m.into(),
                vpa: effective_vpa,
                utr: effective_utr,
                category: Category::Food,
                txn_kind: TxnKind::Income,
                brand_key: "swiggy".into(),
                is_autopay: false,
                needs_review: false,
            };
        }
        if hay.contains("itdtax") || hay.contains("income tax refund") || hay.contains("itd tax refund") {
            return ClassifiedNarration {
                title: "Income Tax Refund".into(),
                merchant: "Income Tax Department".into(),
                vpa: effective_vpa,
                utr: effective_utr,
                category: Category::Salary,
                txn_kind: TxnKind::Income,
                brand_key: "bank_in".into(),
                is_autopay: false,
                needs_review: false,
            };
        }
        if hay.contains("sbint")
            || hay.contains("interest credit")
            || hay.contains("sb int")
            || hay.contains("int.pd")
            || mode_hint.trim().eq_ignore_ascii_case("sbint")
        {
            return ClassifiedNarration {
                title: "Savings Bank Interest".into(),
                merchant: "Savings Bank Interest".into(),
                vpa: effective_vpa,
                utr: effective_utr,
                category: Category::Salary,
                txn_kind: TxnKind::Income,
                brand_key: "bank_in".into(),
                is_autopay: false,
                needs_review: false,
            };
        }
        if hay.contains("fnldiv") || contains_token_word(&hay, "div") || hay.contains("dividend") || (hay.contains("achcr") && !hay.contains("salary")) {
            let div_title = if hay.contains("deepak") {
                "Dividend · Deepak Nitrite".to_string()
            } else if hay.contains("apsez") || hay.contains("adani") {
                "Dividend · APSEZ".to_string()
            } else if !raw_party.is_empty() {
                let cleaned = normalize_title_case(
                    raw_party
                        .trim_start_matches("ACHCr ")
                        .trim_start_matches("ACH CR ")
                        .trim_end_matches("DIV")
                        .trim(),
                );
                if cleaned.is_empty() {
                    "Stock Dividend".into()
                } else {
                    format!("Dividend · {cleaned}")
                }
            } else {
                "Stock Dividend".into()
            };
            return ClassifiedNarration {
                title: div_title.clone(),
                merchant: div_title,
                vpa: effective_vpa,
                utr: effective_utr,
                category: Category::Salary,
                txn_kind: TxnKind::Income,
                brand_key: "sip".into(),
                is_autopay: false,
                needs_review: false,
            };
        }
        if hay.contains("physicswallah") {
            return ClassifiedNarration {
                title: "PhysicsWallah".into(),
                merchant: "PhysicsWallah".into(),
                vpa: effective_vpa,
                utr: effective_utr,
                category: Category::Salary,
                txn_kind: TxnKind::Income,
                brand_key: "salary".into(),
                is_autopay: false,
                needs_review: false,
            };
        }
        if hay.contains("clave") {
            return ClassifiedNarration {
                title: "Transfer from Clave Vance".into(),
                merchant: "Clave Vance".into(),
                vpa: effective_vpa,
                utr: effective_utr,
                category: Category::Salary,
                txn_kind: TxnKind::Income,
                brand_key: "clave".into(),
                is_autopay: false,
                needs_review: false,
            };
        }
        if hay.contains("salary") || hay.contains("payroll") || hay.contains("techcorp") {
            let label = if !raw_party.is_empty() {
                normalize_title_case(&raw_party)
            } else {
                "Salary Credited".into()
            };
            return ClassifiedNarration {
                title: label.clone(),
                merchant: label,
                vpa: effective_vpa,
                utr: effective_utr,
                category: Category::Salary,
                txn_kind: TxnKind::Income,
                brand_key: "salary".into(),
                is_autopay: false,
                needs_review: false,
            };
        }

        let credit_name = if !raw_party.is_empty() {
            normalize_title_case(&raw_party)
        } else {
            format_mode_fallback_title(mode_hint, true)
        };
        let is_bank_credit = structured.channel_label.is_some()
            && !effective_vpa.contains('@')
            && (credit_name.contains("NEFT") || credit_name.contains("Interest") || credit_name.contains("ECS"));
        return ClassifiedNarration {
            title: credit_name.clone(),
            merchant: credit_name,
            vpa: effective_vpa,
            utr: effective_utr,
            category: Category::Salary,
            txn_kind: TxnKind::Income,
            brand_key: if is_bank_credit { "bank_in".into() } else { "salary".into() },
            is_autopay: false,
            needs_review: false,
        };
    }

    // 3b. ATM Cash Withdrawal (takes precedence over street location "at MG ROAD")
    if !effective_credit
        && (hay.contains("atm cash")
            || hay.contains("cash withdrawn")
            || hay.contains("withdrawn at")
            || hay.contains("atm wdl"))
    {
        return ClassifiedNarration {
            title: "ATM Cash Withdrawal".into(),
            merchant: "ATM Cash Withdrawal".into(),
            vpa: effective_vpa,
            utr: effective_utr,
            category: Category::Other,
            txn_kind: TxnKind::Expense,
            brand_key: "bank".into(),
            is_autopay: false,
            needs_review: true,
        };
    }

    // 4. Outgoing Merchant / Brand / Charge / P2P Classification (100+ Indian patterns)
    let brand_match: Option<(&str, Category, &'static str, bool)> = if hay.contains("jio prep") || hay.contains("jioinapp") || hay.contains("jiofiber") || contains_token_word(&hay, "jio") || hay.contains("jiopay") {
        Some((if hay.contains("jiofiber") { "JioFiber" } else { "Jio Recharge" }, Category::Bills, "jio", true))
    } else if hay.contains("airtel")
        && (!hay.contains("airtel payments bank")
            || raw_party.to_ascii_lowercase().contains("airtel"))
    {
        Some(("Airtel", Category::Bills, "bills", true))
    } else if hay.contains("vodafone") || contains_token_word(&hay, "vi") || hay.contains("vi prepaid") {
        Some(("Vi Telecom", Category::Bills, "bills", true))
    } else if hay.contains("act fibernet") || hay.contains("actcorp") || hay.contains("hathway") {
        Some(("ACT Fibernet", Category::Bills, "bills", true))
    } else if hay.contains("bescom") {
        Some(("BESCOM Electricity", Category::Bills, "bills", true))
    } else if hay.contains("hescom") {
        Some(("HESCOM Electricity", Category::Bills, "bills", true))
    } else if hay.contains("goaselec") || hay.contains("goa elec") {
        Some(("Goa Electricity", Category::Bills, "bills", true))
    } else if hay.contains("mahadiscom") || hay.contains("mseb") || hay.contains("tata power") || hay.contains("adani elec") || hay.contains("electricity") || hay.contains("water bill") {
        Some(("Electricity & Utility", Category::Bills, "bills", true))
    } else if hay.contains("debit card annual") || hay.contains("atmcard amc") || hay.contains("card amc") {
        Some(("Debit Card Annual Fee", Category::Bills, "bank", false))
    } else if hay.contains("sms charges") || hay.contains("sms alert ch") {
        Some(("Bank SMS Charges", Category::Bills, "bank", false))
    } else if hay.contains("stock chrg") || hay.contains("demat") {
        Some(("Demat / Stock Charges", Category::Bills, "bank", false))
    } else if hay.contains("swiggy") {
        Some(("Swiggy", Category::Food, "swiggy", false))
    } else if hay.contains("zomato") {
        Some(("Zomato", Category::Food, "swiggy", false))
    } else if hay.contains("dominos") || hay.contains("domino's") {
        Some(("Domino's Pizza", Category::Food, "dominos", false))
    } else if hay.contains("wow momo") || hay.contains("wow! momo") {
        Some(("Wow! Momo", Category::Food, "coffee", false))
    } else if hay.contains("the zaik") || hay.contains("zaika") {
        Some(("The Zaika", Category::Food, "coffee", false))
    } else if hay.contains("blinkit") {
        Some(("Blinkit", Category::Shopping, "shopping", false))
    } else if hay.contains("zepto") {
        Some(("Zepto", Category::Shopping, "shopping", false))
    } else if hay.contains("instamart") {
        Some(("Swiggy Instamart", Category::Shopping, "swiggy", false))
    } else if hay.contains("blue tokai") || hay.contains("bluetokai") {
        Some(("Blue Tokai Coffee", Category::Food, "coffee", false))
    } else if hay.contains("starbucks") {
        Some(("Starbucks", Category::Food, "coffee", false))
    } else if hay.contains("third wave") || hay.contains("chaayos") || hay.contains("chai point") || hay.contains("coffee") || hay.contains("cafe") || hay.contains("bakery") || hay.contains("bakers") || hay.contains("sweets") || hay.contains("restaurant") || hay.contains("dhabha") || hay.contains("dhaba") || hay.contains("kfc") || hay.contains("mcdonald") || hay.contains("burger king") || hay.contains("pizza hut") || hay.contains("haldiram") || hay.contains("bikaner") || hay.contains("eatfit") {
        let pretty = if raw_party.is_empty() { "Dining & Cafe".into() } else { normalize_title_case(&raw_party) };
        return ClassifiedNarration {
            title: pretty.clone(),
            merchant: pretty,
            vpa: effective_vpa,
            utr: effective_utr,
            category: Category::Food,
            txn_kind: TxnKind::Expense,
            brand_key: "coffee".into(),
            is_autopay: false,
            needs_review: false,
        };
    } else if hay.contains("1mghealt") || hay.contains("tata 1mg") || hay.contains("1mg") {
        Some(("Tata 1mg", Category::Health, "health", false))
    } else if hay.contains("pvss hos") || hay.contains("hospital") || hay.contains("apollo") || hay.contains("pharmeasy") || hay.contains("medplus") || hay.contains("pharmacy") || hay.contains("clinic") || hay.contains("diagnostic") || hay.contains("health") || hay.contains("medical") {
        let name = if hay.contains("pvss") {
            "PVSS Hospital".to_string()
        } else if hay.contains("apollo") {
            "Apollo Pharmacy".to_string()
        } else if hay.contains("pharmeasy") {
            "PharmEasy".to_string()
        } else if raw_party.is_empty() {
            "Health & Medical".to_string()
        } else {
            normalize_title_case(&raw_party)
        };
        return ClassifiedNarration {
            title: name.clone(),
            merchant: name,
            vpa: effective_vpa,
            utr: effective_utr,
            category: Category::Health,
            txn_kind: TxnKind::Expense,
            brand_key: "health".into(),
            is_autopay: false,
            needs_review: false,
        };
    } else if hay.contains("flipkart") {
        Some(("Flipkart", Category::Shopping, "flipkart", false))
    } else if hay.contains("amazon p") || hay.contains("amazon i") || hay.contains("amazon.in") || hay.contains("amazon") {
        Some(("Amazon", Category::Shopping, "amazon", false))
    } else if hay.contains("myntracom") || hay.contains("myntra") {
        Some(("Myntra", Category::Shopping, "myntra", false))
    } else if hay.contains("nykaa") {
        Some(("Nykaa", Category::Shopping, "shopping", false))
    } else if hay.contains("meesho") {
        Some(("Meesho", Category::Shopping, "shopping", false))
    } else if hay.contains("dmart") {
        Some(("DMart", Category::Shopping, "shopping", false))
    } else if hay.contains("reliance") || hay.contains("ajio") || hay.contains("croma") || hay.contains("decathlon") || hay.contains("bigbasket") || hay.contains("jiomart") || hay.contains("ikea") || hay.contains("zudio") || hay.contains("westside") || hay.contains("trent") {
        let name = if raw_party.is_empty() { "Retail Shopping".into() } else { normalize_title_case(&raw_party) };
        return ClassifiedNarration {
            title: name.clone(),
            merchant: name,
            vpa: effective_vpa,
            utr: effective_utr,
            category: Category::Shopping,
            txn_kind: TxnKind::Expense,
            brand_key: "shopping".into(),
            is_autopay: false,
            needs_review: false,
        };
    } else if hay.contains("delhimetro") || hay.contains("delhi me") {
        Some(("Delhi Metro", Category::Travel, "metro", false))
    } else if hay.contains("namma metro") || hay.contains("bmrc") || hay.contains("mumbai metro") || contains_token_word(&hay, "metro") {
        Some(("Metro Transit", Category::Travel, "metro", false))
    } else if hay.contains("gip park") {
        Some(("GIP Parking", Category::Travel, "uber", false))
    } else if hay.contains("uber") {
        Some(("Uber", Category::Travel, "uber", false))
    } else if hay.contains("ola") && (hay.contains("cab") || hay.contains("money") || hay.contains("ani") || effective_vpa.contains("ola")) {
        Some(("Ola Cabs", Category::Travel, "uber", false))
    } else if hay.contains("rapido") {
        Some(("Rapido", Category::Travel, "uber", false))
    } else if hay.contains("irctc") {
        Some(("IRCTC Rail", Category::Travel, "uber", false))
    } else if hay.contains("indigo") || hay.contains("makemytrip") || hay.contains("goibibo") || hay.contains("redbus") || hay.contains("air india") || hay.contains("akasa") {
        let name = if raw_party.is_empty() { "Travel Booking".into() } else { normalize_title_case(&raw_party) };
        return ClassifiedNarration {
            title: name.clone(),
            merchant: name,
            vpa: effective_vpa,
            utr: effective_utr,
            category: Category::Travel,
            txn_kind: TxnKind::Expense,
            brand_key: "uber".into(),
            is_autopay: false,
            needs_review: false,
        };
    } else if hay.contains("hpcl") || hay.contains("h p cent") || hay.contains("bpcl") || hay.contains("iocl") || hay.contains("petrol") || hay.contains("fastag") || hay.contains("shell india") {
        let name = if hay.contains("fastag") {
            "FASTag Toll".into()
        } else if raw_party.is_empty() {
            "Fuel & Petrol".into()
        } else {
            format!("{} (Fuel)", normalize_title_case(&raw_party))
        };
        return ClassifiedNarration {
            title: name.clone(),
            merchant: name,
            vpa: effective_vpa,
            utr: effective_utr,
            category: Category::Travel,
            txn_kind: TxnKind::Expense,
            brand_key: "uber".into(),
            is_autopay: false,
            needs_review: false,
        };
    } else if hay.contains("youtube") {
        Some(("YouTube Premium", Category::Entertainment, "youtube", true))
    } else if hay.contains("spotify") {
        Some(("Spotify", Category::Entertainment, "spotify", true))
    } else if hay.contains("netflix") {
        Some(("Netflix", Category::Entertainment, "youtube", true))
    } else if hay.contains("hotstar") || hay.contains("prime video") || hay.contains("bookmyshow") || hay.contains("sony liv") || hay.contains("zee5") {
        let name = if hay.contains("bookmyshow") { "BookMyShow".into() } else if raw_party.is_empty() { "Streaming".into() } else { normalize_title_case(&raw_party) };
        return ClassifiedNarration {
            title: name.clone(),
            merchant: name,
            vpa: effective_vpa,
            utr: effective_utr,
            category: Category::Entertainment,
            txn_kind: TxnKind::Expense,
            brand_key: "youtube".into(),
            is_autopay: !hay.contains("bookmyshow"),
            needs_review: false,
        };
    } else if hay.contains("figma") {
        Some(("Figma", Category::Bills, "figma", true))
    } else if hay.contains("chatgpt") || hay.contains("openai") {
        Some(("ChatGPT", Category::Bills, "bills", true))
    } else if hay.contains("apple") || hay.contains("adobe") {
        let name = if hay.contains("apple") { "Apple Services" } else { "Adobe" };
        Some((name, Category::Bills, "bills", true))
    } else if hay.contains("phonepe") && raw_party.is_empty() {
        Some(("PhonePe Payment", Category::Other, "phonepe", false))
    } else if hay.contains("iskcon") {
        Some(("ISKCON Temple", Category::Other, "upi", false))
    } else {
        None
    };

    if let Some((clean_m, cat, b_key, autopay)) = brand_match {
        // Only preserve longer human notes (e.g., "Swiggy · Lunch Bowl"); normalize truncated tokens like "myntracom" -> "Myntra"
        let keep_richer_title = (raw_party.contains('·') || raw_party.contains(' '))
            && raw_party.len() > clean_m.len()
            && !raw_party.contains('/')
            && raw_party.chars().any(|c| c.is_ascii_lowercase())
            && raw_party
                .to_ascii_lowercase()
                .contains(&clean_m.to_ascii_lowercase());
        let title = if keep_richer_title {
            raw_party.clone()
        } else {
            clean_m.to_string()
        };
        return ClassifiedNarration {
            title,
            merchant: clean_m.to_string(),
            vpa: effective_vpa,
            utr: effective_utr,
            category: cat,
            txn_kind: TxnKind::Expense,
            brand_key: b_key.into(),
            is_autopay: autopay || hay.contains("autopay") || hay.contains("mandate"),
            needs_review: false,
        };
    }

    // 5. Fallback for empty counterparty + mode OR clean personal ALLCAPS name (Vikrant, Pawan Jo, etc.)
    if raw_party.is_empty() {
        let is_atm = contains_token_word(&hay, "atm")
            || hay.contains("cash withdrawn")
            || hay.contains("withdrawn at");
        let is_card_spend = (hay.contains("credit card") || hay.contains("debit card") || hay.contains("card ending") || hay.contains("pos "))
            && (hay.contains("spent") || hay.contains("used") || hay.contains("debited"));
        let fallback_title = if is_atm {
            "ATM Cash Withdrawal".into()
        } else if is_card_spend {
            "Card Spend".into()
        } else if !mode_hint.trim().is_empty() {
            format_mode_fallback_title(mode_hint, false)
        } else if hay.contains("sbi") || hay.contains("sbipsg") || hay.contains("sbiinb") {
            "Bank Transfer (SBI)".into()
        } else if hay.contains("hdfc") {
            "Bank Transfer (HDFC)".into()
        } else if hay.contains("icici") {
            "Bank Transfer (ICICI)".into()
        } else if hay.contains("axis") {
            "Bank Transfer (Axis)".into()
        } else if hay.contains("kotak") {
            "Bank Transfer (Kotak)".into()
        } else if hay.contains("upi") {
            "UPI Transfer".into()
        } else {
            "Bank Transfer".into()
        };
        let is_bank_op = !mode_hint.trim().is_empty();
        let cat = if is_bank_op && (hay.contains("chrg") || hay.contains("fee") || hay.contains("amc") || hay.contains("ecs")) {
            Category::Bills
        } else if !effective_vpa.is_empty() {
            Category::Transfer
        } else {
            Category::Other
        };
        let needs_review = if !effective_vpa.is_empty() {
            true
        } else {
            !is_bank_op || matches!(
                fallback_title.as_str(),
                "ATM Cash Withdrawal" | "Card Spend" | "UPI Transfer" | "Bank Transfer"
            ) || fallback_title.starts_with("Bank Transfer (")
        };
        let b_key = if is_bank_op || fallback_title.starts_with("Bank Transfer") || is_atm || is_card_spend {
            "bank"
        } else if !effective_vpa.is_empty() {
            "p2p"
        } else {
            "upi"
        };
        let label = if !is_bank_op && !effective_vpa.is_empty() && !hay.contains("sbipsg") {
            effective_vpa.clone()
        } else {
            fallback_title
        };
        return ClassifiedNarration {
            title: label.clone(),
            merchant: label,
            vpa: effective_vpa,
            utr: effective_utr,
            category: cat,
            txn_kind: TxnKind::Expense,
            brand_key: b_key.into(),
            is_autopay: false,
            needs_review,
        };
    }

    let cleaned_name = normalize_title_case(&raw_party);
    let lower_name = cleaned_name.to_ascii_lowercase();
    let is_cryptic = lower_name.contains("paytmqr")
        || lower_name.contains("bharatpe")
        || lower_name.contains("unknown")
        || effective_vpa.starts_with("paytmqr")
        || (effective_vpa.chars().filter(|c| c.is_ascii_digit()).count() >= 4 && cleaned_name == effective_vpa);

    let looks_like_person = !is_cryptic
        && cleaned_name
            .chars()
            .all(|c| c.is_ascii_alphabetic() || c == ' ' || c == '.')
        && cleaned_name.split_whitespace().count() <= 3;

    let (cat, b_key) = if looks_like_person {
        (Category::Transfer, "p2p".to_string())
    } else {
        (Category::Other, "upi".to_string())
    };

    ClassifiedNarration {
        title: cleaned_name.clone(),
        merchant: cleaned_name,
        vpa: effective_vpa,
        utr: effective_utr,
        category: cat,
        txn_kind: TxnKind::Expense,
        brand_key: b_key,
        is_autopay: hay.contains("autopay") || hay.contains("mandate"),
        needs_review: is_cryptic,
    }
}

/// Computes a clean 2-letter monogram (e.g., "PK" for "Pulkit Khowal", "VK" for "Vikrant").
pub fn initials_monogram(name: &str) -> String {
    let words: Vec<&str> = name
        .split_whitespace()
        .filter(|w| w.chars().any(|c| c.is_ascii_alphabetic()))
        .collect();
    if words.len() >= 2 {
        let a = words[0]
            .chars()
            .find(|c| c.is_ascii_alphabetic())
            .unwrap_or('U');
        let b = words[words.len() - 1]
            .chars()
            .find(|c| c.is_ascii_alphabetic())
            .unwrap_or('P');
        return format!("{}{}", a.to_ascii_uppercase(), b.to_ascii_uppercase());
    }
    if let Some(first_word) = words.first() {
        let letters: Vec<char> = first_word
            .chars()
            .filter(|c| c.is_ascii_alphabetic())
            .map(|c| c.to_ascii_uppercase())
            .collect();
        if letters.len() >= 2 {
            // Prefer first letter + next consonant (matches "VK" for "Vikrant") when available
            let second = letters[1..]
                .iter()
                .copied()
                .find(|c| !matches!(c, 'A' | 'E' | 'I' | 'O' | 'U'))
                .unwrap_or(letters[1]);
            return format!("{}{}", letters[0], second);
        }
        if let Some(&ch) = letters.first() {
            return ch.to_string();
        }
    }
    "UP".into()
}
