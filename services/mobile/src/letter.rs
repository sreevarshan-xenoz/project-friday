//! Reading a letter, bill or notice on this computer: who it is from, the
//! amount, the due date. Pure functions over the document's text; nothing
//! here sends anything anywhere. `friday letter <file>` uses them, and the
//! deadlines it was asked to remember feed the morning brief.

use chrono::{Duration, NaiveDate};
use fancy_regex::Regex;
use std::path::Path;

/// A date found in the text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub date: NaiveDate,
    /// Byte offset in the text.
    pub pos: usize,
    /// Written like 03/04/2026, which could be read either way round.
    pub ambiguous: bool,
}

/// An amount found in the text, as written.
#[derive(Debug, Clone, PartialEq)]
pub struct Amount {
    pub text: String,
    pub value: f64,
    pub pos: usize,
}

/// The deadline a letter names.
#[derive(Debug, Clone, PartialEq)]
pub struct Due {
    pub date: NaiveDate,
    pub amount: Option<String>,
    /// The words around the date, as the letter says them.
    pub phrase: String,
    /// False when two different dates both look like the deadline.
    pub sure: bool,
    pub ambiguous: bool,
}

const MONTHS: &str = "jan|feb|mar|apr|may|jun|jul|aug|sep|oct|nov|dec";

fn month_no(s: &str) -> Option<u32> {
    let m = s.get(..3)?.to_lowercase();
    MONTHS.split('|').position(|x| x == m).map(|i| i as u32 + 1)
}

fn num(c: &fancy_regex::Captures, i: usize) -> Option<u32> {
    c.get(i)?.as_str().parse().ok()
}

/// Every date in the text, in the order written: 12 Dec 2026, December 12,
/// 2026, 2026-12-12 and 12/12/2026 (day first).
pub fn find_dates(text: &str) -> Vec<Found> {
    let mut out = Vec::new();
    let mon = format!("(?:{MONTHS})[a-z]*");
    let day_first = format!(r"(?i)\b(\d{{1,2}})(?:st|nd|rd|th)?\s+({mon})\.?,?\s+(\d{{4}})\b");
    let month_first = format!(r"(?i)\b({mon})\.?\s+(\d{{1,2}})(?:st|nd|rd|th)?,?\s+(\d{{4}})\b");
    let rules: [(&str, u8); 4] = [
        (&day_first, 0),
        (&month_first, 1),
        (r"\b(\d{4})-(\d{2})-(\d{2})\b", 2),
        (r"\b(\d{1,2})[/.](\d{1,2})[/.](\d{4})\b", 3),
    ];
    for (re, kind) in rules {
        let Ok(re) = Regex::new(re) else { continue };
        for c in re.captures_iter(text).flatten() {
            let (y, m, d, ambiguous) = match kind {
                0 => (num(&c, 3), month_no(&c[2]), num(&c, 1), false),
                1 => (num(&c, 3), month_no(&c[1]), num(&c, 2), false),
                2 => (num(&c, 1), num(&c, 2), num(&c, 3), false),
                _ => {
                    let (d, m) = (num(&c, 1), num(&c, 2));
                    (num(&c, 3), m, d, d <= Some(12) && m <= Some(12) && d != m)
                }
            };
            if let (Some(y), Some(m), Some(d)) = (y, m, d) {
                if let Some(date) = NaiveDate::from_ymd_opt(y as i32, m, d) {
                    let pos = c.get(0).map_or(0, |g| g.start());
                    out.push(Found {
                        date,
                        pos,
                        ambiguous,
                    });
                }
            }
        }
    }
    out.sort_by_key(|f| f.pos);
    out
}

