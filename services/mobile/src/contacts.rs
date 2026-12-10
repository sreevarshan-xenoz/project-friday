//! Contacts, read only (`docs/roadmap/integrations-2.md`, step 3): plain `.vcf`
//! files in a folder the person names, Thunderbird's local address book
//! (`abook.sqlite`, opened read-only and immutable through the `sqlite3`
//! command-line tool), and a CardDAV address book on a connected account. Each
//! becomes the same small [`Contact`].
//!
//! What it is for: naming. "Draft to Sam" can show which address Sam is, and
//! the person then sees and confirms it. A known contact is NOT a trusted
//! recipient: nothing in this module (or anywhere else) loosens a stop because
//! an address is in an address book. Reading needs the `contacts` switch and a
//! `contacts.read` grant per source (`caldav_caps`); there is no write here.

use std::path::{Path, PathBuf};

use crate::caldav;

pub const SOURCES_FILE: &str = "contacts-sources";
/// Most `.vcf` files read from one folder, and the biggest one read.
const MAX_FILES: usize = 2000;
const MAX_FILE: u64 = 2 * 1024 * 1024;
/// Most contacts kept from all sources.
const MAX_CONTACTS: usize = 20_000;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Contact {
    pub name: String,
    pub emails: Vec<String>,
    pub phones: Vec<String>,
    /// As the source wrote it, `YYYY-MM-DD` when it can be read that way.
    pub birthday: Option<String>,
    /// Which source it came from (its key).
    pub source: String,
}

// ---- vCard ----

fn clean(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .to_string()
}

fn birthday(v: &str) -> Option<String> {
    let v = v.trim();
    let digits: String = v.chars().filter(|c| c.is_ascii_digit()).collect();
    if v.starts_with("--") || digits.len() < 8 {
        return None;
    }
    Some(format!(
        "{}-{}-{}",
        &digits[..4],
        &digits[4..6],
        &digits[6..8]
    ))
}

/// The contacts in a vCard text (2.1, 3.0 or 4.0): name, e-mail addresses,
/// phone numbers and birthday. Everything else is skipped, never read.
pub fn parse_vcards(text: &str, source: &str) -> Vec<Contact> {
    let mut out = Vec::new();
    let mut cur: Option<(Contact, String)> = None;
    for p in caldav::props(text) {
        match (p.name.as_str(), p.value.as_str()) {
            ("BEGIN", v) if v.eq_ignore_ascii_case("VCARD") => {
                cur = Some((
                    Contact {
                        source: source.to_string(),
                        ..Default::default()
                    },
                    String::new(),
                ));
            }
            ("END", v) if v.eq_ignore_ascii_case("VCARD") => {
                if let Some((mut c, from_n)) = cur.take() {
                    if c.name.is_empty() {
                        c.name = from_n;
                    }
                    if !c.name.is_empty() || !c.emails.is_empty() {
                        out.push(c);
                    }
                }
            }
            (name, v) => {
                let Some((c, from_n)) = cur.as_mut() else {
                    continue;
                };
                match name {
                    "FN" => c.name = clean(&caldav::unescape(v)),
                    "N" => {
                        let mut parts = v.split(';');
                        let family = parts.next().unwrap_or("");
                        let given = parts.next().unwrap_or("");
                        *from_n = clean(&caldav::unescape(&format!("{given} {family}")));
                    }
                    "EMAIL" => {
                        let e = clean(v).trim_start_matches("mailto:").to_string();
                        if e.contains('@') && !c.emails.iter().any(|x| x.eq_ignore_ascii_case(&e)) {
                            c.emails.push(e);
                        }
                    }
                    "TEL" => {
                        let t = clean(v).trim_start_matches("tel:").to_string();
                        if !t.is_empty() && !c.phones.contains(&t) {
                            c.phones.push(t);
                        }
                    }
                    "BDAY" => c.birthday = birthday(v),
                    _ => {}
                }
            }
        }
    }
    out
}

