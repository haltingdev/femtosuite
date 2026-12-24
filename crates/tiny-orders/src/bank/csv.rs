//! Reads bank CSV exports. Every bank names and orders its columns
//! differently, so there are no templates per bank (M2): [`guess`]
//! suggests what each column is, a person corrects it once, and the
//! page remembers it by [`Sheet::signature`].

use jiff::civil::Date;
use sha2::{Digest, Sha256};
use tiny_core::csv::{parse_rows, DELIMITERS};
use tiny_orders_api::{is_iban, ValidationError};

use super::camt::{Entry, Statement, MAX_ENTRIES};
use super::{clean, compact, cut, MAX_NAME, MAX_PURPOSE};

/// Largest CSV file. Its text travels in the form between the pages.
pub const MAX_FILE_BYTES: usize = 2 * 1024 * 1024;
/// Account details above the header take a few rows at most.
const HEADER_WITHIN: usize = 40;

/// What a column is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Field {
    Ignore,
    Date,
    /// One signed column …
    Amount,
    /// … whose sign may be in a column of its own (S/H, debit/credit).
    Direction,
    /// Or two columns, money in and money out.
    Credit,
    Debit,
    Currency,
    /// Who paid; of a file with one column for both, the other party.
    Name,
    /// Who was paid, for refunds, if that is a column of its own.
    Payee,
    Iban,
    /// The only one that can be several columns; they are joined.
    Purpose,
    /// The own account.
    Account,
    /// Says whether an entry is booked or still pending.
    Status,
}

impl Field {
    pub const ALL: [Field; 13] = [
        Field::Ignore,
        Field::Date,
        Field::Amount,
        Field::Direction,
        Field::Credit,
        Field::Debit,
        Field::Currency,
        Field::Name,
        Field::Payee,
        Field::Iban,
        Field::Purpose,
        Field::Account,
        Field::Status,
    ];

    /// The form value and the suffix of its label (`bank-field-…`).
    pub fn key(self) -> &'static str {
        match self {
            Field::Ignore => "ignore",
            Field::Date => "date",
            Field::Amount => "amount",
            Field::Direction => "direction",
            Field::Credit => "credit",
            Field::Debit => "debit",
            Field::Currency => "currency",
            Field::Name => "name",
            Field::Payee => "payee",
            Field::Iban => "iban",
            Field::Purpose => "purpose",
            Field::Account => "account",
            Field::Status => "status",
        }
    }

    pub fn parse(s: &str) -> Option<Field> {
        Field::ALL.into_iter().find(|f| f.key() == s)
    }
}

/// How dates like 03/04/2027 are read; dates with dots or a leading
/// year need no answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DateOrder {
    DayFirst,
    MonthFirst,
}

impl DateOrder {
    pub fn key(self) -> &'static str {
        match self {
            DateOrder::DayFirst => "day_first",
            DateOrder::MonthFirst => "month_first",
        }
    }

    pub fn parse(s: &str) -> Option<DateOrder> {
        [DateOrder::DayFirst, DateOrder::MonthFirst].into_iter().find(|o| o.key() == s)
    }
}

/// A file cut into cells: the header, the rows below it with their
/// numbers in the file, and the account if a line above names it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Sheet {
    pub headers: Vec<String>,
    pub rows: Vec<(usize, Vec<String>)>,
    pub account: String,
}

/// A header cell for comparing: lowercase, no umlauts or punctuation.
fn plain(header: &str) -> String {
    let mut out = String::new();
    for c in header.to_lowercase().chars() {
        match c {
            'ä' => out.push_str("ae"),
            'ö' => out.push_str("oe"),
            'ü' => out.push_str("ue"),
            'ß' => out.push_str("ss"),
            c if c.is_alphanumeric() => out.push(c),
            _ => {}
        }
    }
    out
}