/// Every amount with a currency symbol or code (12.50 USD, $1,200.00, Rs. 450).
pub fn find_amounts(text: &str) -> Vec<Amount> {
    let sym = r"(?:[£$€₹]|rs\.?|inr|usd|eur|gbp)";
    let n = r"\d[\d,]*(?:\.\d{1,2})?";
    let mut out = Vec::new();
    for re in [
        format!(r"(?i)({sym})\s?({n})"),
        format!(r"(?i)({n})\s?({sym})\b"),
    ] {
        let Ok(re) = Regex::new(&re) else { continue };
        for c in re.captures_iter(text).flatten() {
            let digits = if c[1].starts_with(|ch: char| ch.is_ascii_digit()) {
                &c[1]
            } else {
                &c[2]
            };
            if let Ok(value) = digits.replace(',', "").parse::<f64>() {
                let g = c.get(0).unwrap();
                out.push(Amount {
                    text: g.as_str().trim().to_string(),
                    value,
                    pos: g.start(),
                });
            }
        }
    }
    out.sort_by_key(|a| a.pos);
    out
}

const AMOUNT_WORDS: &[&str] = &[
    "total",
    "amount due",
    "balance",
    "pay ",
    "payable",
    "please pay",
    "outstanding",
    "owe",
];
const DUE_WORDS: &[&str] = &[
    "due by",
    "due on",
    "due date",
    "due before",
    "pay by",
    "pay before",
    "pay on",
    "payable by",
    "payment due",
    "deadline",
    "no later than",
    "on or before",
    "paid by",
    "received by",
    "respond by",
    "reply by",
    "return by",
    "due:",
];

/// The text just before `pos`, at most `n` bytes, on a character boundary.
fn before(text: &str, pos: usize, n: usize) -> &str {
    let mut start = pos.saturating_sub(n);
    while !text.is_char_boundary(start) {
        start += 1;
    }
    &text[start..pos]
}

/// The amount to pay: the largest one written near total, amount due, pay.
fn amount_to_pay(text: &str) -> Option<String> {
    find_amounts(text)
        .into_iter()
        .filter(|a| {
            let near = before(text, a.pos, 40).to_lowercase();
            AMOUNT_WORDS.iter().any(|w| near.contains(w))
        })
        .max_by(|a, b| a.value.total_cmp(&b.value))
        .map(|a| a.text)
}

/// The date of the letter itself: one after "date:" or the first date near
/// the top.
fn letter_date(text: &str) -> Option<NaiveDate> {
    find_dates(text)
        .into_iter()
        .find(|f| f.pos < 600)
        .map(|f| f.date)
}

/// "within 14 days of the date of this letter".
fn relative_due(text: &str) -> Option<(NaiveDate, String)> {
    let re = Regex::new(
        r"(?i)within (\d{1,3}) (?:calendar )?days? (?:of|from|after) (?:the date of (?:this|the) (?:letter|notice|invoice)|this (?:letter|notice)|the date (?:above|of issue)|the invoice date|the letter date)",
    )
    .ok()?;
    let c = re.captures(text).ok()??;
    let days: i64 = c[1].parse().ok()?;
    Some((letter_date(text)? + Duration::days(days), c[0].to_string()))
}

/// The deadline: the date nearest after a due phrase ("due by", "pay
/// before"), else "within N days of this letter" counted from its date.
pub fn find_due(text: &str) -> Option<Due> {
    let amount = amount_to_pay(text);
    let mut best: Option<(usize, Found, String)> = None;
    let mut others = false;
    for f in find_dates(text) {
        let near = before(text, f.pos, 30).to_lowercase();
        let hit = DUE_WORDS
            .iter()
            .filter_map(|w| near.rfind(w).map(|i| (near.len() - i - w.len(), *w)))
            .min();
        let Some((gap, word)) = hit else { continue };
        match &best {
            None => best = Some((gap, f, word.to_string())),
            Some((_, b, _)) if b.date == f.date => {}
            Some((g, _, _)) => {
                others = true;
                if gap < *g {
                    best = Some((gap, f, word.to_string()));
                }
            }
        }
    }
    if let Some((_, f, word)) = best {
        return Some(Due {
            date: f.date,
            amount,
            phrase: format!("{word} {}", f.date.format("%-d %b %Y")),
            sure: !others,
            ambiguous: f.ambiguous,
        });
    }
    relative_due(text).map(|(date, phrase)| Due {
        date,
        amount,
        phrase,
        sure: true,
        ambiguous: false,
    })
}

