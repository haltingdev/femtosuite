//! The DNS side of connecting a domain to a mail provider (plan
//! mail.md, the domain assistant): which records the provider needs,
//! which ones are there, and what to change.
//!
//! [`look_up`] asks a resolver, [`check`] compares and says what to do
//! without any network. Nothing here changes a record, and nothing
//! connects to the hosts it finds.
//!
//! A lookup that failed is never read as "the record is missing": that
//! would tell people to add a second one.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use hickory_resolver::proto::rr::{RData, RecordType};

use crate::{BoxFut, MailError};

/// A domain as typed, in the form DNS knows: lowercase, umlauts as
/// punycode, no trailing dot. `None` when it can't receive mail from
/// the internet (one label, an address, characters DNS doesn't have).
pub fn normalize(input: &str) -> Option<String> {
    let input = input.trim().trim_end_matches('.');
    let ascii = idna::domain_to_ascii(input).ok()?;
    let label_ok = |l: &str| {
        !l.is_empty()
            && l.len() <= 63
            && !l.starts_with('-')
            && !l.ends_with('-')
            && l.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    };
    let labels: Vec<&str> = ascii.split('.').collect();
    let tld_ok = labels.last().is_some_and(|l| !l.bytes().all(|b| b.is_ascii_digit()));
    (ascii.len() <= 253 && labels.len() >= 2 && tld_ok && labels.iter().all(|l| label_ok(l))).then_some(ascii)
}

/// A normalized domain as people read it (`müller.example`). Records
/// are shown in the DNS form.
pub fn display(domain: &str) -> String {
    let (unicode, result) = idna::domain_to_unicode(domain);
    if result.is_ok() {
        unicode
    } else {
        domain.to_string()
    }
}

/// What a provider needs in a domain's DNS. Host names are compared
/// without case and trailing dot.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Requirements {
    /// Priority and host.
    pub mx: Vec<(u16, String)>,
    /// SPF terms that let the provider send, e.g. `include:spf.example`.
    pub spf: Vec<String>,
    pub dkim: Vec<DkimRecord>,
}

/// A provider's DKIM record: the name below the domain
/// (`key1._domainkey`) and what it must hold.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DkimRecord {
    pub name: String,
    pub value: DkimValue,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DkimValue {
    /// An alias for a record the provider keeps.
    Cname(String),
    /// The key itself (`v=DKIM1; k=rsa; p=…`).
    Txt(String),
}

/// What DNS answered. An empty list means there is no such record; an
/// `Err` means nobody knows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub mx: Result<Vec<(u16, String)>, MailError>,
    /// All TXT records of the domain itself.
    pub txt: Result<Vec<String>, MailError>,
    /// TXT records of `_dmarc.<domain>`.
    pub dmarc: Result<Vec<String>, MailError>,
    /// One answer for each of [`Requirements::dkim`], in that order.
    pub dkim: Vec<Result<Vec<String>, MailError>>,
}

/// What a record is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    /// Where mail to the domain goes.
    Receiving,
    /// Who may send for the domain.
    Spf,
    /// The key that signs mail from the domain.
    Dkim,
    /// What receivers do with mail that fails both.
    Dmarc,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Ok,
    /// There is no such record.
    Missing,
    /// There is one, and it has to change.
    Wrong,
    /// The lookup failed; try again.
    Unknown,
}

/// One record as a DNS form asks for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    /// The full name, without a trailing dot.
    pub name: String,
    /// `MX`, `TXT` or `CNAME`.
    pub kind: &'static str,
    /// Only for `MX`.
    pub priority: Option<u16>,
    pub value: String,
}

/// How one purpose stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Check {
    pub purpose: Purpose,
    pub state: State,
    /// Records to add. Empty when nothing is to be done or known.
    pub set: Vec<Record>,
    /// Records that have to go, because they contradict those in `set`.
    pub remove: Vec<Record>,
}