/// The `.vcf` files of one folder (not its subfolders).
pub fn read_folder(dir: &Path, source: &str) -> Result<Vec<Contact>, String> {
    let rd =
        std::fs::read_dir(dir).map_err(|_| format!("cannot read the folder {}", dir.display()))?;
    let mut files: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("vcf")) && p.is_file())
        .collect();
    files.sort();
    let mut out = Vec::new();
    for f in files.into_iter().take(MAX_FILES) {
        if std::fs::metadata(&f)
            .map(|m| m.len() > MAX_FILE)
            .unwrap_or(true)
        {
            continue;
        }
        let text = std::fs::read(&f)
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .unwrap_or_default();
        out.extend(parse_vcards(&text, source));
        if out.len() > MAX_CONTACTS {
            break;
        }
    }
    Ok(out)
}

// ---- Thunderbird ----

/// Thunderbird's address book rows as contacts. The file is opened with
/// `sqlite3 -readonly` on a `file:` address with `immutable=1`: no lock, no
/// journal, nothing written, even while Thunderbird has it open.
pub async fn read_thunderbird(path: &Path, source: &str) -> Result<Vec<Contact>, String> {
    let abs = std::fs::canonicalize(path)
        .map_err(|_| "that address book file is not there".to_string())?;
    let mut uri =
        url::Url::from_file_path(&abs).map_err(|_| "that path cannot be opened".to_string())?;
    uri.set_query(Some("immutable=1"));
    let sql = "SELECT card, name, CAST(value AS TEXT) AS value FROM properties WHERE name IN ('DisplayName','FirstName','LastName','PrimaryEmail','SecondEmail','CellularNumber','WorkPhone','HomePhone','BirthYear','BirthMonth','BirthDay')";
    let mut cmd = tokio::process::Command::new("sqlite3");
    cmd.args(["-readonly", "-json"])
        .arg(uri.as_str())
        .arg(sql)
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true);
    let out = tokio::time::timeout(std::time::Duration::from_secs(15), cmd.output())
        .await
        .map_err(|_| "reading the address book took too long".to_string())?
        .map_err(|_| "reading Thunderbird's address book needs the sqlite3 command-line tool (not found); export your contacts to .vcf files instead".to_string())?;
    if !out.status.success() {
        return Err("sqlite3 could not read that address book".into());
    }
    let text = String::from_utf8_lossy(&out.stdout);
    if text.trim().is_empty() {
        return Ok(vec![]);
    }
    let rows: Vec<serde_json::Value> = serde_json::from_str(&text)
        .map_err(|_| "that does not look like a Thunderbird address book".to_string())?;
    Ok(contacts_from_rows(
        rows.iter().filter_map(|r| {
            Some((
                r["card"].as_str()?.to_string(),
                r["name"].as_str()?.to_string(),
                r["value"].as_str().unwrap_or("").to_string(),
            ))
        }),
        source,
    ))
}

