//! Which receipt a bank transaction paid (ADR 98). Pure functions over
//! what [`super`] loads: nothing here writes, and a person confirms every
//! suggestion.

use std::collections::{HashMap, HashSet};

use jiff::civil::Date;
use tiny_core::bank::{name_words, same_name};

/// A payment entered by hand counts as the same money when it is at most
/// this many days from the transaction: cards are booked days later.
const NEAR_DAYS: i32 = 7;
/// How long before its payment a receipt may be dated when only amount
/// and supplier fit, and how long after: some are paid in advance.
const DAYS_BEFORE: i32 = 100;
const DAYS_AFTER: i32 = 14;
/// The same when not even the amount can be compared.
const OTHER_CURRENCY_DAYS: i32 = 10;
/// Separators skipped between two characters of a number.
const MAX_SEPARATORS: usize = 3;
/// Numbers are the suppliers' own, so "12" is one too. Shorter ones say
/// nothing, and only from the second length on do they say it alone.
const SHORTEST_NUMBER: usize = 3;
const TELLING_NUMBER: usize = 6;

/// A transaction with money no receipt accounts for.
#[derive(Debug, Clone)]
pub struct Tx {
    pub booked_on: Date,
    /// Positive.
    pub open: i64,
    pub currency: String,
    pub name: String,
    pub iban: String,
    pub purpose: String,
}

/// A receipt with money to pay, or with a payment entered by hand.
#[derive(Debug, Clone)]
pub struct Candidate {
    pub id: i64,
    pub supplier: String,
    /// As [`crate::db::key`] writes them.
    pub supplier_key: String,
    pub number_key: String,
    pub currency: String,
    pub open: i64,
    /// For another currency: what left the account, if someone typed it.
    pub booked: Option<i64>,
    pub date: Option<Date>,
    /// From its e-invoice.
    pub iban: String,
}

/// A payment entered by hand that no transaction is linked to.
#[derive(Debug, Clone)]
pub struct Manual {
    pub payment_id: i64,
    pub receipt_id: i64,
    /// In the receipt's currency.
    pub amount: i64,
    pub paid_on: Date,
}

#[derive(Debug, Default)]
pub struct Input {
    pub receipts: Vec<Candidate>,
    pub manual: Vec<Manual>,
    /// Seen in confirmed matches: the payee's IBAN and the supplier's key.
    pub known_payees: HashSet<(String, String)>,
}

/// What confirming does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Record a payment on each receipt, using this much of the transaction.
    Record(Vec<(i64, i64)>),
    /// Link payments that are already there.
    Link(Vec<i64>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// Names its receipts, and the amount is what is open on them.
    NumberAndAmount,
    /// Names a receipt, but the amount differs.
    NumberOnly,
    /// The text fits several receipts, the amount only this one.
    OneOfSeveral,
    AmountAndSupplier,
    /// The supplier fits, the amount can't be compared.
    OtherCurrency,
    /// A payment entered by hand has this amount and date.
    ByHand,
}

impl Reason {
    /// Its name in the REST API.
    pub fn key(self) -> &'static str {
        match self {
            Reason::NumberAndAmount => "number_and_amount",
            Reason::NumberOnly => "number_only",
            Reason::OneOfSeveral => "one_of_several",
            Reason::AmountAndSupplier => "amount_and_supplier",
            Reason::OtherCurrency => "other_currency",
            Reason::ByHand => "by_hand",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suggestion {
    pub sure: bool,
    pub action: Action,
    pub reason: Reason,
}

/// What the page says about one transaction.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Found {
    pub suggestion: Option<Suggestion>,
    /// Without a suggestion: receipts with exactly this amount open.
    pub same_amount: Vec<i64>,
}

/// Whether a text names a number, however banks and people broke it up.
/// `key` has only letters and digits, in lower case. A number that goes
/// on is another one.
pub fn names_number(text: &str, key: &str) -> bool {
    let wanted: Vec<char> = key.chars().collect();
    if wanted.len() < SHORTEST_NUMBER || !wanted.iter().any(char::is_ascii_digit) {
        return false;
    }
    let chars: Vec<char> = text.chars().flat_map(char::to_lowercase).collect();
    let digit = |i: usize| chars.get(i).is_some_and(char::is_ascii_digit);
    (0..chars.len()).any(|start| {
        if chars[start] != wanted[0] || (digit(start) && start > 0 && digit(start - 1)) {
            return false;
        }
        let (mut found, mut separators) = (0, 0);
        for (i, c) in chars.iter().enumerate().skip(start) {
            if !c.is_alphanumeric() {
                separators += 1;
                if separators > MAX_SEPARATORS {
                    return false;
                }
                continue;
            }
            if *c != wanted[found] {
                return false;
            }
            separators = 0;
            found += 1;
            if found == wanted.len() {
                return !(digit(i) && digit(i + 1));
            }
        }
        false
    })
}

struct State<'a> {
    input: &'a Input,
    open: HashMap<i64, i64>,
    used: HashSet<i64>,
}