/// What a header names, and how good a name it is for that (0 is
/// best): "Valuta" is a date only if there is no booking date.
fn field_of(header: &str) -> Option<(Field, u8)> {
    let h = plain(header);
    let is = |names: &[&str]| names.contains(&h.as_str());
    let starts = |names: &[&str]| names.iter().any(|n| h.starts_with(n));
    if ["original", "ursprung", "fremd", "foreign", "ruecklast", "saldo", "balance"].iter().any(|w| h.contains(w)) {
        return None;
    }
    Some(match () {
        _ if is(&["buchungstag", "buchungsdatum", "bookingdate", "buchung"]) => (Field::Date, 0),
        _ if is(&["datum", "date", "transactiondate", "completeddate", "datecompleted"]) => (Field::Date, 1),
        _ if starts(&["wertstellung", "valuta", "valuedate"]) => (Field::Date, 2),
        _ if is(&["sollhaben", "sh", "sollhabenkennzeichen", "debitcredit", "creditdebit", "drcr", "crdr"]) => (Field::Direction, 0),
        _ if is(&["umsatz"]) || starts(&["betrag", "amount", "umsatzin"]) => (Field::Amount, 0),
        _ if starts(&["haben", "gutschrift", "einnahme", "zahlungseingang", "credit", "paidin", "moneyin"]) => (Field::Credit, 0),
        _ if starts(&["soll", "belastung", "ausgabe", "zahlungsausgang", "debit", "paidout", "moneyout"]) => (Field::Debit, 0),
        _ if is(&["waehrung", "waehrg", "whg", "currency"]) => (Field::Currency, 0),
        _ if is(&["auftragskonto", "ibanauftragskonto", "eigeneiban"]) => (Field::Account, 0),
        _ if h.contains("iban") || is(&["kontonummer", "kontonummergegenkonto"]) => (Field::Iban, 0),
        _ if starts(&["zahlungspflichtige", "beguenstigterzahlungspflichtige", "auftraggeber", "namezahlungsbeteiligte"]) => {
            (Field::Name, 0)
        }
        _ if is(&["beguenstigterauftraggeber", "empfaengerauftraggeber", "partnername", "payer", "counterparty", "counterpartyname"]) => {
            (Field::Name, 0)
        }
        _ if is(&["name", "gegenpartei"]) => (Field::Name, 1),
        _ if starts(&["zahlungsempfaenger", "empfaenger", "beguenstigter", "payee"]) => (Field::Payee, 0),
        _ if h.contains("verwendungszweck") || is(&["zweck", "purpose", "reference", "paymentreference"]) => (Field::Purpose, 0),
        _ if starts(&["kundenreferenz"]) || h.contains("endtoend") => (Field::Purpose, 0),
        _ if is(&["buchungstext", "description", "details", "memo", "beschreibung"]) => (Field::Purpose, 1),
        _ if is(&["status", "info", "state"]) => (Field::Status, 0),
        _ => return None,
    })
}

fn guess_from_names(headers: &[String]) -> Vec<Field> {
    let named: Vec<Option<(Field, u8)>> = headers.iter().map(|h| field_of(h)).collect();
    let mut fields = vec![Field::Ignore; headers.len()];
    for f in Field::ALL {
        let best = named.iter().flatten().filter(|(g, _)| *g == f).map(|(_, rank)| *rank).min();
        for (i, _) in named.iter().enumerate().filter(|(_, n)| n.is_some_and(|(g, rank)| g == f && Some(rank) == best)) {
            fields[i] = f;
            if f != Field::Purpose {
                break;
            }
        }
    }
    // A single name column is the other party, whatever it is called.
    if !fields.contains(&Field::Name) {
        if let Some(f) = fields.iter_mut().find(|f| **f == Field::Payee) {
            *f = Field::Name;
        }
    }
    // A signed amount and two columns are two ways to say it.
    if fields.contains(&Field::Amount) {
        for f in fields.iter_mut().filter(|f| matches!(f, Field::Credit | Field::Debit)) {
            *f = Field::Ignore;
        }
    }
    fields
}

fn usable(fields: &[Field]) -> bool {
    check(fields).is_ok()
}