/// Where the domain's mail goes today.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delivery {
    /// To the provider, and nowhere else.
    Here,
    /// Nowhere: no MX, or one that says the domain takes no mail.
    Nowhere,
    /// Somewhere else, at least in part. Changing the MX cuts off
    /// mailboxes there.
    Elsewhere,
    Unknown,
}

/// Compare what DNS has with what the provider needs. One entry for
/// receiving, SPF and DMARC each, and one per DKIM record.
pub fn check(domain: &str, needs: &Requirements, found: &Found) -> Vec<Check> {
    let mut checks = vec![check_mx(domain, needs, &found.mx), check_spf(domain, needs, &found.txt)];
    for (i, record) in needs.dkim.iter().enumerate() {
        checks.push(check_dkim(domain, record, found.dkim.get(i)));
    }
    checks.push(check_dmarc(domain, &found.dmarc));
    checks
}

/// Where mail goes today (see [`Delivery`]).
pub fn delivery(needs: &Requirements, found: &Found) -> Delivery {
    let Ok(mx) = &found.mx else { return Delivery::Unknown };
    let mut hosts = mx.iter().map(|(_, h)| host(h)).filter(|h| !h.is_empty()).peekable();
    if hosts.peek().is_none() {
        return Delivery::Nowhere;
    }
    if hosts.all(|h| needs.mx.iter().any(|(_, n)| host(n) == h)) {
        Delivery::Here
    } else {
        Delivery::Elsewhere
    }
}

/// A host name for comparing. The "no mail here" MX (RFC 7505), a
/// single dot, becomes empty.
fn host(name: &str) -> String {
    name.trim().trim_end_matches('.').to_ascii_lowercase()
}

fn mx_record(domain: &str, priority: u16, target: &str) -> Record {
    let target = if host(target).is_empty() { ".".to_string() } else { host(target) };
    Record { name: domain.to_string(), kind: "MX", priority: Some(priority), value: target }
}

fn txt_record(name: &str, value: &str) -> Record {
    Record { name: name.to_string(), kind: "TXT", priority: None, value: value.to_string() }
}

fn unknown(purpose: Purpose) -> Check {
    Check { purpose, state: State::Unknown, set: vec![], remove: vec![] }
}

fn check_mx(domain: &str, needs: &Requirements, found: &Result<Vec<(u16, String)>, MailError>) -> Check {
    let Ok(found) = found else { return unknown(Purpose::Receiving) };
    // Another priority than the provider's still delivers there, so
    // only the hosts count.
    let set: Vec<Record> = needs
        .mx
        .iter()
        .filter(|(_, n)| !found.iter().any(|(_, f)| host(f) == host(n)))
        .map(|(priority, n)| mx_record(domain, *priority, n))
        .collect();
    let remove: Vec<Record> = found
        .iter()
        .filter(|(_, f)| !needs.mx.iter().any(|(_, n)| host(n) == host(f)))
        .map(|(priority, f)| mx_record(domain, *priority, f))
        .collect();
    let state = match (set.is_empty() && remove.is_empty(), found.is_empty()) {
        (true, _) => State::Ok,
        (false, true) => State::Missing,
        (false, false) => State::Wrong,
    };
    Check { purpose: Purpose::Receiving, state, set, remove }
}

fn is_spf(txt: &str) -> bool {
    txt.split_whitespace().next().is_some_and(|v| v.eq_ignore_ascii_case("v=spf1"))
}

fn check_spf(domain: &str, needs: &Requirements, found: &Result<Vec<String>, MailError>) -> Check {
    let Ok(found) = found else { return unknown(Purpose::Spf) };
    let existing: Vec<&str> = found.iter().map(String::as_str).filter(|t| is_spf(t)).collect();
    let merged = merge_spf(&existing, &needs.spf);
    match existing.as_slice() {
        [] => Check { purpose: Purpose::Spf, state: State::Missing, set: vec![txt_record(domain, &merged)], remove: vec![] },
        [one] if spf_allows(one, &needs.spf) => Check { purpose: Purpose::Spf, state: State::Ok, set: vec![], remove: vec![] },
        many => Check {
            purpose: Purpose::Spf,
            state: State::Wrong,
            set: vec![txt_record(domain, &merged)],
            remove: many.iter().map(|t| txt_record(domain, t)).collect(),
        },
    }
}