/// Days from the receipt to the payment; negative: paid in advance.
fn days(tx: &Tx, date: Option<Date>) -> Option<i32> {
    Some((tx.booked_on - date?).get_days())
}

impl State<'_> {
    fn open(&self, c: &Candidate) -> i64 {
        self.open.get(&c.id).copied().unwrap_or(0)
    }

    /// The payee is the supplier: by account, by name, or because the text
    /// has one of the supplier's words. Card payments name the payment
    /// service and put the shop into the text.
    fn fits(&self, tx: &Tx, c: &Candidate) -> bool {
        if !tx.iban.is_empty() && (tx.iban == c.iban || self.input.known_payees.contains(&(tx.iban.clone(), c.supplier_key.clone()))) {
            return true;
        }
        if same_name(&c.supplier, &tx.name) {
            return true;
        }
        let text = name_words(&format!("{} {}", tx.name, tx.purpose));
        name_words(&c.supplier).iter().any(|w| w.chars().count() >= 4 && text.contains(w))
    }

    fn named(&self, tx: &Tx) -> Vec<&Candidate> {
        let text = format!("{} {}", tx.purpose, tx.name);
        self.input
            .receipts
            .iter()
            .filter(|c| names_number(&text, &c.number_key))
            .filter(|c| c.number_key.chars().count() >= TELLING_NUMBER || self.fits(tx, c))
            .collect()
    }

    /// What a payment entered by hand took from the account.
    fn taken(&self, tx: &Tx, m: &Manual) -> Option<i64> {
        let c = self.input.receipts.iter().find(|c| c.id == m.receipt_id)?;
        if c.currency == tx.currency {
            Some(m.amount)
        } else {
            c.booked
        }
    }

    /// Payments entered by hand of this amount, around this day.
    fn by_hand(&self, tx: &Tx, wanted: impl Fn(&Candidate) -> bool) -> Vec<&Manual> {
        let mut found: Vec<&Manual> = self
            .input
            .manual
            .iter()
            .filter(|m| !self.used.contains(&m.payment_id))
            .filter(|m| days(tx, Some(m.paid_on)).is_some_and(|d| d.abs() <= NEAR_DAYS))
            .filter(|m| self.taken(tx, m) == Some(tx.open))
            .filter(|m| self.input.receipts.iter().any(|c| c.id == m.receipt_id && wanted(c)))
            .collect();
        found.sort_by_key(|m| days(tx, Some(m.paid_on)).map(i32::abs));
        found
    }

    /// By the numbers the text names.
    fn by_number(&self, tx: &Tx) -> Option<Suggestion> {
        let named = self.named(tx);
        let ids: Vec<i64> = named.iter().map(|c| c.id).collect();
        // Entered by hand already? This comes first, so nothing is
        // recorded twice.
        if let Some(first) = self.by_hand(tx, |c| ids.contains(&c.id)).first() {
            return Some(Suggestion { sure: true, action: Action::Link(vec![first.payment_id]), reason: Reason::ByHand });
        }
        let open: Vec<&Candidate> = named.iter().copied().filter(|c| self.open(c) > 0).collect();
        let same: Vec<&Candidate> = open.iter().copied().filter(|c| c.currency == tx.currency).collect();
        if same.is_empty() {
            let c = open.first()?;
            return Some(Suggestion { sure: false, action: Action::Record(vec![(c.id, tx.open)]), reason: Reason::OtherCurrency });
        }
        if same.iter().map(|c| self.open(c)).sum::<i64>() == tx.open {
            let shares = same.iter().map(|c| (c.id, self.open(c))).collect();
            return Some(Suggestion { sure: true, action: Action::Record(shares), reason: Reason::NumberAndAmount });
        }
        if let Some(one) = same.iter().find(|c| self.open(c) == tx.open) {
            return Some(Suggestion { sure: false, action: Action::Record(vec![(one.id, tx.open)]), reason: Reason::OneOfSeveral });
        }
        let (mut left, mut shares) = (tx.open, Vec::new());
        for c in same {
            let share = left.min(self.open(c));
            if share > 0 {
                shares.push((c.id, share));
                left -= share;
            }
        }
        Some(Suggestion { sure: false, action: Action::Record(shares), reason: Reason::NumberOnly })
    }

    /// How well a receipt fits without its number: lower is better.
    fn by_supplier(&self, tx: &Tx, c: &Candidate) -> Option<(Reason, i32)> {
        if self.open(c) <= 0 {
            return None;
        }
        let days = days(tx, c.date)?;
        let within = |before: i32| (-DAYS_AFTER..=before).contains(&days);
        let same = c.currency == tx.currency;
        let amount = if same { Some(self.open(c)) } else { c.booked };
        let reason = match amount {
            Some(a) if a == tx.open && within(DAYS_BEFORE) => Reason::AmountAndSupplier,
            None if days.abs() <= OTHER_CURRENCY_DAYS => Reason::OtherCurrency,
            _ => return None,
        };
        self.fits(tx, c).then_some((reason, days.abs()))
    }

    /// Take what a suggestion uses, so the next transaction can't be
    /// suggested for the same money.
    fn take(&mut self, tx: &Tx, action: &Action) {
        match action {
            Action::Record(shares) => {
                for (id, cents) in shares {
                    let foreign = self.input.receipts.iter().any(|c| c.id == *id && c.currency != tx.currency);
                    let open = self.open.entry(*id).or_default();
                    *open = if foreign { 0 } else { *open - cents };
                }
            }
            Action::Link(payments) => self.used.extend(payments),
        }
    }
}