/// Who it is from: a "From:" line, else the first line.
pub fn from_line(text: &str) -> String {
    let lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    let line = lines
        .clone()
        .find_map(|l| {
            let low = l.to_lowercase();
            low.starts_with("from:").then(|| l[5..].trim().to_string())
        })
        .or_else(|| lines.clone().next().map(str::to_string))
        .unwrap_or_default();
    line.chars().take(80).collect()
}

/// The findings in plain words.
pub fn summary(due: Option<&Due>, from: &str) -> String {
    let from = if from.is_empty() { "unknown" } else { from };
    let Some(d) = due else {
        return format!("From: {from}\nI found no due date in it.");
    };
    let mut s = format!("From: {from}\n");
    if let Some(a) = &d.amount {
        s += &format!("Amount: {a}\n");
    }
    s += &format!("Due: {}\n", d.date.format("%A %-d %B %Y"));
    if !d.sure {
        s += "I am not sure: another date also looks like a deadline. Check the letter.\n";
    }
    if d.ambiguous {
        s += "It was written as numbers, and I read the day first.\n";
    }
    s += &format!(
        "Next: {}",
        match &d.amount {
            Some(a) => format!("pay {a} by {}.", d.date.format("%-d %B")),
            None => format!("deal with it by {}.", d.date.format("%-d %B")),
        }
    );
    s
}

/// The document's text: plain text as it is, a PDF through `pdftotext` or
/// anydoc, other documents through anydoc. None when there is no text (a
/// scanned page).
pub fn read_text(path: &Path) -> Option<String> {
    let ext = path.extension()?.to_str()?.to_lowercase();
    let text = match ext.as_str() {
        "txt" | "md" | "text" => std::fs::read_to_string(path).ok()?,
        "pdf" => std::process::Command::new("pdftotext")
            .arg("-layout")
            .arg(path)
            .arg("-")
            .output()
            .ok()
            .filter(|o| o.status.success())
            .and_then(|o| String::from_utf8(o.stdout).ok())
            .filter(|t| !t.trim().is_empty())
            .or_else(|| crate::local_docs::doc_text(path, 200_000))?,
        _ => crate::local_docs::doc_text(path, 200_000)?,
    };
    (!text.trim().is_empty()).then_some(text)
}

// Deadlines the person asked to be reminded of: one line a deadline,
// `date<TAB>label`, in `deadlines.tsv` beside the other state.

fn file(dir: &Path) -> std::path::PathBuf {
    dir.join("deadlines.tsv")
}

/// Keeps a deadline (`label` has tabs and newlines taken out).
pub fn add(dir: &Path, date: NaiveDate, label: &str) -> std::io::Result<()> {
    use std::io::Write;
    std::fs::create_dir_all(dir)?;
    let label: String = label
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(80)
        .collect();
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(file(dir))?;
    writeln!(f, "{date}\t{label}")
}

/// The kept deadlines that are not in the past, soonest first.
pub fn list(dir: &Path, today: NaiveDate) -> Vec<(NaiveDate, String)> {
    let mut v: Vec<(NaiveDate, String)> = std::fs::read_to_string(file(dir))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| {
            let (d, label) = l.split_once('\t')?;
            Some((NaiveDate::parse_from_str(d, "%Y-%m-%d").ok()?, label.into()))
        })
        .filter(|(d, _)| *d >= today)
        .collect();
    v.sort();
    v
}

fn when(days: i64) -> String {
    match days {
        0 => "today".into(),
        1 => "tomorrow".into(),
        n => format!("in {n} days"),
    }
}

/// `friday deadlines`, in words.
pub fn list_text(dir: &Path, today: NaiveDate) -> String {
    let v = list(dir, today);
    if v.is_empty() {
        return "No letter deadlines kept (friday letter <file> --remind keeps one).".into();
    }
    v.iter()
        .map(|(d, l)| format!("{d}  {}  {l}", when((*d - today).num_days())))
        .collect::<Vec<_>>()
        .join("\n")
}

