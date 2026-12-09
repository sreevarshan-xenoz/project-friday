//! The spending allowance (A6): strictly opt-in, off by default.
//!
//! Spending money or signing up for anything is a hard stop
//! ([`crate::autonomy::hard_stop`]). With the allowance off every purchase
//! asks. With it on and limits set, FRIDAY may pay without asking only for a
//! one-off purchase whose amount is known and is inside both the per-task
//! limit and what is left of this calendar month's budget. Over the limit, an
//! unknown amount, another currency, or anything that is not a one-off
//! purchase (signing up, subscriptions, recurring charges, free trials that
//! need a card, cancelling) asks, with or without the allowance.
//!
//! Every spend is one line in the action log (the ledger: `friday ledger`,
//! the daily report); the month and per-task totals are read back from it, so
//! there is no second record. No real payment provider exists yet: the only
//! provider is [`NoProvider`], so a permitted purchase still comes back to the
//! person to complete, and nothing can really pay. Card numbers, bank details
//! and payment tokens are never stored or logged: [`mask_payment_text`] runs
//! on everything written.

use std::path::Path;

use chrono::{DateTime, Datelike, Local};
use serde::{Deserialize, Serialize};

/// The switch (opt-in: its flag file in the config folder).
pub const SWITCH: &str = "spending-allowance";
/// The limits, in the config folder; editable by hand.
const CONFIG_FILE: &str = "spending.json";
/// The ledger tool name for a spend (a line of the action log).
pub const LEDGER_TOOL: &str = "spend";

/// The person's limits, in minor units (cents) of one currency.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Config {
    pub currency: String,
    pub task_limit: i64,
    pub month_limit: i64,
}

/// What kind of payment this is. Only [`Kind::OneOff`] can ever be paid
/// without asking.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    OneOff,
    Subscription,
    Recurring,
    Signup,
    FreeTrial,
    Cancel,
}

/// A purchase a step wants to make.
#[derive(Debug, Clone, PartialEq)]
pub struct Purchase {
    /// In major units (4.99), when the step says; `None` when unknown.
    pub amount: Option<f64>,
    pub currency: String,
    pub kind: Kind,
    pub merchant: String,
    pub why: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    Allow,
    Ask(String),
}

/// Currencies with no minor unit: the cent maths here would be wrong.
const NO_MINOR_UNIT: [&str; 6] = ["JPY", "KRW", "VND", "CLP", "ISK", "UGX"];

/// Major units to minor units, or `None` for an amount that can't be paid
/// (NaN, infinite, zero, negative, absurd, or less than a cent).
fn to_minor(amount: f64) -> Option<i64> {
    if !amount.is_finite() || amount <= 0.0 || amount > 1e12 {
        return None;
    }
    let minor = (amount * 100.0).round() as i64;
    (minor > 0).then_some(minor)
}

/// "20" or "20.5" or "20.50" to minor units; no signs, no more than two
/// decimals (for the CLI).
pub fn parse_minor(text: &str) -> Option<i64> {
    let t = text.trim();
    let (whole, frac) = t.split_once('.').unwrap_or((t, ""));
    if whole.is_empty() && frac.is_empty()
        || !whole.chars().all(|c| c.is_ascii_digit())
        || !frac.chars().all(|c| c.is_ascii_digit())
        || frac.len() > 2
    {
        return None;
    }
    let w: i64 = if whole.is_empty() {
        0
    } else {
        whole.parse().ok()?
    };
    let f: i64 = format!("{frac:0<2}").parse().ok()?;
    w.checked_mul(100)?.checked_add(f)
}

pub fn format_minor(minor: i64, currency: &str) -> String {
    format!("{}.{:02} {currency}", minor / 100, minor % 100)
}

