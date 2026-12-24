//! Which invoice a bank transaction pays (plan bank-matching.md,
//! "Matching"). Pure functions over what [`super`] loads: nothing here
//! writes, and a person confirms every suggestion (M3).

use std::collections::{HashMap, HashSet};

use jiff::civil::Date;

/// A payment entered by hand counts as the same money when it is at
/// most this many days from the transaction (M5).
const NEAR_DAYS: i32 = 7;
/// Separators skipped between two characters of an invoice number.
const MAX_SEPARATORS: usize = 3;

/// A transaction with money left to assign.
#[derive(Debug, Clone)]
pub struct Tx {
    pub id: i64,
    pub booked_on: Date,
    /// What no payment is linked to yet.
    pub unassigned: i64,
    pub currency: String,
    pub payer_name: String,
    pub payer_iban: String,
    pub purpose: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Customer {
    Company(i64),
    Contact(i64),
}

#[derive(Debug, Clone)]
pub struct Inv {
    pub id: i64,
    pub currency: String,
    pub open: i64,
    pub customer: Option<Customer>,
    /// Buyer names to compare the payer with.
    pub names: Vec<String>,
}

/// A payment entered by hand that no transaction is linked to.
#[derive(Debug, Clone)]
pub struct Manual {
    pub payment_id: i64,
    pub invoice_id: i64,
    pub amount: i64,
    pub paid_on: Date,
}

/// What confirming does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Record a payment of the amount on each invoice.
    Book(Vec<(i64, i64)>),
    /// Link payments that are already there.
    Link(Vec<i64>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// Names its invoices, and the amount is what is open on them.
    NumberAndAmount,
    /// Names an invoice, but the amount differs.
    NumberOnly,
    /// Amount and payer fit.
    AmountAndPayer,
    /// The same, for several invoices; the first due is suggested.
    AmountAndPayerSeveral,
    /// A payment entered by hand has this amount and date.
    ByHand,
}

impl Reason {
    /// Its name in the REST API.
    pub fn key(self) -> &'static str {
        match self {
            Reason::NumberAndAmount => "number_and_amount",
            Reason::NumberOnly => "number_only",
            Reason::AmountAndPayer => "amount_and_payer",
            Reason::AmountAndPayerSeveral => "amount_and_payer_several",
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
pub struct Result {
    pub suggestion: Option<Suggestion>,
    /// Without a suggestion: invoices it names that have nothing open.
    pub named_settled: Vec<i64>,
    /// Without a suggestion: open invoices of exactly this amount.
    pub same_amount: Vec<i64>,
}

#[derive(Debug, Default)]
pub struct Input {
    /// In the order they are due.
    pub invoices: Vec<Inv>,
    pub manual: Vec<Manual>,
    /// Every issued invoice by its number, as [`number_key`] writes it.
    pub numbers: HashMap<String, i64>,
    /// Payers seen in confirmed matches: IBAN and customer.
    pub known_payers: HashSet<(String, Customer)>,
}

/// An invoice number without separators, in capitals.
pub fn number_key(number: &str) -> String {
    number.chars().filter(char::is_ascii_alphanumeric).map(|c| c.to_ascii_uppercase()).collect()
}

/// The invoices a text names, however banks and people broke up the
/// number. A number that goes on (`RE-2027-00123` for `RE-2027-0012`)
/// is another one.
pub fn named(text: &str, numbers: &HashMap<String, i64>) -> Vec<i64> {
    let longest = numbers.keys().map(String::len).max().unwrap_or(0);
    let chars: Vec<char> = text.chars().map(|c| c.to_ascii_uppercase()).collect();
    let mut found = Vec::new();
    for start in 0..chars.len() {
        if !chars[start].is_ascii_alphabetic() {
            continue;
        }
        let (mut key, mut separators) = (String::new(), 0);
        for (i, c) in chars.iter().enumerate().skip(start) {
            if !c.is_ascii_alphanumeric() {
                separators += 1;
                if separators > MAX_SEPARATORS {
                    break;
                }
                continue;
            }
            separators = 0;
            key.push(*c);
            if key.len() > longest {
                break;
            }
            let goes_on = chars.get(i + 1).is_some_and(char::is_ascii_digit);
            if let Some(id) = numbers.get(&key).filter(|id| !goes_on && !found.contains(*id)) {
                found.push(*id);
            }
        }
    }
    found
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

fn name_words(name: &str) -> HashSet<String> {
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

struct State<'a> {
    input: &'a Input,
    open: HashMap<i64, i64>,
    used: HashSet<i64>,
}

impl Input {
    /// Whether an outgoing payment is a refund that is owed: it names
    /// the invoice, or amount and payee fit, and it isn't more than is
    /// owed back (M1). `self` holds refunds, turned positive.
    pub fn owes(&self, tx: &Tx) -> bool {
        if self.invoices.is_empty() {
            return false;
        }
        match run(std::slice::from_ref(tx), self).remove(0).suggestion.map(|s| s.action) {
            Some(Action::Book(shares)) => shares.iter().map(|(_, cents)| cents).sum::<i64>() == tx.unassigned,
            _ => false,
        }
    }
}

impl Action {
    /// The same for refunds, which are matched with their signs turned.
    pub fn negated(self) -> Action {
        match self {
            Action::Book(shares) => Action::Book(shares.into_iter().map(|(id, cents)| (id, -cents)).collect()),
            link => link,
        }
    }
}

impl State<'_> {
    fn payer_fits(&self, tx: &Tx, inv: &Inv) -> bool {
        inv.names.iter().any(|n| same_name(n, &tx.payer_name))
            || inv.customer.is_some_and(|c| !tx.payer_iban.is_empty() && self.input.known_payers.contains(&(tx.payer_iban.clone(), c)))
    }

    fn invoice(&self, id: i64) -> Option<&Inv> {
        self.input.invoices.iter().find(|i| i.id == id)
    }

    fn open(&self, id: i64) -> i64 {
        self.open.get(&id).copied().unwrap_or(0)
    }

    /// Payments entered by hand that could be this transaction.
    fn near(&self, tx: &Tx) -> Vec<&Manual> {
        self.input
            .manual
            .iter()
            .filter(|m| !self.used.contains(&m.payment_id))
            .filter(|m| (m.paid_on - tx.booked_on).get_days().abs() <= NEAR_DAYS)
            .filter(|m| self.invoice(m.invoice_id).is_some_and(|i| i.currency == tx.currency))
            .collect()
    }

    fn suggest(&self, tx: &Tx) -> Option<Suggestion> {
        let near = self.near(tx);
        let named_ids = named(&tx.purpose, &self.input.numbers);
        // In due order, as `invoices` are.
        let open: Vec<&Inv> = self.input.invoices.iter().filter(|i| i.currency == tx.currency && self.open(i.id) > 0).collect();
        let named: Vec<&Inv> = open.iter().copied().filter(|i| named_ids.contains(&i.id)).collect();
        let total: i64 = named.iter().map(|i| self.open(i.id)).sum();
        let exact = !named.is_empty() && total == tx.unassigned;

        // Entered by hand already (M5)? This comes first, so nothing is
        // booked twice.
        let by_hand: Vec<&Manual> = near.iter().copied().filter(|m| named_ids.contains(&m.invoice_id)).collect();
        let link = |payments: Vec<i64>, sure| Some(Suggestion { sure, action: Action::Link(payments), reason: Reason::ByHand });
        let equal: Vec<i64> = by_hand.iter().filter(|m| m.amount == tx.unassigned).map(|m| m.payment_id).collect();
        if let Some(first) = equal.first() {
            return link(vec![*first], !exact && equal.len() == 1);
        }
        if by_hand.len() > 1 && by_hand.iter().map(|m| m.amount).sum::<i64>() == tx.unassigned {
            return link(by_hand.iter().map(|m| m.payment_id).collect(), !exact);
        }

        let book = |shares: Vec<(i64, i64)>, sure, reason| Some(Suggestion { sure, action: Action::Book(shares), reason });
        if exact {
            return book(named.iter().map(|i| (i.id, self.open(i.id))).collect(), true, Reason::NumberAndAmount);
        }
        if let Some(one) = named.iter().find(|i| self.open(i.id) == tx.unassigned) {
            return book(vec![(one.id, tx.unassigned)], false, Reason::NumberOnly);
        }
        if !named.is_empty() {
            let mut left = tx.unassigned;
            let mut shares = Vec::new();
            for i in &named {
                let share = left.min(self.open(i.id));
                if share > 0 {
                    shares.push((i.id, share));
                    left -= share;
                }
            }
            return book(shares, false, Reason::NumberOnly);
        }

        let equal: Vec<&Manual> = near.iter().copied().filter(|m| m.amount == tx.unassigned).collect();
        if let Some(m) = equal.iter().find(|m| self.invoice(m.invoice_id).is_some_and(|i| self.payer_fits(tx, i))) {
            return link(vec![m.payment_id], false);
        }
        let fits: Vec<&Inv> = open.iter().copied().filter(|i| self.open(i.id) == tx.unassigned && self.payer_fits(tx, i)).collect();
        if let Some(first) = fits.first() {
            let reason = if fits.len() > 1 { Reason::AmountAndPayerSeveral } else { Reason::AmountAndPayer };
            return book(vec![(first.id, tx.unassigned)], false, reason);
        }
        match equal.as_slice() {
            [only] => link(vec![only.payment_id], false),
            _ => None,
        }
    }

    /// Take what a suggestion uses, so the next transaction can't be
    /// suggested for the same money.
    fn take(&mut self, action: &Action) {
        match action {
            Action::Book(shares) => {
                for (id, cents) in shares {
                    *self.open.entry(*id).or_default() -= cents;
                }
            }
            Action::Link(payments) => self.used.extend(payments),
        }
    }
}

/// Match transactions, oldest first; sure ones take their invoices
/// before the others. The results are in the order of `txs`.
pub fn run(txs: &[Tx], input: &Input) -> Vec<Result> {
    let mut state = State { input, open: input.invoices.iter().map(|i| (i.id, i.open)).collect(), used: HashSet::new() };
    let mut order: Vec<usize> = (0..txs.len()).collect();
    order.sort_by_key(|i| (txs[*i].booked_on, txs[*i].id));
    let mut out = vec![Result::default(); txs.len()];
    for i in &order {
        if let Some(s) = state.suggest(&txs[*i]).filter(|s| s.sure) {
            state.take(&s.action);
            out[*i].suggestion = Some(s);
        }
    }
    for i in &order {
        if out[*i].suggestion.is_some() {
            continue;
        }
        let tx = &txs[*i];
        if let Some(mut s) = state.suggest(tx) {
            // Sure only since others took their part: not sure.
            s.sure = false;
            state.take(&s.action);
            out[*i].suggestion = Some(s);
        }
    }
    for (tx, r) in txs.iter().zip(&mut out).filter(|(_, r)| r.suggestion.is_none()) {
        r.named_settled = named(&tx.purpose, &input.numbers);
        r.same_amount =
            input.invoices.iter().filter(|i| i.currency == tx.currency && state.open(i.id) == tx.unassigned).map(|i| i.id).collect();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tx(id: i64, cents: i64, payer: &str, purpose: &str) -> Tx {
        Tx {
            id,
            booked_on: "2027-03-10".parse().unwrap(),
            unassigned: cents,
            currency: "EUR".into(),
            payer_name: payer.into(),
            payer_iban: "DE02".into(),
            purpose: purpose.into(),
        }
    }
    fn inv(id: i64, open: i64, buyer: &str) -> Inv {
        Inv { id, currency: "EUR".into(), open, customer: Some(Customer::Company(id)), names: vec![buyer.into()] }
    }
    /// Invoices 1, 2, … are RE-2027-0001, RE-2027-0002, …
    fn input(invoices: Vec<Inv>) -> Input {
        let numbers = invoices.iter().map(|i| (format!("RE2027{:04}", i.id), i.id)).collect();
        Input { invoices, numbers, ..Input::default() }
    }
    fn one(t: Tx, input: &Input) -> Result {
        run(&[t], input).remove(0)
    }
    fn booked(sure: bool, shares: &[(i64, i64)], reason: Reason) -> Option<Suggestion> {
        Some(Suggestion { sure, action: Action::Book(shares.to_vec()), reason })
    }
    fn linked(sure: bool, payments: &[i64]) -> Option<Suggestion> {
        Some(Suggestion { sure, action: Action::Link(payments.to_vec()), reason: Reason::ByHand })
    }

    #[test]
    fn numbers_are_found_however_they_are_written() {
        let numbers = HashMap::from([("RE20270012".to_string(), 12), ("RE20270013".to_string(), 13), ("RE202700123".to_string(), 123)]);
        for (text, want) in [
            ("RE-2027-0012", vec![12]),
            ("re 2027 0012", vec![12]),
            ("RE20270012", vec![12]),
            ("Rechnung RE-2027-00 12 vom 1.3.", vec![12]),
            ("RgNr.RE-2027-0012", vec![12]),
            ("RE-2027-0012 2027-03-01", vec![12]),
            ("RE-2027-0012, RE-2027-0013", vec![12, 13]),
            ("RE-2027-00123", vec![123]),
            ("RE-2027-00124", vec![]),
            ("2027-0012", vec![]),
            ("RE - / - 2027 0012", vec![]),
            ("Miete März", vec![]),
        ] {
            assert_eq!(named(text, &numbers), want, "{text}");
        }
    }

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

    #[test]
    fn number_and_amount_are_sure() {
        let i = input(vec![inv(1, 1000, "Acme"), inv(2, 500, "Beta")]);
        assert_eq!(one(tx(1, 1000, "X", "RE-2027-0001"), &i).suggestion, booked(true, &[(1, 1000)], Reason::NumberAndAmount));
        assert_eq!(
            one(tx(1, 1500, "X", "RE-2027-0002 und RE-2027-0001"), &i).suggestion,
            booked(true, &[(1, 1000), (2, 500)], Reason::NumberAndAmount)
        );
    }

    #[test]
    fn a_number_with_another_amount_is_only_likely() {
        let i = input(vec![inv(1, 1000, "Acme"), inv(2, 500, "Beta")]);
        let got = |cents, text| one(tx(1, cents, "X", text), &i).suggestion;
        assert_eq!(got(980, "RE-2027-0001"), booked(false, &[(1, 980)], Reason::NumberOnly));
        assert_eq!(got(1200, "RE-2027-0001"), booked(false, &[(1, 1000)], Reason::NumberOnly), "never more than is open");
        assert_eq!(got(500, "RE-2027-0001 RE-2027-0002"), booked(false, &[(2, 500)], Reason::NumberOnly));
        assert_eq!(got(1200, "RE-2027-0001 RE-2027-0002"), booked(false, &[(1, 1000), (2, 200)], Reason::NumberOnly));
    }

    #[test]
    fn amount_and_payer_are_likely_and_the_amount_alone_is_a_hint() {
        let mut i = input(vec![inv(1, 1000, "Acme GmbH"), inv(2, 1000, "Acme GmbH"), inv(3, 700, "Beta")]);
        assert_eq!(one(tx(1, 1000, "ACME", "danke"), &i).suggestion, booked(false, &[(1, 1000)], Reason::AmountAndPayerSeveral));
        let r = one(tx(1, 700, "Someone", ""), &i);
        assert_eq!((r.suggestion, r.same_amount), (None, vec![3]));
        i.known_payers.insert(("DE02".into(), Customer::Company(3)));
        assert_eq!(one(tx(1, 700, "Someone", ""), &i).suggestion, booked(false, &[(3, 700)], Reason::AmountAndPayer));
    }

    #[test]
    fn the_same_money_is_suggested_once() {
        let i = input(vec![inv(1, 1000, "Acme")]);
        let r = run(&[tx(1, 1000, "Acme", ""), tx(2, 1000, "Acme", "RE-2027-0001")], &i);
        assert_eq!((r[0].suggestion.clone(), r[0].same_amount.clone()), (None, vec![]));
        assert!(r[1].suggestion.as_ref().is_some_and(|s| s.sure), "the sure one takes the invoice first");

        let twice = run(&[tx(1, 1000, "Acme", "RE-2027-0001"), tx(2, 1000, "Acme", "RE-2027-0001")], &i);
        assert!(twice[0].suggestion.is_some());
        assert_eq!((twice[1].suggestion.clone(), twice[1].named_settled.clone()), (None, vec![1]));
    }

    #[test]
    fn payments_entered_by_hand_are_linked() {
        let manual = |id, invoice_id, amount, day: &str| Manual { payment_id: id, invoice_id, amount, paid_on: day.parse().unwrap() };
        let mut i = input(vec![inv(1, 0, "Acme"), inv(2, 0, "Acme"), inv(3, 1000, "Gamma")]);
        i.manual = vec![manual(71, 1, 1000, "2027-03-12"), manual(72, 2, 500, "2027-03-12"), manual(73, 2, 40, "2027-01-01")];
        let got = |i: &Input, cents, payer: &str, text: &str| one(tx(1, cents, payer, text), i).suggestion;
        assert_eq!(got(&i, 1000, "X", "RE-2027-0001"), linked(true, &[71]));
        assert_eq!(got(&i, 1500, "X", "RE-2027-0001 RE-2027-0002"), linked(true, &[71, 72]));
        assert_eq!(got(&i, 500, "Acme", ""), linked(false, &[72]));
        assert_eq!(got(&i, 40, "Acme", ""), None, "too long ago");
        assert_eq!(got(&i, 1000, "Gamma", ""), booked(false, &[(3, 1000)], Reason::AmountAndPayer));
        // Half paid by hand, half open: either could be this one.
        i.invoices[0].open = 1000;
        assert_eq!(got(&i, 1000, "X", "RE-2027-0001"), linked(false, &[71]));
    }

    #[test]
    fn only_refunds_that_are_owed_are_kept() {
        let i = input(vec![inv(1, 1000, "Acme GmbH")]);
        assert!(i.owes(&tx(1, 1000, "X", "RE-2027-0001")));
        assert!(i.owes(&tx(1, 400, "X", "RE-2027-0001")), "a part of it");
        assert!(i.owes(&tx(1, 1000, "Acme", "sorry")));
        assert!(!i.owes(&tx(1, 1001, "Acme", "RE-2027-0001")), "a supplier can have the same number");
        assert!(!i.owes(&tx(1, 400, "Acme", "")));
        assert!(!i.owes(&tx(1, 1000, "Landlord", "Rent")));
        assert!(!Input::default().owes(&tx(1, 1000, "Acme", "")));
    }

    #[test]
    fn another_currency_never_matches() {
        let i = input(vec![inv(1, 1000, "Acme")]);
        let usd = Tx { currency: "USD".into(), ..tx(1, 1000, "Acme", "RE-2027-0001") };
        let r = one(usd, &i);
        assert_eq!((r.suggestion, r.same_amount), (None, vec![]));
    }
}