/// An SPF term without the `+` that means the same as nothing.
fn spf_term(term: &str) -> String {
    term.strip_prefix('+').unwrap_or(term).to_ascii_lowercase()
}

/// The `all` at the end of a record, with its qualifier.
fn is_all(term: &str) -> bool {
    term.trim_start_matches(['+', '-', '~', '?']).eq_ignore_ascii_case("all")
}

/// Whether every needed term is there and gets read: terms after `all`
/// never are.
fn spf_allows(record: &str, needed: &[String]) -> bool {
    let terms: Vec<String> = record.split_whitespace().skip(1).take_while(|t| !is_all(t)).map(spf_term).collect();
    needed.iter().all(|n| terms.contains(&spf_term(n)))
}

/// One SPF record from the ones there are plus the needed terms. A
/// domain may have only one; with two, receivers trust neither. Other
/// senders stay allowed, and of several endings the mildest wins, so
/// merging never makes a mail fail that passed before.
fn merge_spf(existing: &[&str], needed: &[String]) -> String {
    let mut terms: Vec<String> = Vec::new();
    let mut modifiers: Vec<String> = Vec::new();
    let mut ending: Option<String> = None;
    for record in existing {
        for term in record.split_whitespace().skip(1) {
            if is_all(term) {
                if ending.as_deref().is_none_or(|e| mildness(term) > mildness(e)) {
                    ending = Some(term.to_string());
                }
                // Nothing after `all` was ever read.
                break;
            }
            // `redirect=` and `exp=`: `=` before any `:` or `/`.
            let is_modifier = term.find('=').is_some_and(|eq| term.find([':', '/']).is_none_or(|other| eq < other));
            let list = if is_modifier { &mut modifiers } else { &mut terms };
            if !list.iter().any(|t| spf_term(t) == spf_term(term)) {
                list.push(term.to_string());
            }
        }
    }
    // `-include:x` before our `include:x` would win: the first match counts.
    let bare = |t: &str| t.trim_start_matches(['+', '-', '~', '?']).to_ascii_lowercase();
    terms.retain(|t| !needed.iter().any(|n| bare(t) == bare(n) && spf_term(t) != spf_term(n)));
    for term in needed {
        if !terms.iter().any(|t| spf_term(t) == spf_term(term)) {
            terms.push(term.clone());
        }
    }
    let redirects = modifiers.iter().any(|m| m.to_ascii_lowercase().starts_with("redirect="));
    let ending = match ending {
        Some(e) => Some(e),
        // `all` would switch the redirect off.
        None if redirects => None,
        None => Some("~all".to_string()),
    };
    std::iter::once("v=spf1".to_string()).chain(terms).chain(ending).chain(modifiers).collect::<Vec<_>>().join(" ")
}

fn mildness(all: &str) -> u8 {
    match all.as_bytes().first() {
        Some(b'-') => 0,
        Some(b'~') => 1,
        Some(b'?') => 2,
        _ => 3,
    }
}

fn check_dkim(domain: &str, record: &DkimRecord, found: Option<&Result<Vec<String>, MailError>>) -> Check {
    let Some(Ok(found)) = found else { return unknown(Purpose::Dkim) };
    let name = format!("{}.{domain}", record.name);
    let (kind, value) = match &record.value {
        DkimValue::Cname(target) => ("CNAME", host(target)),
        DkimValue::Txt(key) => ("TXT", key.clone()),
    };
    let same = |f: &String| match &record.value {
        DkimValue::Cname(target) => host(f) == host(target),
        DkimValue::Txt(key) => dkim_key(f).is_some() && dkim_key(f) == dkim_key(key),
    };
    let to_record = |value: String| Record { name: name.clone(), kind, priority: None, value };
    let remove: Vec<Record> = found.iter().filter(|f| !same(f)).cloned().map(to_record).collect();
    let present = found.iter().any(same);
    let state = match (present && remove.is_empty(), found.is_empty()) {
        (true, _) => State::Ok,
        (false, true) => State::Missing,
        (false, false) => State::Wrong,
    };
    let set = if present { vec![] } else { vec![to_record(value)] };
    Check { purpose: Purpose::Dkim, state, set, remove }
}