/// Pure: may this purchase go ahead without asking? `task_spent` and
/// `month_spent` are already-spent minor units in `cfg.currency`, read from
/// the ledger. `cfg` is `None` when the allowance is off.
pub fn decide(
    cfg: Option<&Config>,
    purchase: &Purchase,
    task_spent: i64,
    month_spent: i64,
) -> Decision {
    let ask = |why: &str| Decision::Ask(why.to_string());
    let Some(cfg) = cfg else {
        return ask("the spending allowance is off");
    };
    match purchase.kind {
        Kind::OneOff => {}
        Kind::Subscription | Kind::Recurring => {
            return ask("it is a subscription or recurring charge; those always ask")
        }
        Kind::Signup => return ask("it signs up for something; that always asks"),
        Kind::FreeTrial => return ask("it starts a trial that needs a card; that always asks"),
        Kind::Cancel => return ask("it cancels something; that always asks"),
    }
    if cfg.task_limit <= 0 || cfg.month_limit <= 0 || cfg.currency.is_empty() {
        return ask("no spending limit is set (friday spending limit task|month <amount>)");
    }
    let Some(amount) = purchase.amount else {
        return ask("the amount is not known");
    };
    let Some(minor) = to_minor(amount) else {
        return ask("the amount is not a valid price");
    };
    let currency = purchase.currency.trim().to_ascii_uppercase();
    if currency != cfg.currency.to_ascii_uppercase() {
        return ask("it is not in the currency your limits are set in");
    }
    if NO_MINOR_UNIT.contains(&currency.as_str()) {
        return ask("this currency has no cents and is not supported yet");
    }
    if task_spent.saturating_add(minor) > cfg.task_limit {
        return ask("it is over this task's spending limit");
    }
    if month_spent.saturating_add(minor) > cfg.month_limit {
        return ask("it is over what is left of this month's budget");
    }
    Decision::Allow
}

pub fn config_path() -> std::path::PathBuf {
    crate::features::config_dir().join(CONFIG_FILE)
}

pub fn load_config() -> Option<Config> {
    let text = std::fs::read_to_string(config_path()).ok()?;
    serde_json::from_str(&text).ok()
}

pub fn save_config(cfg: &Config) -> std::io::Result<()> {
    let path = config_path();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    std::io::Write::write_all(
        &mut opts.open(&tmp)?,
        serde_json::to_string_pretty(cfg)?.as_bytes(),
    )?;
    std::fs::rename(tmp, path)
}

/// The allowance as it stands now: the config when the switch is on, the
/// panic switch is not holding FRIDAY, and the config reads; otherwise `None`.
/// Panic: `friday panic on` also removes the switch's flag, so the allowance
/// stays off after `panic off` until the person turns it on again.
pub fn active_config(state_dir: &Path) -> Option<Config> {
    if !crate::features::opt_in_on(SWITCH) || state_dir.join("panic").exists() {
        return None;
    }
    load_config()
}

/// Spent so far, in `currency` minor units, derived from the ledger:
/// (this goal, this local calendar month).
pub fn totals(state_dir: &Path, goal: &str, currency: &str, now: DateTime<Local>) -> (i64, i64) {
    let (mut task, mut month) = (0i64, 0i64);
    let Ok(text) = std::fs::read_to_string(state_dir.join(crate::action_log::FILE)) else {
        return (0, 0);
    };
    for line in text.lines().filter(|l| l.contains("\"amount_minor\"")) {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        if v["tool"] != LEDGER_TOOL || !v["currency"].as_str().is_some_and(|c| c == currency) {
            continue;
        }
        let Some(minor) = v["amount_minor"].as_i64() else {
            continue;
        };
        let Some(at) = v["ts"]
            .as_str()
            .and_then(|t| DateTime::parse_from_rfc3339(t).ok())
            .map(|t| t.with_timezone(&Local))
        else {
            continue;
        };
        if (at.year(), at.month()) == (now.year(), now.month()) {
            month = month.saturating_add(minor);
        }
        if !goal.is_empty() && v["goal"] == goal {
            task = task.saturating_add(minor);
        }
    }
    (task, month)
}

