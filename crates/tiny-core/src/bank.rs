//! Bank transactions, as two apps keep them (ADR 63, ADR 98):
//! tiny-orders the incoming ones, tiny-books the outgoing ones. Both must
//! agree on when two of them are the same one, or importing a statement
//! twice would add something.

use std::collections::{HashMap, HashSet};

use sha2::{Digest, Sha256};

/// A transaction as a statement has it.
#[derive(Debug, Clone)]
pub struct Booked<'a> {
    /// `YYYY-MM-DD`.
    pub booked_on: String,
    /// Negative: money went out.
    pub amount_cents: i64,
    pub currency: &'a str,
    /// The other side.
    pub name: &'a str,
    pub purpose: &'a str,
    /// The bank's own reference.
    pub reference: &'a str,
}

/// One that is in the database.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Stored {
    pub fingerprint: String,
    pub seq: i64,
    pub account: String,
    pub booked_on: String,
    pub amount_cents: i64,
    pub currency: String,
    pub name: String,
    pub purpose: String,
}

/// Whether an entry of a statement is in the database.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Presence {
    New,
    Known,
    /// A stored transaction that this file doesn't have has the same
    /// account, day and amount: probably this one, worded differently
    /// (CAMT and CSV of the same days, or other columns chosen).
    Similar,
}

/// What an entry is stored as.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mark {
    pub fingerprint: String,
    /// The n-th that looks like this in the file is the n-th stored one.
    pub seq: i64,
    pub presence: Presence,
}

/// Without whitespace, in capitals: IBANs, and the fingerprint's text.
pub fn compact(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).flat_map(char::to_uppercase).collect()
}

/// Changing this makes every stored transaction look new.
fn fingerprint(account: &str, e: &Booked<'_>) -> String {
    let mut hash = Sha256::new();
    let cents = e.amount_cents.to_string();
    for part in [account, &e.booked_on, &cents, e.currency, &compact(e.name), &compact(e.purpose), e.reference] {
        hash.update(part.as_bytes());
        hash.update([0]);
    }
    hash.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// Names from two exports can be the same party: one is missing (or
/// was cleared), or they share a word.
fn names_agree(a: &str, b: &str) -> bool {
    let words = |s: &str| -> HashSet<String> {
        s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| w.chars().count() >= 3).map(str::to_string).collect()
    };
    a.is_empty() || b.is_empty() || same_name(a, b) || !words(a).is_disjoint(&words(b))
}