/// The key of a DKIM record (`p=`), without the spaces some DNS forms
/// put into long values.
fn dkim_key(txt: &str) -> Option<String> {
    txt.split(';').find_map(|tag| {
        let (name, value) = tag.split_once('=')?;
        (name.trim() == "p").then(|| value.split_whitespace().collect())
    })
}

fn check_dmarc(domain: &str, found: &Result<Vec<String>, MailError>) -> Check {
    let Ok(found) = found else { return unknown(Purpose::Dmarc) };
    let name = format!("_dmarc.{domain}");
    let is_dmarc = |t: &&String| t.split(';').next().is_some_and(|v| v.replace(' ', "").eq_ignore_ascii_case("v=dmarc1"));
    let existing: Vec<&String> = found.iter().filter(is_dmarc).collect();
    match existing.as_slice() {
        // `none` only asks for reports: other senders of the domain may
        // not be set up for SPF or DKIM yet.
        [] => Check { purpose: Purpose::Dmarc, state: State::Missing, set: vec![txt_record(&name, "v=DMARC1; p=none")], remove: vec![] },
        // The org's own policy, whatever it says.
        [_] => Check { purpose: Purpose::Dmarc, state: State::Ok, set: vec![], remove: vec![] },
        // Receivers ignore them all. Which one to keep is the org's call;
        // we name the ones after the first.
        [_, rest @ ..] => {
            Check { purpose: Purpose::Dmarc, state: State::Wrong, set: vec![], remove: rest.iter().map(|t| txt_record(&name, t)).collect() }
        }
    }
}

/// DNS questions, behind a trait so no test needs a network. An empty
/// answer is `Ok(vec![])`.
pub trait DnsLookup: Send + Sync {
    fn mx<'a>(&'a self, name: &'a str) -> BoxFut<'a, Vec<(u16, String)>>;
    fn txt<'a>(&'a self, name: &'a str) -> BoxFut<'a, Vec<String>>;
    fn cname<'a>(&'a self, name: &'a str) -> BoxFut<'a, Vec<String>>;
}

/// Ask for everything [`check`] needs, all at once.
pub async fn look_up(dns: &dyn DnsLookup, domain: &str, needs: &Requirements) -> Found {
    let dmarc_name = format!("_dmarc.{domain}");
    let dkim = futures_util::future::join_all(needs.dkim.iter().map(|record| async move {
        let name = format!("{}.{domain}", record.name);
        match record.value {
            DkimValue::Cname(_) => dns.cname(&name).await,
            DkimValue::Txt(_) => dns.txt(&name).await,
        }
    }));
    let (mx, txt, dmarc, dkim) = tokio::join!(dns.mx(domain), dns.txt(domain), dns.txt(&dmarc_name), dkim);
    Found { mx, txt, dmarc, dkim }
}

/// The system's resolver, without a cache of our own: people press
/// "check again" right after changing a record.
pub struct SystemDns {
    resolver: hickory_resolver::TokioResolver,
}

impl SystemDns {
    pub fn new() -> Result<Self, MailError> {
        let setup = |e: hickory_resolver::net::NetError| MailError::Connect(format!("dns setup: {e}"));
        let mut builder = hickory_resolver::TokioResolver::builder_tokio().map_err(setup)?;
        builder.options_mut().cache_size = 0;
        Ok(Self { resolver: builder.build().map_err(setup)? })
    }