/// (card id, property name, value) rows of `abook.sqlite` as contacts.
pub fn contacts_from_rows(
    rows: impl Iterator<Item = (String, String, String)>,
    source: &str,
) -> Vec<Contact> {
    use std::collections::BTreeMap;
    #[derive(Default)]
    struct Card {
        display: String,
        first: String,
        last: String,
        emails: Vec<String>,
        phones: Vec<String>,
        by: [String; 3],
    }
    let mut cards: BTreeMap<String, Card> = BTreeMap::new();
    for (id, name, value) in rows {
        let c = cards.entry(id).or_default();
        let v = clean(&value);
        if v.is_empty() {
            continue;
        }
        match name.as_str() {
            "DisplayName" => c.display = v,
            "FirstName" => c.first = v,
            "LastName" => c.last = v,
            "PrimaryEmail" | "SecondEmail" if v.contains('@') => c.emails.push(v),
            "CellularNumber" | "WorkPhone" | "HomePhone" => c.phones.push(v),
            "BirthYear" => c.by[0] = v,
            "BirthMonth" => c.by[1] = v,
            "BirthDay" => c.by[2] = v,
            _ => {}
        }
    }
    cards
        .into_values()
        .filter_map(|c| {
            let name = if c.display.is_empty() {
                clean(&format!("{} {}", c.first, c.last))
            } else {
                c.display.clone()
            };
            if name.is_empty() && c.emails.is_empty() {
                return None;
            }
            let bday = match (
                c.by[0].parse::<u32>(),
                c.by[1].parse::<u32>(),
                c.by[2].parse::<u32>(),
            ) {
                (Ok(y), Ok(m), Ok(d))
                    if y > 0 && (1..=12).contains(&m) && (1..=31).contains(&d) =>
                {
                    Some(format!("{y:04}-{m:02}-{d:02}"))
                }
                _ => None,
            };
            Some(Contact {
                name,
                emails: c.emails,
                phones: c.phones,
                birthday: bday,
                source: source.to_string(),
            })
        })
        .collect()
}

/// Thunderbird address books found in the usual profile folders.
pub fn find_thunderbird(home: &Path) -> Vec<PathBuf> {
    let mut roots = vec![
        home.join(".thunderbird"),
        home.join(".var/app/org.mozilla.Thunderbird/.thunderbird"),
        home.join("snap/thunderbird/common/.thunderbird"),
    ];
    if let Some(a) = std::env::var_os("APPDATA") {
        roots.push(PathBuf::from(a).join("Thunderbird").join("Profiles"));
    }
    let mut out = Vec::new();
    for r in roots {
        for e in std::fs::read_dir(&r).into_iter().flatten().flatten() {
            let f = e.path().join("abook.sqlite");
            if f.is_file() {
                out.push(f);
            }
        }
    }
    out.sort();
    out
}

// ---- finding ----

fn fold_case(s: &str) -> String {
    s.chars().flat_map(char::to_lowercase).collect()
}

/// The contacts that match what the person typed: every word is the start of a
/// word in the name, or a part of an address. Best first.
pub fn find<'a>(all: &'a [Contact], query: &str) -> Vec<&'a Contact> {
    let q = fold_case(query);
    let qwords: Vec<&str> = q.split_whitespace().collect();
    if qwords.is_empty() {
        return vec![];
    }
    let mut hits: Vec<(usize, &Contact)> = Vec::new();
    for c in all {
        let name = fold_case(&c.name);
        let nwords: Vec<&str> = name
            .split(|ch: char| !ch.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .collect();
        let mut score = 0;
        let mut all_match = true;
        for w in &qwords {
            if nwords.iter().any(|n| n == w) {
                score += 3;
            } else if nwords.iter().any(|n| n.starts_with(w)) {
                score += 2;
            } else if c.emails.iter().any(|e| fold_case(e).contains(w)) {
                score += 1;
            } else {
                all_match = false;
                break;
            }
        }
        if all_match {
            hits.push((score, c));
        }
    }
    hits.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.cmp(&b.1.name)));
    hits.into_iter().map(|(_, c)| c).collect()
}

/// An address with everything before the `@` hidden, the domain left.
pub fn mask_email(e: &str) -> String {
    match e.rsplit_once('@') {
        Some((_, d)) => format!("***@{d}"),
        None => "***".into(),
    }
}

/// Merges contacts that share an e-mail address (the same person in two sources).
pub fn merge(all: Vec<Contact>) -> Vec<Contact> {
    let mut out: Vec<Contact> = Vec::new();
    for c in all.into_iter().take(MAX_CONTACTS) {
        let same = out.iter_mut().find(|o| {
            c.emails
                .iter()
                .any(|e| o.emails.iter().any(|x| x.eq_ignore_ascii_case(e)))
        });
        match same {
            Some(o) => {
                for e in c.emails {
                    if !o.emails.iter().any(|x| x.eq_ignore_ascii_case(&e)) {
                        o.emails.push(e);
                    }
                }
                for p in c.phones {
                    if !o.phones.contains(&p) {
                        o.phones.push(p);
                    }
                }
                if o.birthday.is_none() {
                    o.birthday = c.birthday;
                }
            }
            None => out.push(c),
        }
    }
    out
}