/// Compare the entries of one account's statement with the transactions
/// stored for its days. `keep` says of one that isn't known, by its
/// index, whether it is stored at all; the others are `None`.
pub fn compare(account: &str, entries: &[Booked<'_>], stored: Vec<Stored>, keep: impl Fn(usize) -> bool) -> Vec<Option<Mark>> {
    let mut seen: HashMap<String, i64> = HashMap::new();
    let mut out: Vec<Option<Mark>> = entries
        .iter()
        .map(|e| {
            let fingerprint = fingerprint(account, e);
            let seq = *seen.entry(fingerprint.clone()).and_modify(|n| *n += 1).or_insert(1);
            Some(Mark { fingerprint, seq, presence: Presence::New })
        })
        .collect();
    let in_file: HashSet<(String, i64)> = out.iter().flatten().map(|m| (m.fingerprint.clone(), m.seq)).collect();
    let mut known: HashSet<(String, i64)> = HashSet::new();
    let mut others: HashMap<(String, i64, String), Vec<Stored>> = HashMap::new();
    for s in stored {
        let key = (s.fingerprint.clone(), s.seq);
        if in_file.contains(&key) {
            known.insert(key);
        } else if s.account == account || s.account.is_empty() || account.is_empty() {
            others.entry((s.booked_on.clone(), s.amount_cents, s.currency.clone())).or_default().push(s);
        }
    }
    for (i, (e, slot)) in entries.iter().zip(&mut out).enumerate() {
        let Some(mark) = slot else { continue };
        if known.contains(&(mark.fingerprint.clone(), mark.seq)) {
            mark.presence = Presence::Known;
        } else if !keep(i) {
            *slot = None;
        } else if let Some(same) = others.get_mut(&(e.booked_on.clone(), e.amount_cents, e.currency.to_string())) {
            // Each stored one explains one entry.
            let same_text = |s: &Stored| !e.purpose.is_empty() && compact(&s.purpose) == compact(e.purpose);
            if let Some(i) = same.iter().position(|s| names_agree(&s.name, e.name) || same_text(s)) {
                same.remove(i);
                mark.presence = Presence::Similar;
            }
        }
    }
    out
}

/// Words that say what kind of company or how to address, not who.
const FILLER: &[&str] = &[
    "ag",
    "co",
    "dr",
    "ek",
    "ev",
    "eg",
    "frau",
    "gbr",
    "ggmbh",
    "gmbh",
    "haftungsbeschraenkt",
    "herr",
    "inh",
    "kg",
    "kgaa",
    "mbh",
    "ohg",
    "partg",
    "se",
    "ug",
    "und",
];

/// The words of a name that say who it is, spelled the same way.
pub fn name_words(name: &str) -> HashSet<String> {
    let mut plain = String::new();
    for c in name.to_lowercase().chars() {
        match c {
            'ä' => plain.push_str("ae"),
            'ö' => plain.push_str("oe"),
            'ü' => plain.push_str("ue"),
            'ß' => plain.push_str("ss"),
            // "e.K.", "e. V.": the dots go, the letters stay together.
            '.' => {}
            c if c.is_alphanumeric() => plain.push(c),
            _ => plain.push(' '),
        }
    }
    plain.split(' ').filter(|w| !w.is_empty() && !FILLER.contains(w)).map(str::to_string).collect()
}

/// Whether two names are the same party: every word of the shorter one
/// is in the longer one, and one of them has at least four letters.
pub fn same_name(a: &str, b: &str) -> bool {
    let (a, b) = (name_words(a), name_words(b));
    let (short, long) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    short.is_subset(&long) && short.iter().any(|w| w.chars().count() >= 4)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        for (a, b, want) in [
            ("Acme GmbH", "ACME GMBH", true),
            ("Müller & Söhne OHG", "Mueller und Soehne", true),
            ("Erika Muster", "Muster, Erika", true),
            ("Blumen Schmidt e.K.", "Schmidt", true),
            ("Acme GmbH", "Beta GmbH", false),
            ("Erika Muster", "Hans Muster", false),
            ("GmbH", "GmbH", false),
            ("", "Acme", false),
            ("AB GmbH", "AB AG", false),
        ] {
            assert_eq!(same_name(a, b), want, "{a} / {b}");
        }
    }

    fn entry(name: &'static str, purpose: &'static str) -> Booked<'static> {
        Booked { booked_on: "2027-03-01".into(), amount_cents: -1000, currency: "EUR", name, purpose, reference: "" }
    }

    fn stored(marks: &[Option<Mark>], entries: &[Booked<'_>]) -> Vec<Stored> {
        marks
            .iter()
            .zip(entries)
            .filter_map(|(m, e)| {
                let m = m.as_ref()?;
                Some(Stored {
                    fingerprint: m.fingerprint.clone(),
                    seq: m.seq,
                    account: "DE1".into(),
                    booked_on: e.booked_on.clone(),
                    amount_cents: e.amount_cents,
                    currency: e.currency.into(),
                    name: e.name.into(),
                    purpose: e.purpose.into(),
                })
            })
            .collect()
    }

    /// The databases of running instances hold these.
    #[test]
    fn a_fingerprint_never_changes() {
        let e = Booked { reference: "R1", ..entry("Acme GmbH", "Rent March") };
        assert_eq!(fingerprint("DE1", &e), "b9711232a3d151f4efe2a7a740645a126cc830c5b9483d923ead06a7aea3c152");
    }

    #[test]
    fn the_same_file_twice_and_the_same_day_in_other_words() {
        let presence = |file: &[Booked<'_>], db: Vec<Stored>| -> Vec<Option<Presence>> {
            compare("DE1", file, db, |_| true).into_iter().map(|m| m.map(|m| m.presence)).collect()
        };
        // Two real payments that look the same stay two.
        let file = [entry("Acme", "coffee"), entry("Acme", "coffee")];
        let first = compare("DE1", &file, Vec::new(), |_| true);
        assert_eq!(first.iter().flatten().map(|m| m.seq).collect::<Vec<_>>(), [1, 2]);
        assert_eq!(presence(&file, stored(&first, &file)), [Some(Presence::Known), Some(Presence::Known)]);
        // Another export of that day, with a third one.
        let other = [entry("ACME GMBH", "Coffee, card 1"), entry("Acme", "card 2"), entry("Acme", "card 3")];
        assert_eq!(presence(&other, stored(&first, &file)), [Some(Presence::Similar), Some(Presence::Similar), Some(Presence::New)]);
        assert_eq!(presence(&[entry("Landlord", "rent")], stored(&first, &file)), [Some(Presence::New)]);
        // What isn't wanted is left out, unless it is there already.
        let none = |file: &[Booked<'_>], db| compare("DE1", file, db, |_| false).iter().flatten().count();
        assert_eq!((none(&file, Vec::new()), none(&file, stored(&first, &file))), (0, 2));
    }
}