    async fn query(&self, name: &str, kind: RecordType) -> Result<Vec<RData>, MailError> {
        // The dot at the end keeps the server's search domains out.
        match self.resolver.lookup(format!("{name}."), kind).await {
            Ok(answer) => Ok(answer.answers().iter().map(|r| r.data.clone()).collect()),
            Err(e) if e.is_no_records_found() || e.is_nx_domain() => Ok(vec![]),
            Err(e) => Err(MailError::Connect(format!("dns {kind} {name}: {e}"))),
        }
    }
}

impl DnsLookup for SystemDns {
    fn mx<'a>(&'a self, name: &'a str) -> BoxFut<'a, Vec<(u16, String)>> {
        Box::pin(async move {
            let data = self.query(name, RecordType::MX).await?;
            Ok(data
                .iter()
                .filter_map(|d| match d {
                    RData::MX(mx) => Some((mx.preference, mx.exchange.to_string())),
                    _ => None,
                })
                .collect())
        })
    }

    fn txt<'a>(&'a self, name: &'a str) -> BoxFut<'a, Vec<String>> {
        Box::pin(async move {
            let data = self.query(name, RecordType::TXT).await?;
            Ok(data
                .iter()
                .filter_map(|d| match d {
                    // One record comes in pieces of up to 255 bytes.
                    RData::TXT(txt) => Some(String::from_utf8_lossy(&txt.txt_data.concat()).into_owned()),
                    _ => None,
                })
                .collect())
        })
    }

    fn cname<'a>(&'a self, name: &'a str) -> BoxFut<'a, Vec<String>> {
        Box::pin(async move {
            let data = self.query(name, RecordType::CNAME).await?;
            Ok(data
                .iter()
                .filter_map(|d| match d {
                    RData::CNAME(target) => Some(target.0.to_string()),
                    _ => None,
                })
                .collect())
        })
    }
}

/// DNS in memory, for tests. Clones share their records.
#[derive(Clone, Default)]
pub struct FakeDns {
    records: Arc<Mutex<FakeRecords>>,
}

#[derive(Default)]
struct FakeRecords {
    mx: BTreeMap<String, Vec<(u16, String)>>,
    txt: BTreeMap<String, Vec<String>>,
    cname: BTreeMap<String, Vec<String>>,
    failing: bool,
}

impl FakeDns {
    pub fn set_mx(&self, name: &str, records: &[(u16, &str)]) {
        let records = records.iter().map(|(p, h)| (*p, h.to_string())).collect();
        self.records.lock().unwrap().mx.insert(name.to_string(), records);
    }

    pub fn set_txt(&self, name: &str, records: &[&str]) {
        self.records.lock().unwrap().txt.insert(name.to_string(), records.iter().map(|r| r.to_string()).collect());
    }

    pub fn set_cname(&self, name: &str, target: &str) {
        self.records.lock().unwrap().cname.insert(name.to_string(), vec![target.to_string()]);
    }

    /// Whether every lookup fails, as with an unreachable resolver.
    pub fn set_failing(&self, failing: bool) {
        self.records.lock().unwrap().failing = failing;
    }

    fn answer<'a, T: Clone + Send + 'a>(&self, name: &str, pick: impl Fn(&FakeRecords) -> &BTreeMap<String, Vec<T>>) -> BoxFut<'a, Vec<T>> {
        let records = self.records.lock().unwrap();
        let answer = if records.failing {
            Err(MailError::Connect("fake: dns is down".into()))
        } else {
            Ok(pick(&records).get(name).cloned().unwrap_or_default())
        };
        Box::pin(async move { answer })
    }
}

impl DnsLookup for FakeDns {
    fn mx<'a>(&'a self, name: &'a str) -> BoxFut<'a, Vec<(u16, String)>> {
        self.answer(name, |r| &r.mx)
    }

    fn txt<'a>(&'a self, name: &'a str) -> BoxFut<'a, Vec<String>> {
        self.answer(name, |r| &r.txt)
    }

    fn cname<'a>(&'a self, name: &'a str) -> BoxFut<'a, Vec<String>> {
        self.answer(name, |r| &r.cname)
    }
}