/// Match transactions; sure ones take their receipts before the others.
/// The results are in the order of `txs`.
pub fn run(txs: &[Tx], input: &Input) -> Vec<Found> {
    let mut state = State { input, open: input.receipts.iter().map(|c| (c.id, c.open)).collect(), used: HashSet::new() };
    let mut out = vec![Found::default(); txs.len()];
    let mut order: Vec<usize> = (0..txs.len()).collect();
    order.sort_by_key(|i| txs[*i].booked_on);
    for only_sure in [true, false] {
        for i in &order {
            if out[*i].suggestion.is_some() {
                continue;
            }
            if let Some(mut s) = state.by_number(&txs[*i]).filter(|s| s.sure || !only_sure) {
                // Sure only since others took their part: not sure.
                s.sure &= only_sure;
                state.take(&txs[*i], &s.action);
                out[*i].suggestion = Some(s);
            }
        }
    }
    for i in &order {
        if out[*i].suggestion.is_some() {
            continue;
        }
        if let Some(m) = state.by_hand(&txs[*i], |c| state.fits(&txs[*i], c)).first() {
            let action = Action::Link(vec![m.payment_id]);
            state.take(&txs[*i], &action);
            out[*i].suggestion = Some(Suggestion { sure: false, action, reason: Reason::ByHand });
        }
    }
    // A subscription has a receipt of the same amount each month: the
    // pairs closest in time go first, over all transactions.
    let mut pairs: Vec<(bool, i32, usize, i64, Reason)> = Vec::new();
    for i in &order {
        if out[*i].suggestion.is_none() {
            for c in &input.receipts {
                if let Some((reason, days)) = state.by_supplier(&txs[*i], c) {
                    pairs.push((reason == Reason::OtherCurrency, days, *i, c.id, reason));
                }
            }
        }
    }
    pairs.sort_by_key(|(vague, days, i, id, _)| (*vague, *days, txs[*i].booked_on, *id));
    let mut taken: HashSet<i64> = HashSet::new();
    for (_, _, i, id, reason) in pairs {
        if out[i].suggestion.is_none() && taken.insert(id) {
            let action = Action::Record(vec![(id, txs[i].open)]);
            state.take(&txs[i], &action);
            out[i].suggestion = Some(Suggestion { sure: false, action, reason });
        }
    }
    for (tx, found) in txs.iter().zip(&mut out).filter(|(_, f)| f.suggestion.is_none()) {
        found.same_amount = input.receipts.iter().filter(|c| c.currency == tx.currency && state.open(c) == tx.open).map(|c| c.id).collect();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tx(day: &str, open: i64, name: &str, purpose: &str) -> Tx {
        Tx {
            booked_on: day.parse().unwrap(),
            open,
            currency: "EUR".into(),
            name: name.into(),
            iban: "DE02".into(),
            purpose: purpose.into(),
        }
    }

    fn receipt(id: i64, supplier: &str, number: &str, open: i64, day: &str) -> Candidate {
        Candidate {
            id,
            supplier: supplier.into(),
            supplier_key: crate::db::key(supplier),
            number_key: crate::db::key(number),
            currency: "EUR".into(),
            open,
            booked: None,
            date: Some(day.parse().unwrap()),
            iban: String::new(),
        }
    }

    fn input(receipts: Vec<Candidate>) -> Input {
        Input { receipts, ..Default::default() }
    }

    fn one(t: Tx, input: &Input) -> Option<Suggestion> {
        run(&[t], input).remove(0).suggestion
    }

    fn record(sure: bool, shares: &[(i64, i64)], reason: Reason) -> Option<Suggestion> {
        Some(Suggestion { sure, action: Action::Record(shares.to_vec()), reason })
    }

    #[test]
    fn numbers_of_suppliers() {
        for (text, number, want) in [
            ("Rechnung 2027-0815 vom 1.3.", "2027-0815", true),
            ("RG 2027 08 15", "2027-0815", true),
            ("RNR20270815", "2027-0815", true),
            ("RE-2027/001", "re 2027 001", true),
            ("RE-2027/0012", "RE-2027/001", false),
            ("120270815", "20270815", false),
            ("Müller-Ä7 danke", "Ä7-1", false),
            ("Nr. Ä7-1", "Ä7-1", true),
            ("12", "12", false),
            ("Miete", "Miete", false),
            ("2027 - / - 0815", "20270815", false),
        ] {
            assert_eq!(names_number(text, &crate::db::key(number)), want, "{text} / {number}");
        }
    }

    #[test]
    fn number_and_amount_are_sure() {
        let i = input(vec![receipt(1, "Acme GmbH", "R-20270", 1000, "2027-03-01"), receipt(2, "Beta", "777", 500, "2027-03-01")]);
        assert_eq!(one(tx("2027-03-10", 1000, "X", "R-20270"), &i), record(true, &[(1, 1000)], Reason::NumberAndAmount));
        // A short number counts only together with its supplier.
        assert_eq!(one(tx("2027-03-10", 500, "Beta AG", "Nr 777"), &i), record(true, &[(2, 500)], Reason::NumberAndAmount));
        assert_eq!(one(tx("2027-03-10", 500, "Someone", "Nr 777"), &i), None);
        assert_eq!(one(tx("2027-03-10", 1500, "Beta", "R-20270, 777"), &i), record(true, &[(1, 1000), (2, 500)], Reason::NumberAndAmount));
        // Both named, one paid.
        assert_eq!(one(tx("2027-03-10", 500, "Beta", "R-20270, 777"), &i), record(false, &[(2, 500)], Reason::OneOfSeveral));
        // Another amount: a part, or more than the receipt says.
        assert_eq!(one(tx("2027-03-10", 400, "X", "R-20270"), &i), record(false, &[(1, 400)], Reason::NumberOnly));
        assert_eq!(one(tx("2027-03-10", 1100, "X", "R-20270"), &i), record(false, &[(1, 1000)], Reason::NumberOnly));
    }

    #[test]
    fn amount_and_supplier_are_likely_and_the_amount_alone_is_a_hint() {
        let mut i = input(vec![receipt(1, "REWE Markt GmbH", "", 1234, "2027-03-08")]);
        let likely = record(false, &[(1, 1234)], Reason::AmountAndSupplier);
        assert_eq!(one(tx("2027-03-10", 1234, "PayPal", "Ihr Einkauf bei REWE Berlin"), &i), likely);
        let found = run(&[tx("2027-03-10", 1234, "PayPal", "Einkauf")], &i).remove(0);
        assert_eq!((found.suggestion, found.same_amount), (None, vec![1]));
        assert_eq!(one(tx("2027-08-10", 1234, "REWE", ""), &i), None, "too long ago");
        assert_eq!(one(tx("2027-02-01", 1234, "REWE", ""), &i), None, "paid long before");
        // An account that was confirmed before, or is on the e-invoice.
        i.known_payees.insert(("DE02".into(), "rewemarktgmbh".into()));
        assert_eq!(one(tx("2027-03-10", 1234, "PayPal", ""), &i), likely);
        i.known_payees.clear();
        i.receipts[0].iban = "DE02".into();
        assert_eq!(one(tx("2027-03-10", 1234, "PayPal", ""), &i), likely);
    }

    #[test]
    fn a_subscription_goes_to_the_receipt_closest_in_time() {
        // January's receipt is missing.
        let i = input(vec![receipt(2, "Hoster", "", 900, "2027-02-01"), receipt(3, "Hoster", "", 900, "2027-03-01")]);
        let txs = ["2027-01-03", "2027-02-03", "2027-03-03"].map(|d| tx(d, 900, "Hoster", ""));
        let got: Vec<_> = run(&txs, &i).into_iter().map(|f| f.suggestion).collect();
        let likely = |id| record(false, &[(id, 900)], Reason::AmountAndSupplier);
        assert_eq!(got, [None, likely(2), likely(3)]);
    }

    #[test]
    fn the_same_money_is_suggested_once() {
        let i = input(vec![receipt(1, "Acme", "R-20270", 1000, "2027-03-01")]);
        let got = run(&[tx("2027-03-02", 1000, "Acme", ""), tx("2027-03-09", 1000, "Acme", "R-20270")], &i);
        assert_eq!(got[0], Found::default());
        assert_eq!(got[1].suggestion, record(true, &[(1, 1000)], Reason::NumberAndAmount), "the sure one goes first");
    }

    #[test]
    fn payments_entered_by_hand_are_linked() {
        let mut i = input(vec![receipt(1, "Taxi Blau", "", 0, "2027-03-08"), receipt(2, "Acme", "R-20270", 0, "2027-03-08")]);
        let manual = |payment_id, receipt_id, amount| Manual { payment_id, receipt_id, amount, paid_on: "2027-03-08".parse().unwrap() };
        i.manual = vec![manual(71, 1, 2000), manual(72, 2, 500)];
        let linked = |sure, id| Some(Suggestion { sure, action: Action::Link(vec![id]), reason: Reason::ByHand });
        assert_eq!(one(tx("2027-03-11", 2000, "SumUp", "Taxi Blau"), &i), linked(false, 71));
        assert_eq!(one(tx("2027-03-11", 500, "X", "R-20270"), &i), linked(true, 72));
        assert_eq!(one(tx("2027-03-11", 2000, "Bakery", ""), &i), None, "could have been cash");
        assert_eq!(one(tx("2027-03-20", 2000, "Taxi Blau", ""), &i), None, "too far apart");
    }

    #[test]
    fn another_currency() {
        let usd = Candidate { currency: "USD".into(), ..receipt(1, "GitHub, Inc.", "", 2000, "2027-03-08") };
        let mut i = input(vec![usd]);
        let t = |cents| tx("2027-03-09", cents, "GITHUB", "");
        assert_eq!(one(t(1843), &i), record(false, &[(1, 1843)], Reason::OtherCurrency));
        // Someone typed what left the account.
        i.receipts[0].booked = Some(1843);
        assert_eq!(one(t(1843), &i), record(false, &[(1, 1843)], Reason::AmountAndSupplier));
        assert_eq!(one(t(9900), &i), None);
        assert_eq!(run(&[tx("2027-03-09", 2000, "X", "")], &i)[0].same_amount, Vec::<i64>::new(), "20 USD aren't 20 EUR");
    }
}