/// What each column is, by its name; date and amount by their values
/// where the names say nothing.
pub fn guess(sheet: &Sheet) -> Vec<Field> {
    let mut fields = guess_from_names(&sheet.headers);
    let looks = |i: usize, test: fn(&str) -> bool| {
        let mut cells = sheet.rows.iter().take(20).filter_map(|(_, r)| r.get(i)).filter(|c| !c.trim().is_empty()).peekable();
        cells.peek().is_some() && cells.all(|c| test(c))
    };
    let free = |fields: &[Field], test| (0..fields.len()).find(|i| fields[*i] == Field::Ignore && looks(*i, test));
    if !fields.contains(&Field::Date) {
        if let Some(i) = free(&fields, is_date) {
            fields[i] = Field::Date;
        }
    }
    if !fields.contains(&Field::Amount) && !fields.contains(&Field::Credit) {
        if let Some(i) = free(&fields, is_amount) {
            fields[i] = Field::Amount;
        }
    }
    fields
}

/// Whether the columns are enough to import.
pub fn check(fields: &[Field]) -> Result<(), ValidationError> {
    let count = |f: Field| fields.iter().filter(|g| **g == f).count();
    if let Some(twice) = Field::ALL.into_iter().find(|f| !matches!(f, Field::Ignore | Field::Purpose) && count(*f) > 1) {
        return Err(ValidationError::new("bank-csv-field-twice").arg("field", twice.key()));
    }
    if count(Field::Date) == 0 {
        return Err(ValidationError::new("bank-csv-no-date"));
    }
    match (count(Field::Amount), count(Field::Credit)) {
        (0, 0) => Err(ValidationError::new("bank-csv-no-amount")),
        (1, 1) => Err(ValidationError::new("bank-csv-two-amounts")),
        _ => Ok(()),
    }
}

impl Sheet {
    /// Cut `text` into cells. The header is the first row that names a
    /// date and an amount; without one, the row above the first that
    /// holds both, if there is a row above.
    pub fn open(text: &str, delimiter: char) -> Sheet {
        let mut rows = parse_rows(text, delimiter);
        let named = rows.iter().take(HEADER_WITHIN).position(|(_, r)| usable(&guess_from_names(r)));
        let header = named.or_else(|| {
            let first =
                rows.iter().take(HEADER_WITHIN).position(|(_, r)| r.iter().any(|c| is_date(c)) && r.iter().any(|c| is_amount(c)))?;
            // A row above with as many cells is a header.
            (first > 0 && rows[first - 1].1.len() == rows[first].1.len()).then(|| first - 1)
        });
        let above: Vec<(usize, Vec<String>)> = header.map(|h| rows.drain(..h).collect()).unwrap_or_default();
        let headers = if header.is_some() {
            rows.remove(0).1.iter().map(|c| c.trim().to_string()).collect()
        } else {
            vec![String::new(); rows.iter().map(|(_, r)| r.len()).max().unwrap_or(0)]
        };
        let account = above.iter().flat_map(|(_, r)| r).map(|c| compact(c)).find(|c| is_iban(c)).unwrap_or_default();
        Sheet { headers, rows, account }
    }