/// A line for the brief when a kept deadline is within three days.
pub fn brief_line(dir: &Path, today: NaiveDate) -> Option<String> {
    let (d, label) = list(dir, today)
        .into_iter()
        .find(|(d, _)| (*d - today).num_days() <= 3)?;
    Some(format!(
        "A letter deadline is {}: {label} ({}).",
        when((d - today).num_days()),
        d.format("%-d %b")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    const BILL: &str = "From: Example Power Ltd, billing@example.com\n\
Date: 1 December 2026\n\nDear customer,\nYour account 0042 has a balance.\n\
Total amount due: $1,240.50\nPlease pay by 15 December 2026 to avoid a late fee.\n\
Questions: call 192.0.2.7\n";

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn dates_in_the_common_forms() {
        let t = "On 12 Dec 2026, December 13, 2026, 2026-12-14 and 15/12/2026.";
        let v: Vec<_> = find_dates(t).iter().map(|f| f.date).collect();
        assert_eq!(
            v,
            [
                d(2026, 12, 12),
                d(2026, 12, 13),
                d(2026, 12, 14),
                d(2026, 12, 15)
            ]
        );
    }

    #[test]
    fn numbers_both_ways_round_are_noted() {
        let f = &find_dates("by 03/04/2026")[0];
        assert!(f.ambiguous);
        assert_eq!(f.date, d(2026, 4, 3));
        assert!(!find_dates("by 25/04/2026")[0].ambiguous);
        assert!(find_dates("by 31/02/2026").is_empty());
    }

    #[test]
    fn amounts_with_symbols_and_codes() {
        let v = find_amounts("pay $1,240.50 or 99.00 EUR or Rs. 450");
        let t: Vec<_> = v.iter().map(|a| a.value).collect();
        assert_eq!(t, [1240.5, 99.0, 450.0]);
    }

    #[test]
    fn a_bill_gives_its_deadline_and_amount() {
        let due = find_due(BILL).unwrap();
        assert_eq!(due.date, d(2026, 12, 15));
        assert_eq!(due.amount.as_deref(), Some("$1,240.50"));
        assert!(due.sure);
        let s = summary(Some(&due), &from_line(BILL));
        assert!(s.contains("Example Power Ltd"));
        assert!(s.contains("Next: pay $1,240.50 by 15 December."));
    }

    #[test]
    fn the_letter_date_is_not_the_deadline() {
        let due = find_due("Date: 1 December 2026\nPayment due 20 December 2026").unwrap();
        assert_eq!(due.date, d(2026, 12, 20));
    }

    #[test]
    fn two_competing_dates_say_so() {
        let t = "Pay by 10 December 2026. The offer is due on 20 December 2026 at the latest.";
        let due = find_due(t).unwrap();
        assert!(!due.sure);
        assert!(summary(Some(&due), "x").contains("I am not sure"));
    }

    #[test]
    fn within_days_counts_from_the_letter_date() {
        let t = "Date: 2026-12-01\nPlease pay within 14 days of the date of this letter.";
        assert_eq!(find_due(t).unwrap().date, d(2026, 12, 15));
    }

    #[test]
    fn no_deadline_is_said_plainly() {
        assert!(find_due("Thank you for your order.").is_none());
        assert!(summary(None, "Shop").contains("no due date"));
    }

    #[test]
    fn deadlines_are_kept_listed_and_put_in_the_brief() {
        let dir = std::env::temp_dir().join(format!("friday-letter-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let today = d(2026, 12, 10);
        assert!(brief_line(&dir, today).is_none());
        add(&dir, d(2026, 12, 12), "Example Power\tbill").unwrap();
        add(&dir, d(2026, 12, 30), "Rent").unwrap();
        add(&dir, d(2026, 12, 1), "Old").unwrap();
        let v = list(&dir, today);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].1, "Example Power bill");
        assert!(brief_line(&dir, today).unwrap().contains("in 2 days"));
        assert!(brief_line(&dir, d(2026, 11, 1)).is_none());
        assert!(list_text(&dir, today).contains("Rent"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
