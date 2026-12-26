//! The domain assistant's checks: what is missing, what has to go, and
//! that nothing that works today gets broken by the advice.

use tiny_mail_core::domain::{
    check, delivery, look_up, normalize, Check, Delivery, DkimRecord, DkimValue, DnsLookup, FakeDns, Purpose, Requirements, State,
    SystemDns,
};

const DOMAIN: &str = "example.com";

fn needs() -> Requirements {
    Requirements {
        mx: vec![(10, "mx1.mail.example".into()), (20, "mx2.mail.example".into())],
        spf: vec!["include:spf.mail.example".into()],
        dkim: vec![
            DkimRecord { name: "key1._domainkey".into(), value: DkimValue::Cname("key1.dkim.mail.example".into()) },
            DkimRecord { name: "key2._domainkey".into(), value: DkimValue::Txt("v=DKIM1; k=rsa; p=AAAABBBB".into()) },
        ],
    }
}

/// A domain with everything in place.
fn complete() -> FakeDns {
    let dns = FakeDns::default();
    dns.set_mx(DOMAIN, &[(10, "MX1.mail.example."), (20, "mx2.mail.example.")]);
    dns.set_txt(DOMAIN, &["some-site-verification=1", "v=spf1 include:spf.mail.example ~all"]);
    dns.set_cname("key1._domainkey.example.com", "key1.dkim.mail.example.");
    dns.set_txt("key2._domainkey.example.com", &["v=DKIM1;k=rsa;p=AAAA BBBB"]);
    dns.set_txt("_dmarc.example.com", &["v=DMARC1; p=reject"]);
    dns
}

async fn run(dns: &FakeDns) -> (Vec<Check>, Delivery) {
    let found = look_up(dns, DOMAIN, &needs()).await;
    (check(DOMAIN, &needs(), &found), delivery(&needs(), &found))
}

async fn one(dns: &FakeDns, purpose: Purpose) -> Check {
    run(dns).await.0.into_iter().find(|c| c.purpose == purpose).unwrap()
}

/// The SPF record suggested for a domain that has `existing`.
async fn spf_for(existing: &[&str]) -> (State, Vec<String>, usize) {
    let dns = complete();
    dns.set_txt(DOMAIN, existing);
    let c = one(&dns, Purpose::Spf).await;
    (c.state, c.set.into_iter().map(|r| r.value).collect(), c.remove.len())
}

#[tokio::test]
async fn a_complete_domain_needs_nothing() {
    let (checks, delivery) = run(&complete()).await;
    assert_eq!(checks.len(), 5);
    for c in checks {
        assert_eq!((c.state, c.set, c.remove), (State::Ok, vec![], vec![]), "{:?}", c.purpose);
    }
    assert_eq!(delivery, Delivery::Here);
}

#[tokio::test]
async fn an_empty_domain_gets_every_record() {
    let (checks, delivery) = run(&FakeDns::default()).await;
    assert!(checks.iter().all(|c| c.state == State::Missing && c.remove.is_empty()), "{checks:?}");
    let set: Vec<String> = checks
        .iter()
        .flat_map(|c| &c.set)
        .map(|r| format!("{} {} {}{}", r.name, r.kind, r.priority.map(|p| format!("{p} ")).unwrap_or_default(), r.value))
        .collect();
    assert_eq!(
        set,
        [
            "example.com MX 10 mx1.mail.example",
            "example.com MX 20 mx2.mail.example",
            "example.com TXT v=spf1 include:spf.mail.example ~all",
            "key1._domainkey.example.com CNAME key1.dkim.mail.example",
            "key2._domainkey.example.com TXT v=DKIM1; k=rsa; p=AAAABBBB",
            "_dmarc.example.com TXT v=DMARC1; p=none",
        ]
    );
    assert_eq!(delivery, Delivery::Nowhere);
}

/// "Missing" would make people add a second SPF record.
#[tokio::test]
async fn a_failed_lookup_is_unknown_and_advises_nothing() {
    let dns = complete();
    dns.set_failing(true);
    let (checks, delivery) = run(&dns).await;
    assert_eq!(checks.len(), 5);
    assert!(checks.iter().all(|c| c.state == State::Unknown && c.set.is_empty() && c.remove.is_empty()), "{checks:?}");
    assert_eq!(delivery, Delivery::Unknown);
}

#[tokio::test]
async fn mail_that_arrives_elsewhere_is_noticed() {
    let dns = complete();
    dns.set_mx(DOMAIN, &[(10, "old.example.")]);
    let (_, d) = run(&dns).await;
    assert_eq!(d, Delivery::Elsewhere);
    let c = one(&dns, Purpose::Receiving).await;
    assert_eq!((c.state, c.set.len()), (State::Wrong, 2));
    assert_eq!(c.remove[0].value, "old.example");

    // Both at once: some mail still goes to the old place.
    dns.set_mx(DOMAIN, &[(5, "old.example."), (10, "mx1.mail.example."), (20, "mx2.mail.example.")]);
    assert_eq!(run(&dns).await.1, Delivery::Elsewhere);
    let c = one(&dns, Purpose::Receiving).await;
    assert_eq!((c.state, c.set.len(), c.remove.len()), (State::Wrong, 0, 1));

    // "This domain takes no mail" (RFC 7505) has to go, but nothing is cut off.
    dns.set_mx(DOMAIN, &[(0, ".")]);
    assert_eq!(run(&dns).await.1, Delivery::Nowhere);
    let c = one(&dns, Purpose::Receiving).await;
    assert_eq!((c.state, c.remove[0].value.as_str()), (State::Wrong, "."));
}