    /// The same for every file with this header; `None` without one.
    pub fn signature(&self) -> Option<String> {
        if self.headers.iter().all(String::is_empty) {
            return None;
        }
        let mut hash = Sha256::new();
        for h in &self.headers {
            hash.update(h.to_lowercase().as_bytes());
            hash.update([0]);
        }
        Some(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
    }
}

/// The delimiter that gives a usable header, else the one that gives
/// the most cells. Lines above the header often have none at all, so
/// the first line decides nothing.
pub fn detect_delimiter(text: &str) -> char {
    DELIMITERS
        .into_iter()
        .max_by_key(|d| {
            let sheet = Sheet::open(text, *d);
            (usable(&guess(&sheet)), sheet.headers.len(), std::cmp::Reverse(DELIMITERS.iter().position(|x| x == d)))
        })
        .unwrap_or(',')
}

/// The date in a cell, whatever follows it (a time), and whether the
/// other order would give another date.
fn date(cell: &str, order: DateOrder) -> Option<Date> {
    let day = cell.trim().split([' ', 'T']).next()?;
    let parts: Vec<&str> = day.split(['.', '/', '-']).collect();
    let [a, b, c] = parts.as_slice() else {
        return None;
    };
    if ![a, b, c].iter().all(|p| !p.is_empty() && p.len() <= 4 && p.bytes().all(|x| x.is_ascii_digit())) {
        return None;
    }
    let (y, m, d) = if a.len() == 4 {
        (*a, *b, *c)
    } else if day.contains('.') || order == DateOrder::DayFirst {
        (*c, *b, *a)
    } else {
        (*c, *a, *b)
    };
    let year: i16 = match y.len() {
        4 => y.parse().ok()?,
        2 => 2000 + y.parse::<i16>().ok()?,
        _ => return None,
    };
    Date::new(year, m.parse().ok()?, d.parse().ok()?).ok()
}

fn is_date(cell: &str) -> bool {
    date(cell, DateOrder::DayFirst).or_else(|| date(cell, DateOrder::MonthFirst)).is_some()
}

/// Cents as banks write them: `1.234,56`, `1,234.56`, `12,50-`,
/// `+12.50 EUR`, `1'234.50`.
fn cents(cell: &str) -> Option<i64> {
    let mut s: String = cell
        .chars()
        .filter(|c| !c.is_whitespace() && !c.is_alphabetic() && !matches!(c, '€' | '$' | '£' | '\'' | '’'))
        .map(|c| if c == '\u{2212}' { '-' } else { c })
        .collect();
    if let Some(value) = s.strip_suffix('-') {
        s = format!("-{value}");
    }
    tiny_core::money::parse_decimal(&s).ok()
}

/// Looks like an amount, not like any number.
fn is_amount(cell: &str) -> bool {
    let end: String = cell.trim().chars().rev().skip_while(|c| !c.is_ascii_digit()).take(3).collect();
    end.len() >= 3 && end.ends_with(['.', ',']) && cents(cell).is_some()
}

/// The order that reads the whole date column. `Err` when both do and
/// give different dates: a person has to say (nobody notices a wrong
/// guess).
pub fn date_order(sheet: &Sheet, fields: &[Field]) -> Result<DateOrder, ValidationError> {
    let Some(i) = fields.iter().position(|f| *f == Field::Date) else {
        return Ok(DateOrder::DayFirst);
    };
    let (mut day_only, mut month_only, mut differ) = (false, false, false);
    for cell in sheet.rows.iter().filter_map(|(_, r)| r.get(i)) {
        match (date(cell, DateOrder::DayFirst), date(cell, DateOrder::MonthFirst)) {
            (Some(_), None) => day_only = true,
            (None, Some(_)) => month_only = true,
            (Some(a), Some(b)) => differ |= a != b,
            (None, None) => {}
        }
    }
    match (day_only, month_only) {
        (false, true) => Ok(DateOrder::MonthFirst),
        (false, false) if differ => Err(ValidationError::new("bank-csv-date-order")),
        _ => Ok(DateOrder::DayFirst),
    }
}

/// A file read with its columns.
#[derive(Debug, Default, PartialEq)]
pub struct Read {
    pub statement: Statement,
    /// The row in the file of each entry.
    pub rows: Vec<usize>,
    /// Rows with only a date or only an amount that can be read.
    pub unreadable: Vec<usize>,
}

/// The currency in a header like "Betrag (EUR)" or a cell like
/// "12,00 €".
fn currency_in(s: &str) -> Option<String> {
    if s.contains('€') {
        return Some("EUR".into());
    }
    s.split(|c: char| !c.is_ascii_alphabetic()).find(|w| w.len() == 3 && w.bytes().all(|b| b.is_ascii_uppercase())).map(str::to_string)
}

/// Read the rows. Rows with neither date nor amount are notes or
/// totals and left out; rows with one of the two are reported.
pub fn read(sheet: &Sheet, fields: &[Field], order: DateOrder) -> Result<Read, ValidationError> {
    check(fields)?;
    if sheet.rows.len() > MAX_ENTRIES {
        return Err(ValidationError::new("bank-file-too-many").arg("max", MAX_ENTRIES.to_string()));
    }
    let column = |f: Field| fields.iter().position(|g| *g == f);
    let amount_header = column(Field::Amount).or(column(Field::Credit)).and_then(|i| sheet.headers.get(i));
    let header_currency = amount_header.and_then(|h| currency_in(h));
    let mut out = Read { statement: Statement { account: sheet.account.clone(), ..Statement::default() }, ..Read::default() };
    for (n, row) in &sheet.rows {
        let cell = |f: Field| column(f).and_then(|i| row.get(i)).map(|c| c.trim()).unwrap_or("");
        let status = cell(Field::Status).to_lowercase();
        let pending = ["vorgemerkt", "pending", "offen", "ausstehend"];
        if pending.iter().any(|p| status.contains(p)) || pending.contains(&cell(Field::Date).to_lowercase().as_str()) {
            out.statement.pending += 1;
            continue;
        }
        let booked_on = date(cell(Field::Date), order);
        let amount = if column(Field::Amount).is_some() {
            match (cents(cell(Field::Amount)), plain(cell(Field::Direction)).as_str()) {
                (Some(c), "s" | "soll" | "d" | "dr" | "debit" | "dbit" | "belastung" | "lastschrift") => Some(-c.abs()),
                (Some(c), "h" | "haben" | "c" | "cr" | "credit" | "crdt" | "gutschrift") => Some(c.abs()),
                (c, "") if column(Field::Direction).is_none() => c,
                // A sign column that says something else can't be guessed.
                _ => None,
            }
        } else {
            match (cents(cell(Field::Credit)), cents(cell(Field::Debit))) {
                (Some(c), None | Some(0)) => Some(c.abs()),
                (None | Some(0), Some(d)) => Some(-d.abs()),
                _ => None,
            }
        };
        let (booked_on, amount_cents) = match (booked_on, amount) {
            (Some(d), Some(a)) => (d, a),
            (None, None) => continue,
            _ => {
                out.unreadable.push(*n);
                continue;
            }
        };
        if amount_cents == 0 {
            continue;
        }
        let own = compact(cell(Field::Account));
        if out.statement.account.is_empty() {
            out.statement.account = cut(&own, 34);
        }
        let mut purpose: Vec<String> = fields
            .iter()
            .zip(row)
            .filter(|(f, _)| **f == Field::Purpose)
            .map(|(_, c)| clean(c))
            .filter(|c| !c.is_empty() && !c.eq_ignore_ascii_case("NOTPROVIDED"))
            .collect();
        purpose.dedup();
        let name = match cell(Field::Payee) {
            payee if amount_cents < 0 && !payee.is_empty() => payee,
            _ => cell(Field::Name),
        };
        out.rows.push(*n);
        out.statement.entries.push(Entry {
            booked_on,
            amount_cents,
            currency: currency_in(cell(Field::Currency))
                .or_else(|| currency_in(cell(Field::Amount)))
                .or_else(|| header_currency.clone())
                .unwrap_or_else(|| "EUR".into()),
            name: cut(&clean(name), MAX_NAME),
            iban: cut(&compact(cell(Field::Iban)), 34),
            purpose: cut(&purpose.join(" "), MAX_PURPOSE),
            reference: String::new(),
        });
    }
    out.statement.through = out.statement.entries.iter().map(|e| e.booked_on).max();
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn auto(text: &str) -> (Sheet, Vec<Field>, Read) {
        let sheet = Sheet::open(text, detect_delimiter(text));
        let fields = guess(&sheet);
        let read = read(&sheet, &fields, date_order(&sheet, &fields).unwrap()).unwrap();
        (sheet, fields, read)
    }
    fn short(r: &Read) -> Vec<(String, i64, &str, &str, &str)> {
        let row = |e: &'_ Entry| (e.booked_on.to_string(), e.amount_cents);
        r.statement.entries.iter().map(|e| (row(e).0, row(e).1, e.currency.as_str(), e.name.as_str(), e.purpose.as_str())).collect()
    }

    #[test]
    fn one_signed_column_with_many_others() {
        let (_, _, r) = auto(concat!(
            "\"Auftragskonto\";\"Buchungstag\";\"Valutadatum\";\"Buchungstext\";\"Verwendungszweck\";\"Mandatsreferenz\";",
            "\"Kundenreferenz (End-to-End)\";\"Lastschrift Ursprungsbetrag\";\"Beguenstigter/Zahlungspflichtiger\";",
            "\"Kontonummer/IBAN\";\"BIC (SWIFT-Code)\";\"Betrag\";\"Waehrung\";\"Info\"\r\n",
            "\"DE89370400440532013000\";\"14.03.27\";\"15.03.27\";\"GUTSCHR. UEBERWEISUNG\";\"Rechnung RE-2027-0012\";\"\";\"NOTPROVIDED\";",
            "\"\";\"Acme GmbH\";\"DE02120300000000202051\";\"X\";\"1.190,00\";\"EUR\";\"Umsatz gebucht\"\r\n",
            "\"DE89370400440532013000\";\"15.03.27\";\"15.03.27\";\"LASTSCHRIFT\";\"Strom\";\"M1\";\"\";\"\";\"Werke\";\"DE1\";\"X\";\"-80,00\";",
            "\"EUR\";\"Umsatz vorgemerkt\"\r\n",
        ));
        assert_eq!(short(&r), [("2027-03-14".into(), 119_000, "EUR", "Acme GmbH", "Rechnung RE-2027-0012")]);
        assert_eq!((r.statement.account.as_str(), r.statement.pending), ("DE89370400440532013000", 1));
        assert_eq!((r.statement.entries[0].iban.as_str(), r.rows.as_slice()), ("DE02120300000000202051", [2].as_slice()));
    }

    #[test]
    fn account_details_above_the_header() {
        let (sheet, _, r) = auto(concat!(
            "\"Girokonto\";\"DE89 3704 0044 0532 0130 00\"\n\"Kontostand vom 22.03.2027:\";\"1.234,56 €\"\n\"\"\n",
            "\"Buchungsdatum\";\"Wertstellung\";\"Status\";\"Zahlungspflichtige*r\";\"Zahlungsempfänger*in\";\"Verwendungszweck\";",
            "\"Umsatztyp\";\"IBAN\";\"Betrag (€)\";\"Gläubiger-ID\"\n",
            "\"20.03.27\";\"20.03.27\";\"Gebucht\";\"Müller OHG\";\"Wir\";\"RE-2027-0001\";\"Eingang\";\"DE02\";\"99,5\";\"\"\n",
            "\"21.03.27\";\"21.03.27\";\"Gebucht\";\"Wir\";\"Acme\";\"GS-2027-0001\";\"Ausgang\";\"DE02\";\"-5,00\";\"\"\n",
        ));
        assert_eq!(sheet.account, "DE89370400440532013000");
        // The other party: who paid, and for the refund who was paid.
        assert_eq!(
            short(&r),
            [("2027-03-20".into(), 9950, "EUR", "Müller OHG", "RE-2027-0001"), ("2027-03-21".into(), -500, "EUR", "Acme", "GS-2027-0001")]
        );
        assert_eq!(r.rows, [5, 6]);
    }

    #[test]
    fn credit_and_debit_apart_and_a_sign_column() {
        let (_, _, r) = auto("Buchung;Soll;Haben;Währung;Name;Zweck\n1.3.2027;;12,00;EUR;A;x\n2.3.2027;5,00;0,00;EUR;B;y\n");
        assert_eq!(r.statement.entries.iter().map(|e| e.amount_cents).collect::<Vec<_>>(), [1200, -500]);
        let (_, _, r) = auto("Datum;Umsatz;S/H;Verwendungszweck\n1.3.2027;12,00;H;x\n2.3.2027;5,00;S;y\n3.3.2027;5,00;?;z\n");
        assert_eq!(r.statement.entries.iter().map(|e| e.amount_cents).collect::<Vec<_>>(), [1200, -500]);
        assert_eq!(r.unreadable, [4], "a sign nobody can read is reported, not guessed");
    }

    #[test]
    fn english_exports_with_commas() {
        let (_, fields, r) =
            auto("Date,Payee,Payment reference,Amount (EUR),Balance\n2027-03-01 10:11:12,Beta Ltd,\"Inv 1, thanks\",\"1,250.00\",9.00\n");
        assert_eq!(fields, [Field::Date, Field::Name, Field::Purpose, Field::Amount, Field::Ignore]);
        assert_eq!(short(&r), [("2027-03-01".into(), 125_000, "EUR", "Beta Ltd", "Inv 1, thanks")]);
    }

    #[test]
    fn unknown_names_and_no_header() {
        let (sheet, fields, r) = auto("Tag;Wer;Wert\n01.03.2027;A;1,00\n02.03.2027;B;-2,00\n");
        assert_eq!((sheet.headers.len(), fields), (3, vec![Field::Date, Field::Ignore, Field::Amount]));
        assert_eq!(r.statement.entries.len(), 2);
        let (sheet, _, r) = auto("01.03.2027;A;1,00\n02.03.2027;B;-2,00\n");
        assert_eq!((sheet.signature(), r.statement.entries.len()), (None, 2));
    }

    #[test]
    fn dates_that_can_be_read_two_ways_are_asked_for() {
        let order = |days: &[&str]| {
            let text = format!("Date,Amount\n{}", days.iter().map(|d| format!("{d},1.00\n")).collect::<String>());
            let sheet = Sheet::open(&text, ',');
            date_order(&sheet, &guess(&sheet)).map_err(|e| e.code)
        };
        assert_eq!(order(&["03/04/2027", "05/04/2027"]), Err("bank-csv-date-order"));
        assert_eq!(order(&["03/04/2027", "25/04/2027"]), Ok(DateOrder::DayFirst));
        assert_eq!(order(&["03/04/2027", "04/25/2027"]), Ok(DateOrder::MonthFirst));
        assert_eq!(order(&["03.04.2027", "2027-04-03", "04/04/2027"]), Ok(DateOrder::DayFirst));
    }

    #[test]
    fn amounts() {
        for (s, want) in [
            ("1.234,56", Some(123_456)),
            ("1,234.56", Some(123_456)),
            ("12,50-", Some(-1250)),
            ("+12.50 EUR", Some(1250)),
            ("\u{2212}3,00 €", Some(-300)),
            ("1'234.50", Some(123_450)),
            ("", None),
            ("abc", None),
        ] {
            assert_eq!(cents(s), want, "{s}");
        }
        assert!(is_amount("-2,00") && is_amount("1.234,56 €") && !is_amount("12") && !is_amount("01.03.2027"));
    }

    #[test]
    fn totals_below_are_left_out_and_half_rows_reported() {
        let (_, _, r) = auto("Datum;Betrag\n01.03.2027;1,00\n02.03.2027;n/a\n;\"5,00\"\nEndsaldo;\n");
        assert_eq!((r.statement.entries.len(), r.unreadable), (1, vec![3, 4]));
    }

    #[test]
    fn columns_are_checked() {
        let code = |f: &[Field]| check(f).unwrap_err().code;
        assert_eq!(code(&[Field::Amount]), "bank-csv-no-date");
        assert_eq!(code(&[Field::Date]), "bank-csv-no-amount");
        assert_eq!(code(&[Field::Date, Field::Amount, Field::Credit]), "bank-csv-two-amounts");
        assert_eq!(code(&[Field::Date, Field::Amount, Field::Name, Field::Name]), "bank-csv-field-twice");
        assert!(check(&[Field::Date, Field::Credit, Field::Purpose, Field::Purpose]).is_ok());
    }
}