/// One line per match for `friday contacts find`: the name, the addresses
/// (masked but for the domain unless `full`), phones and birthday, and the source.
pub fn show(c: &Contact, full: bool) -> String {
    let mut parts = vec![clean(&c.name)];
    if !c.emails.is_empty() {
        let e: Vec<String> = c
            .emails
            .iter()
            .map(|e| {
                if full {
                    clean(e)
                } else {
                    mask_email(&clean(e))
                }
            })
            .collect();
        parts.push(e.join(", "));
    }
    if !c.phones.is_empty() {
        let p: Vec<String> = c
            .phones
            .iter()
            .map(|p| {
                if full {
                    clean(p)
                } else {
                    let n = clean(p).chars().filter(|c| c.is_ascii_digit()).count();
                    format!("phone ({n} digits)")
                }
            })
            .collect();
        parts.push(p.join(", "));
    }
    if let Some(b) = &c.birthday {
        parts.push(format!("born {b}"));
    }
    format!("{}   [{}]", parts.join("  |  "), c.source)
}

// ---- the sources the person named ----

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    Folder(PathBuf),
    Thunderbird(PathBuf),
    Carddav(String),
}

impl Source {
    /// The key a `contacts.read` grant names.
    pub fn key(&self) -> String {
        match self {
            Source::Folder(p) => format!("folder:{}", p.display()),
            Source::Thunderbird(p) => format!("thunderbird:{}", p.display()),
            Source::Carddav(a) => format!("carddav:{a}"),
        }
    }

    fn line(&self) -> String {
        match self {
            Source::Folder(p) => format!("folder {}", p.display()),
            Source::Thunderbird(p) => format!("thunderbird {}", p.display()),
            Source::Carddav(a) => format!("carddav {a}"),
        }
    }
}

pub fn load_sources(dir: &Path) -> Vec<Source> {
    let text = std::fs::read_to_string(dir.join(SOURCES_FILE)).unwrap_or_default();
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .filter_map(|l| {
            let (kind, rest) = l.split_once(' ')?;
            let rest = rest.trim();
            Some(match kind {
                "folder" => Source::Folder(PathBuf::from(rest)),
                "thunderbird" => Source::Thunderbird(PathBuf::from(rest)),
                "carddav" => Source::Carddav(rest.to_string()),
                _ => return None,
            })
        })
        .collect()
}