/// Replaces card-number-like digit runs (13 to 19 digits, spaces and dashes
/// allowed between) with `[card masked]`, and any long token with `***`.
pub fn mask_payment_text(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_ascii_digit() {
            let (mut j, mut digits) = (i, 0);
            let mut end = i;
            while j < chars.len()
                && (chars[j].is_ascii_digit()
                    || ((chars[j] == ' ' || chars[j] == '-') && digits > 0))
            {
                if chars[j].is_ascii_digit() {
                    digits += 1;
                    end = j + 1;
                }
                j += 1;
            }
            if (13..=19).contains(&digits) {
                out.push_str("[card masked]");
            } else {
                out.extend(&chars[i..end]);
            }
            i = end;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    crate::stop_detail::mask_bare_tokens(&out)
}

/// A purchase read from a shell command that the hard-stop card calls a
/// spend (`stripe pay --amount 4.99 --currency usd --merchant Acme`). Anything
/// that does not say plainly it is a one-off is not one: a word for a
/// subscription, plan, trial, account or cancelling makes it ask.
pub fn purchase_from_command(cmd: &str) -> Option<Purchase> {
    let stop = crate::stop_detail::for_command(cmd, None)?;
    if stop.kind != crate::stop_detail::StopKind::Spend {
        return None;
    }
    let words: Vec<&str> = cmd.split_whitespace().collect();
    let flag = |names: &[&str]| -> Option<String> {
        words.iter().enumerate().find_map(|(i, w)| {
            names.iter().find_map(|n| {
                if w == n {
                    words.get(i + 1).map(|v| v.to_string())
                } else {
                    w.strip_prefix(&format!("{n}=")).map(str::to_string)
                }
            })
        })
    };
    let symbol_amount = words.iter().find_map(|w| {
        let w = w.trim_matches(|c: char| matches!(c, ',' | ';' | '(' | ')'));
        ["$", "€", "£"].iter().find_map(|s| {
            w.strip_prefix(s)
                .filter(|r| r.chars().any(|c| c.is_ascii_digit()))
                .map(|r| (r.to_string(), *s))
        })
    });
    let raw = flag(&["--amount", "-a"]).or_else(|| symbol_amount.as_ref().map(|(a, _)| a.clone()));
    let amount = raw.and_then(|a| a.trim_start_matches(['$', '€', '£']).parse::<f64>().ok());
    let currency = flag(&["--currency", "-c"])
        .or_else(|| {
            symbol_amount.as_ref().map(|(_, s)| {
                match *s {
                    "$" => "USD",
                    "€" => "EUR",
                    _ => "GBP",
                }
                .to_string()
            })
        })
        .unwrap_or_default();
    let lower = cmd.to_ascii_lowercase();
    let has = |ws: &[&str]| ws.iter().any(|w| lower.contains(w));
    let kind = if has(&["cancel", "refund"]) {
        Kind::Cancel
    } else if has(&["trial"]) {
        Kind::FreeTrial
    } else if has(&["signup", "sign-up", "account", "customer"]) {
        Kind::Signup
    } else if has(&[
        "recurring",
        "interval",
        "monthly",
        "yearly",
        "annual",
        "weekly",
    ]) {
        Kind::Recurring
    } else if has(&["subscri", "plan", "membership"]) {
        Kind::Subscription
    } else {
        Kind::OneOff
    };
    let merchant = flag(&["--merchant", "--payee", "--to", "--recipient"]).unwrap_or_default();
    Some(Purchase {
        amount,
        currency,
        kind,
        merchant,
        why: "a step of your task".into(),
    })
}

/// `friday spending status`.
pub fn status_text(state_dir: &Path, now: DateTime<Local>) -> String {
    let cfg = load_config().unwrap_or_default();
    let on = crate::features::opt_in_on(SWITCH);
    let cur = if cfg.currency.is_empty() {
        "(not set)"
    } else {
        &cfg.currency
    };
    let (_, month) = totals(state_dir, "", &cfg.currency, now);
    let show = |m: i64| {
        if m <= 0 {
            "not set".to_string()
        } else {
            format_minor(m, &cfg.currency)
        }
    };
    let left = if cfg.month_limit > 0 {
        format_minor((cfg.month_limit - month).max(0), &cfg.currency)
    } else {
        "not set".to_string()
    };
    format!(
        "Spending allowance: {}\nCurrency: {cur}\nPer task: {}\nPer month: {}\nSpent this month: {}\nRemaining this month: {left}\nIt pays without asking only for a one-off purchase inside both limits; everything else asks. No payment provider is connected yet, so nothing is paid for you.",
        if on { "on" } else { "off (the default)" },
        show(cfg.task_limit),
        show(cfg.month_limit),
        format_minor(month, &cfg.currency),
    )
}

/// Pays for a purchase. Only a fake one exists in tests; nothing real.
pub trait PaymentProvider {
    /// A receipt reference on success.
    fn pay(&self, purchase: &Purchase, minor: i64) -> Result<String, ProviderError>;
}

#[derive(Debug, PartialEq, Eq)]
pub enum ProviderError {
    /// No payment provider is connected: the person completes it.
    NotConfigured,
    Declined(String),
}

/// What runs for real: no provider, so nothing can pay.
pub struct NoProvider;

impl PaymentProvider for NoProvider {
    fn pay(&self, _: &Purchase, _: i64) -> Result<String, ProviderError> {
        Err(ProviderError::NotConfigured)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Paid; the text says what was paid, for the step's result.
    Paid(String),
    /// Asks the person, for this reason.
    Ask(String),
}

/// Decides, and when allowed pays through `provider` and writes the ledger.
/// Anything that does not end in a recorded payment is an [`Outcome::Ask`].
pub fn try_pay(
    state_dir: &Path,
    cfg: Option<&Config>,
    purchase: &Purchase,
    goal: &str,
    provider: &dyn PaymentProvider,
    now: DateTime<Local>,
) -> Outcome {
    let (task, month) = cfg
        .map(|c| totals(state_dir, goal, &c.currency, now))
        .unwrap_or((0, 0));
    if goal.is_empty() && cfg.is_some() {
        return Outcome::Ask("there is no task to count it against".into());
    }
    if let Decision::Ask(why) = decide(cfg, purchase, task, month) {
        return Outcome::Ask(why);
    }
    let minor = purchase.amount.and_then(to_minor).unwrap_or(0);
    match provider.pay(purchase, minor) {
        Ok(receipt) => {
            let cur = purchase.currency.trim().to_ascii_uppercase();
            let merchant = mask_payment_text(&purchase.merchant);
            let why = mask_payment_text(&purchase.why);
            let receipt = mask_payment_text(&receipt);
            let action = format!(
                "Paid {} to {merchant}: {why} (receipt {receipt})",
                format_minor(minor, &cur)
            );
            crate::desktop_tool::append_audit(
                state_dir,
                &serde_json::json!({
                    "ts": now.to_rfc3339(),
                    "verb": "did_without_asking",
                    "tool": LEDGER_TOOL,
                    "action": action,
                    "by": "your ask",
                    "ok": true,
                    "amount_minor": minor,
                    "currency": cur,
                    "merchant": merchant,
                    "why": why,
                    "goal": goal,
                    "receipt": receipt,
                }),
            );
            Outcome::Paid(action)
        }
        Err(ProviderError::NotConfigured) => Outcome::Ask(
            "it is inside your allowance, but no payment provider is connected, so you complete it"
                .into(),
        ),
        Err(ProviderError::Declined(why)) => Outcome::Ask(format!(
            "the payment was declined: {}",
            mask_payment_text(&why)
        )),
    }
}

/// A fake provider for tests: remembers what it was asked to pay.
#[cfg(test)]
pub(crate) struct FakeProvider {
    pub(crate) paid: std::cell::RefCell<Vec<i64>>,
    pub(crate) reference: String,
}

#[cfg(test)]
impl PaymentProvider for FakeProvider {
    fn pay(&self, _: &Purchase, minor: i64) -> Result<String, ProviderError> {
        self.paid.borrow_mut().push(minor);
        Ok(self.reference.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn cfg() -> Config {
        Config {
            currency: "USD".into(),
            task_limit: 2000,
            month_limit: 5000,
        }
    }

    fn buy(amount: Option<f64>) -> Purchase {
        Purchase {
            amount,
            currency: "usd".into(),
            kind: Kind::OneOff,
            merchant: "Acme".into(),
            why: "the thing you asked for".into(),
        }
    }

    fn tmp() -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("friday-spend-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn at(y: i32, m: u32, d: u32) -> DateTime<Local> {
        Local.with_ymd_and_hms(y, m, d, 12, 0, 0).unwrap()
    }

    #[test]
    fn off_by_default_and_with_no_config_everything_asks() {
        assert!(matches!(
            decide(None, &buy(Some(1.0)), 0, 0),
            Decision::Ask(_)
        ));
        let empty = Config::default();
        assert!(matches!(
            decide(Some(&empty), &buy(Some(1.0)), 0, 0),
            Decision::Ask(_)
        ));
    }

    #[test]
    fn the_switch_is_off_until_its_flag_exists_and_panic_revokes_it() {
        let dir = crate::features::config_dir();
        let _ = std::fs::remove_file(dir.join(SWITCH));
        let d = tmp();
        assert!(active_config(&d).is_none(), "off by default");
        std::fs::create_dir_all(&dir).unwrap();
        save_config(&cfg()).unwrap();
        assert!(
            active_config(&d).is_none(),
            "limits alone do not turn it on"
        );
        std::fs::write(dir.join(SWITCH), "").unwrap();
        assert_eq!(active_config(&d), Some(cfg()));
        std::fs::write(d.join("panic"), "").unwrap();
        assert!(active_config(&d).is_none(), "the panic switch wins");
        let _ = std::fs::remove_file(dir.join(SWITCH));
        let _ = std::fs::remove_file(config_path());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_task_limit_boundary_is_inclusive() {
        assert_eq!(
            decide(Some(&cfg()), &buy(Some(20.0)), 0, 0),
            Decision::Allow
        );
        assert!(matches!(
            decide(Some(&cfg()), &buy(Some(20.01)), 0, 0),
            Decision::Ask(_)
        ));
        // Already spent on this task counts.
        assert_eq!(
            decide(Some(&cfg()), &buy(Some(5.0)), 1500, 1500),
            Decision::Allow
        );
        assert!(matches!(
            decide(Some(&cfg()), &buy(Some(5.01)), 1500, 1500),
            Decision::Ask(_)
        ));
    }

    #[test]
    fn the_month_budget_boundary_is_inclusive() {
        assert_eq!(
            decide(Some(&cfg()), &buy(Some(10.0)), 0, 4000),
            Decision::Allow
        );
        let Decision::Ask(why) = decide(Some(&cfg()), &buy(Some(10.01)), 0, 4000) else {
            panic!("over the month budget must ask");
        };
        assert!(why.contains("month"));
    }

    #[test]
    fn bad_amounts_ask() {
        for a in [
            None,
            Some(0.0),
            Some(-5.0),
            Some(f64::NAN),
            Some(f64::INFINITY),
            Some(0.001),
        ] {
            assert!(
                matches!(decide(Some(&cfg()), &buy(a), 0, 0), Decision::Ask(_)),
                "{a:?}"
            );
        }
    }

    #[test]
    fn another_currency_and_no_minor_unit_currencies_ask() {
        let mut p = buy(Some(1.0));
        p.currency = "EUR".into();
        assert!(matches!(decide(Some(&cfg()), &p, 0, 0), Decision::Ask(_)));
        let mut yen = cfg();
        yen.currency = "JPY".into();
        let mut p = buy(Some(1.0));
        p.currency = "JPY".into();
        assert!(matches!(decide(Some(&yen), &p, 0, 0), Decision::Ask(_)));
    }

    #[test]
    fn only_a_one_off_can_be_paid_even_within_the_limit() {
        for kind in [
            Kind::Subscription,
            Kind::Recurring,
            Kind::Signup,
            Kind::FreeTrial,
            Kind::Cancel,
        ] {
            let mut p = buy(Some(1.0));
            p.kind = kind;
            assert!(
                matches!(decide(Some(&cfg()), &p, 0, 0), Decision::Ask(_)),
                "{kind:?}"
            );
        }
    }

    #[test]
    fn minor_units_parse_exactly() {
        assert_eq!(parse_minor("20"), Some(2000));
        assert_eq!(parse_minor("20.5"), Some(2050));
        assert_eq!(parse_minor("0.99"), Some(99));
        assert_eq!(parse_minor(".5"), Some(50));
        for bad in ["", ".", "-1", "1.234", "1e3", "abc", "1,5", "$5"] {
            assert_eq!(parse_minor(bad), None, "{bad}");
        }
        assert_eq!(format_minor(1005, "USD"), "10.05 USD");
    }

    #[test]
    fn totals_come_from_the_ledger_and_roll_over_with_the_local_month() {
        let d = tmp();
        let p = buy(Some(4.0));
        let fake = FakeProvider {
            paid: Default::default(),
            reference: "ref-1".into(),
        };
        let c = cfg();
        // 31 Jan: two spends on two goals; then it is February.
        let jan = at(2031, 1, 31);
        assert!(matches!(
            try_pay(&d, Some(&c), &p, "g1", &fake, jan),
            Outcome::Paid(_)
        ));
        assert!(matches!(
            try_pay(&d, Some(&c), &p, "g2", &fake, jan),
            Outcome::Paid(_)
        ));
        assert_eq!(totals(&d, "g1", "USD", jan), (400, 800));
        let feb = at(2031, 2, 1);
        assert_eq!(
            totals(&d, "g1", "USD", feb),
            (400, 0),
            "a new month starts at 0"
        );
        // Other currency spends are not added.
        assert_eq!(totals(&d, "g1", "EUR", jan), (0, 0));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_paid_spend_goes_to_the_provider_and_the_ledger_only_inside_limits() {
        let d = tmp();
        let fake = FakeProvider {
            paid: Default::default(),
            reference: "ref-9".into(),
        };
        let now = at(2031, 3, 10);
        let c = cfg();
        let Outcome::Paid(text) = try_pay(&d, Some(&c), &buy(Some(12.5)), "g1", &fake, now) else {
            panic!("inside the limits it pays");
        };
        assert!(text.contains("12.50 USD") && text.contains("Acme"));
        assert_eq!(*fake.paid.borrow(), vec![1250]);
        // 12.50 + 8.00 is over the 20.00 task limit: asks and pays nothing.
        assert!(matches!(
            try_pay(&d, Some(&c), &buy(Some(8.0)), "g1", &fake, now),
            Outcome::Ask(_)
        ));
        assert_eq!(fake.paid.borrow().len(), 1);
        // The ledger line carries every field and shows in `friday ledger`.
        let log = std::fs::read_to_string(d.join(crate::action_log::FILE)).unwrap();
        let v: serde_json::Value = serde_json::from_str(log.lines().next().unwrap()).unwrap();
        assert_eq!(v["amount_minor"], 1250);
        assert_eq!(v["currency"], "USD");
        assert_eq!(v["merchant"], "Acme");
        assert_eq!(v["goal"], "g1");
        assert_eq!(v["receipt"], "ref-9");
        assert!(v["why"].as_str().unwrap().contains("asked for"));
        assert!(!v["ts"].as_str().unwrap().is_empty());
        let report = crate::ledger::report_in(&d, 365 * 20, now.timestamp());
        assert!(report.contains("Paid 12.50 USD to Acme"), "{report}");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn with_no_real_provider_a_permitted_purchase_still_asks_and_writes_nothing() {
        let d = tmp();
        let out = try_pay(
            &d,
            Some(&cfg()),
            &buy(Some(1.0)),
            "g1",
            &NoProvider,
            at(2031, 3, 10),
        );
        let Outcome::Ask(why) = out else {
            panic!("nothing can really pay");
        };
        assert!(why.contains("no payment provider"));
        assert!(!d.join(crate::action_log::FILE).exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_card_number_in_a_payment_reference_is_masked_before_the_ledger() {
        let d = tmp();
        // Made-up shapes, assembled here so no real-looking secret is in the source.
        let card_a = ["1111", "2222", "3333", "4444"].join(" ");
        let card_b = ["5555", "6666", "7777", "8888"].join("-");
        let token = format!("sk-{}", "abcdefghijklmnopqrstuvwxyz0123456789");
        let fake = FakeProvider {
            paid: Default::default(),
            reference: format!("order {card_a} ok"),
        };
        let mut p = buy(Some(1.0));
        p.why = format!("card {card_b} and token {token}");
        let out = try_pay(&d, Some(&cfg()), &p, "g1", &fake, at(2031, 3, 10));
        assert!(matches!(out, Outcome::Paid(_)));
        let log = std::fs::read_to_string(d.join(crate::action_log::FILE)).unwrap();
        for secret in ["1111 2222", "5555-6666", "abcdefghijklmnopqrstuvwxyz"] {
            assert!(!log.contains(secret), "{secret} reached the ledger: {log}");
        }
        assert!(log.contains("[card masked]"));
        assert_eq!(
            mask_payment_text("order 12345 total 4.99"),
            "order 12345 total 4.99"
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_stripe_command_is_read_as_a_purchase_and_a_plan_is_not_a_one_off() {
        let p = purchase_from_command("stripe pay --amount 4.99 --currency usd --merchant Acme")
            .unwrap();
        assert_eq!(p.amount, Some(4.99));
        assert_eq!(p.currency, "usd");
        assert_eq!(p.kind, Kind::OneOff);
        assert_eq!(p.merchant, "Acme");
        let sub =
            purchase_from_command("stripe charge --amount 4.99 --plan pro --currency usd").unwrap();
        assert_eq!(sub.kind, Kind::Subscription);
        let unknown = purchase_from_command("stripe pay --currency usd").unwrap();
        assert_eq!(unknown.amount, None);
        assert!(purchase_from_command("ls -la").is_none());
    }
}