#[tokio::test]
async fn an_existing_spf_record_is_merged() {
    let (state, set, removed) = spf_for(&["v=spf1 include:news.example ip4:192.0.2.1 -all"]).await;
    assert_eq!((state, removed), (State::Wrong, 1));
    assert_eq!(set, ["v=spf1 include:news.example ip4:192.0.2.1 include:spf.mail.example -all"]);

    // Two records: one that keeps every sender and the milder ending.
    let (state, set, removed) = spf_for(&["v=spf1 include:news.example -all", "v=spf1 include:spf.mail.example ~all"]).await;
    assert_eq!((state, removed), (State::Wrong, 2));
    assert_eq!(set, ["v=spf1 include:news.example include:spf.mail.example ~all"]);

    // A redirect only works without `all`.
    let (_, set, _) = spf_for(&["v=spf1 redirect=_spf.host.example"]).await;
    assert_eq!(set, ["v=spf1 include:spf.mail.example redirect=_spf.host.example"]);

    // Not reached after `all`.
    let (state, set, _) = spf_for(&["v=spf1 mx -all include:spf.mail.example"]).await;
    assert_eq!(state, State::Wrong);
    assert_eq!(set, ["v=spf1 mx include:spf.mail.example -all"]);
}

#[tokio::test]
async fn spf_is_compared_by_meaning() {
    assert_eq!(spf_for(&["V=SPF1 a +include:SPF.mail.example -all"]).await.0, State::Ok);
    // A neighbour's name isn't ours, and a forbidding term doesn't allow.
    assert_eq!(spf_for(&["v=spf1 include:spf.mail.example.org -all"]).await.0, State::Wrong);
    let (state, set, _) = spf_for(&["v=spf1 -include:spf.mail.example ~all"]).await;
    assert_eq!((state, set), (State::Wrong, vec!["v=spf1 include:spf.mail.example ~all".to_string()]));
    assert_eq!(spf_for(&["v=spf10 include:spf.mail.example -all"]).await.0, State::Missing);
}

#[tokio::test]
async fn a_wrong_dkim_key_is_replaced() {
    let dns = complete();
    dns.set_txt("key2._domainkey.example.com", &["v=DKIM1; p=OLD"]);
    dns.set_cname("key1._domainkey.example.com", "elsewhere.example.");
    let (checks, _) = run(&dns).await;
    let dkim: Vec<&Check> = checks.iter().filter(|c| c.purpose == Purpose::Dkim).collect();
    assert_eq!(dkim.len(), 2);
    assert!(dkim.iter().all(|c| c.state == State::Wrong && c.set.len() == 1 && c.remove.len() == 1), "{dkim:?}");
}

#[tokio::test]
async fn the_orgs_dmarc_policy_is_left_alone() {
    let dns = complete();
    dns.set_txt("_dmarc.example.com", &["v=DMARC1; p=none; rua=mailto:a@example.com"]);
    assert_eq!(one(&dns, Purpose::Dmarc).await.state, State::Ok);
    dns.set_txt("_dmarc.example.com", &["v=DMARC1; p=none", "v=DMARC1; p=reject"]);
    let c = one(&dns, Purpose::Dmarc).await;
    assert_eq!((c.state, c.set.len(), c.remove.len()), (State::Wrong, 0, 1));
}

#[test]
fn domains_are_normalized() {
    assert_eq!(normalize(" Example.COM. ").as_deref(), Some("example.com"));
    assert_eq!(normalize("bücher.de").as_deref(), Some("xn--bcher-kva.de"));
    for bad in ["", "localhost", "192.0.2.1", "a b.de", "https://example.com", "info@example.com", "-a.de", "a..de", "_dmarc.example.com"] {
        assert_eq!(normalize(bad), None, "{bad:?}");
    }
}

/// Against the real DNS: `cargo test -p tiny-mail-core --test domain -- --ignored`.
#[tokio::test]
#[ignore = "needs a network"]
async fn the_system_resolver_answers() {
    let dns = SystemDns::new().unwrap();
    let mx = dns.mx("gmail.com").await.unwrap();
    assert!(mx.iter().any(|(_, h)| h.ends_with("google.com.")), "{mx:?}");
    let txt = dns.txt("gmail.com").await.unwrap();
    assert!(txt.iter().any(|t| t.starts_with("v=spf1")), "{txt:?}");
    let cname = dns.cname("www.github.com").await.unwrap();
    assert_eq!(cname, ["github.com."]);
    assert_eq!(dns.mx("does-not-exist.invalid").await.unwrap(), []);
    assert_eq!(dns.cname("github.com").await.unwrap(), Vec::<String>::new());
    // The null MX.
    assert_eq!(dns.mx("example.com").await.unwrap(), [(0, ".".to_string())]);
}