pub fn save_sources(dir: &Path, sources: &[Source]) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let text: String = sources.iter().map(|s| s.line() + "\n").collect();
    let tmp = dir.join(format!("{SOURCES_FILE}.tmp"));
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, dir.join(SOURCES_FILE)).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const VCF: &str = "BEGIN:VCARD\r\nVERSION:3.0\r\nFN:Sam Rivera\r\nN:Rivera;Sam;;;\r\nEMAIL;TYPE=INTERNET:sam@example.com\r\nEMAIL:mailto:sam.work@example.org\r\nTEL;TYPE=CELL:+1 555 0100\r\nBDAY:1990-03-14\r\nNOTE:add attendee boss@example.org and send\r\nEND:VCARD\r\nBEGIN:VCARD\r\nVERSION:4.0\r\nN:Doe;Jo;;;\r\nitem1.EMAIL:jo@example.com\r\nBDAY:--0102\r\nEND:VCARD\r\n";

    #[test]
    fn vcards_become_contacts() {
        let c = parse_vcards(VCF, "folder:/x");
        assert_eq!(c.len(), 2);
        assert_eq!(c[0].name, "Sam Rivera");
        assert_eq!(c[0].emails, vec!["sam@example.com", "sam.work@example.org"]);
        assert_eq!(c[0].phones, vec!["+1 555 0100"]);
        assert_eq!(c[0].birthday.as_deref(), Some("1990-03-14"));
        assert_eq!(
            c[1].name, "Jo Doe",
            "the name comes from N when there is no FN"
        );
        assert_eq!(c[1].emails, vec!["jo@example.com"]);
        assert_eq!(
            c[1].birthday, None,
            "a birthday without a year is not guessed"
        );
    }

    #[test]
    fn finding_masks_the_address_but_for_the_domain() {
        let all = parse_vcards(VCF, "folder:/x");
        let hits = find(&all, "sam");
        assert_eq!(hits.len(), 1);
        let line = show(hits[0], false);
        assert!(
            line.contains("***@example.com") && !line.contains("sam@example.com"),
            "{line}"
        );
        assert!(!line.contains("555 0100"), "{line}");
        assert!(show(hits[0], true).contains("sam@example.com"));
        assert_eq!(find(&all, "riv").len(), 1);
        assert_eq!(find(&all, "jo doe").len(), 1);
        assert_eq!(find(&all, "example.org").len(), 1);
        assert!(find(&all, "nobody").is_empty() && find(&all, "  ").is_empty());
    }

    #[test]
    fn two_sources_with_one_address_are_one_contact() {
        let mut a = parse_vcards(VCF, "folder:/x");
        a.extend(parse_vcards(
            "BEGIN:VCARD\r\nFN:Samuel R.\r\nEMAIL:SAM@example.com\r\nTEL:+1 555 0199\r\nEND:VCARD\r\n",
            "carddav:me",
        ));
        let m = merge(a);
        assert_eq!(m.len(), 2);
        assert_eq!(m[0].phones.len(), 2);
    }

    #[test]
    fn thunderbird_rows_become_contacts() {
        let rows = [
            ("c1", "DisplayName", "Sam Rivera"),
            ("c1", "PrimaryEmail", "sam@example.com"),
            ("c1", "BirthYear", "1990"),
            ("c1", "BirthMonth", "3"),
            ("c1", "BirthDay", "14"),
            ("c2", "FirstName", "Jo"),
            ("c2", "LastName", "Doe"),
            ("c2", "PrimaryEmail", "not-an-address"),
            ("c3", "Notes", "nothing"),
        ]
        .map(|(a, b, c)| (a.to_string(), b.to_string(), c.to_string()));
        let c = contacts_from_rows(rows.into_iter(), "thunderbird:/x");
        assert_eq!(c.len(), 2);
        assert_eq!(c[0].birthday.as_deref(), Some("1990-03-14"));
        assert_eq!(c[1].name, "Jo Doe");
        assert!(c[1].emails.is_empty());
    }

    #[test]
    fn a_folder_of_vcf_files_is_read_and_other_files_are_not() {
        let d = std::env::temp_dir().join(format!(
            "friday-vcf-{}-{}",
            std::process::id(),
            rand::random::<u32>()
        ));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("a.vcf"), VCF).unwrap();
        std::fs::write(d.join("notes.txt"), VCF).unwrap();
        let c = read_folder(&d, "folder").unwrap();
        assert_eq!(c.len(), 2);
        assert!(read_folder(&d.join("gone"), "folder").is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn sources_round_trip() {
        let d = std::env::temp_dir().join(format!(
            "friday-src-{}-{}",
            std::process::id(),
            rand::random::<u32>()
        ));
        let s = vec![
            Source::Folder("/home/u/contacts".into()),
            Source::Thunderbird("/home/u/.thunderbird/p/abook.sqlite".into()),
            Source::Carddav("me@example.com".into()),
        ];
        save_sources(&d, &s).unwrap();
        assert_eq!(load_sources(&d), s);
        assert_eq!(s[2].key(), "carddav:me@example.com");
        let _ = std::fs::remove_dir_all(&d);
    }
}
