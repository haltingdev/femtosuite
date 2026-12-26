//! Mail providers whose records we know (plan mail.md, M2): plain data,
//! no code per provider. No provider is the default (ADR 72), and any
//! other works through [`OTHER_PROVIDER`].
//!
//! A provider belongs here when it gives people IMAP and SMTP on their
//! own domain, and its own help pages state the records. Values were
//! compared with those pages and with DNS on 2026-12-26. A value that
//! differs per domain and can't be derived is asked for, never guessed.

use tiny_mail_api::{MailServer, Provider, Setup, OTHER_PROVIDER};
use tiny_mail_core::domain::{DkimRecord, DkimValue, Requirements};

/// Host, port, `tls` or `starttls`.
type Server = (&'static str, u16, &'static str);
type Mx = &'static [(u16, &'static str)];

pub struct Preset {
    pub id: &'static str,
    pub name: &'static str,
    /// The sets of MX records that work, the recommended one first.
    /// Empty: they differ per domain.
    mx: &'static [Mx],
    spf: &'static [&'static str],
    /// Name and CNAME target; `{domain}` is the org's domain. Empty:
    /// they differ per domain.
    dkim: &'static [(&'static str, &'static str)],
    imap: Server,
    smtp: Server,
}

pub const PRESETS: &[Preset] = &[
    // fastmail.com/help/articles/360060591153 and 1500000278342
    Preset {
        id: "fastmail",
        name: "Fastmail",
        mx: &[&[(10, "in1-smtp.messagingengine.com"), (20, "in2-smtp.messagingengine.com")]],
        spf: &["include:spf.messagingengine.com"],
        dkim: &[
            ("fm1._domainkey", "fm1.{domain}.dkim.fmhosted.com"),
            ("fm2._domainkey", "fm2.{domain}.dkim.fmhosted.com"),
            ("fm3._domainkey", "fm3.{domain}.dkim.fmhosted.com"),
        ],
        imap: ("imap.fastmail.com", 993, "tls"),
        smtp: ("smtp.fastmail.com", 465, "tls"),
    },
    // knowledge.workspace.google.com: set-up-mx-records, set-up-spf,
    // set-up-dkim (a key per domain, from the admin console). The five
    // older hosts are still supported for accounts from before 2023.
    Preset {
        id: "google",
        name: "Google Workspace",
        mx: &[
            &[(1, "smtp.google.com")],
            &[
                (1, "aspmx.l.google.com"),
                (5, "alt1.aspmx.l.google.com"),
                (5, "alt2.aspmx.l.google.com"),
                (10, "alt3.aspmx.l.google.com"),
                (10, "alt4.aspmx.l.google.com"),
            ],
        ],
        spf: &["include:_spf.google.com"],
        dkim: &[],
        imap: ("imap.gmail.com", 993, "tls"),
        smtp: ("smtp.gmail.com", 465, "tls"),
    },
    // infomaniak.com/en/support/faq: 1775 (MX, SPF), 2692 (DKIM, from
    // its manager), 468 (IMAP, SMTP). It names no MX priority; 5 is what
    // its own domains use.
    Preset {
        id: "infomaniak",
        name: "Infomaniak",
        mx: &[&[(5, "mta-gw.infomaniak.ch")]],
        spf: &["include:spf.infomaniak.ch"],
        dkim: &[],
        imap: ("mail.infomaniak.com", 993, "tls"),
        smtp: ("mail.infomaniak.com", 465, "tls"),
    },
    // ionos.de/hilfe: MX, SPF and DKIM for domains with DNS elsewhere.
    // Its page names no priorities; both servers are equal.
    Preset {
        id: "ionos",
        name: "IONOS (DE)",
        mx: &[&[(10, "mx00.ionos.de"), (10, "mx01.ionos.de")], &[(10, "mx00.kundenserver.de"), (10, "mx01.kundenserver.de")]],
        spf: &["include:_spf-eu.ionos.com"],
        dkim: &[
            ("s1-ionos._domainkey", "s1.dkim.ionos.com"),
            ("s2-ionos._domainkey", "s2.dkim.ionos.com"),
            ("s42582890._domainkey", "s42582890.dkim.ionos.com"),
        ],
        imap: ("imap.ionos.de", 993, "tls"),
        smtp: ("smtp.ionos.de", 465, "tls"),
    },
    // kb.mailbox.org: custom-domains, spf-dkim-and-dmarc, e-mail-configuration
    Preset {
        id: "mailbox-org",
        name: "mailbox.org",
        mx: &[&[(10, "mxext1.mailbox.org"), (10, "mxext2.mailbox.org"), (10, "mxext3.mailbox.org"), (10, "mxext4.mailbox.org")]],
        spf: &["include:mailbox.org"],
        dkim: &[
            ("mbo0001._domainkey", "mbo0001._domainkey.mailbox.org"),
            ("mbo0002._domainkey", "mbo0002._domainkey.mailbox.org"),
            ("mbo0003._domainkey", "mbo0003._domainkey.mailbox.org"),
            ("mbo0004._domainkey", "mbo0004._domainkey.mailbox.org"),
        ],
        imap: ("imap.mailbox.org", 993, "tls"),
        smtp: ("smtp.mailbox.org", 465, "tls"),
    },
    // learn.microsoft.com: external-domain-name-system-records,
    // email-authentication-dkim-configure. MX and DKIM targets hold a
    // token of the tenant, so the org copies them from its admin centre.
    Preset {
        id: "microsoft",
        name: "Microsoft 365",
        mx: &[],
        spf: &["include:spf.protection.outlook.com"],
        dkim: &[],
        imap: ("outlook.office365.com", 993, "tls"),
        smtp: ("smtp.office365.com", 587, "starttls"),
    },
];

pub fn find(id: &str) -> Option<&'static Preset> {
    PRESETS.iter().find(|p| p.id == id)
}

/// What the org has to enter for a provider: `mx`, `spf`, `dkim`.
/// `None` for an id nobody knows.
pub fn asks(provider: &str) -> Option<Vec<&'static str>> {
    if provider == OTHER_PROVIDER {
        return Some(vec!["mx", "spf", "dkim"]);
    }
    let p = find(provider)?;
    let missing = [("mx", p.mx.is_empty()), ("spf", p.spf.is_empty()), ("dkim", p.dkim.is_empty())];
    Some(missing.into_iter().filter(|(_, m)| *m).map(|(k, _)| k).collect())
}

/// Every preset as the API shows it, by name.
pub fn list() -> Vec<Provider> {
    let server = |(host, port, security): Server| Some(MailServer { host: host.into(), port, security: security.into() });
    PRESETS
        .iter()
        .map(|p| Provider {
            id: p.id.into(),
            name: p.name.into(),
            asks: asks(p.id).unwrap_or_default().into_iter().map(String::from).collect(),
            imap: server(p.imap),
            smtp: server(p.smtp),
        })
        .collect()
}

/// What `domain` needs, from the preset and what the org entered. A
/// provider may accept several sets of mail servers; `mx_found` picks
/// the one the domain already uses.
pub fn requirements(domain: &str, setup: &Setup, mx_found: &[(u16, String)]) -> Requirements {
    let own_dkim = |d: &tiny_mail_api::DkimRecord| DkimRecord {
        name: d.name.clone(),
        value: if d.kind == "cname" { DkimValue::Cname(d.value.clone()) } else { DkimValue::Txt(d.value.clone()) },
    };
    let mut needs = Requirements {
        mx: setup.mx.iter().map(|m| (m.priority, m.host.clone())).collect(),
        spf: setup.spf.clone(),
        dkim: setup.dkim.iter().map(own_dkim).collect(),
    };
    let Some(preset) = find(&setup.provider) else { return needs };
    let in_use = |set: &&Mx| set.iter().any(|(_, h)| mx_found.iter().any(|(_, f)| f.trim_end_matches('.').eq_ignore_ascii_case(h)));
    if let Some(set) = preset.mx.iter().find(in_use).or(preset.mx.first()) {
        needs.mx = set.iter().map(|(p, h)| (*p, h.to_string())).collect();
    }
    if !preset.spf.is_empty() {
        needs.spf = preset.spf.iter().map(|s| s.to_string()).collect();
    }
    if !preset.dkim.is_empty() {
        needs.dkim = preset
            .dkim
            .iter()
            .map(|(name, target)| DkimRecord { name: name.to_string(), value: DkimValue::Cname(target.replace("{domain}", domain)) })
            .collect();
    }
    needs
}

#[cfg(test)]
mod tests {
    use super::*;
    use tiny_mail_core::domain::normalize;

    fn setup(provider: &str) -> Setup {
        Setup { provider: provider.into(), ..Default::default() }
    }

    /// Typos in the data would send people to their registrar for nothing.
    #[test]
    fn presets_are_well_formed() {
        let mut ids = std::collections::BTreeSet::new();
        for p in PRESETS {
            assert!(ids.insert(p.id) && p.id != OTHER_PROVIDER, "{}", p.id);
            for host in p.mx.iter().flat_map(|set| set.iter().map(|(_, h)| *h)).chain([p.imap.0, p.smtp.0]) {
                assert_eq!(normalize(host).as_deref(), Some(host), "{}", p.id);
            }
            assert!(p.mx.iter().all(|set| !set.is_empty()));
            for term in p.spf {
                assert!(term.starts_with("include:"), "{}: {term}", p.id);
            }
            for (name, target) in p.dkim {
                assert!(name.ends_with("._domainkey") && *name == name.to_lowercase() && !target.ends_with('.'), "{}: {name}", p.id);
            }
            assert!(matches!((p.imap.2, p.smtp.2), ("tls", "tls" | "starttls")));
        }
        let names: Vec<_> = PRESETS.iter().map(|p| p.name.to_lowercase()).collect();
        assert!(names.is_sorted(), "by name, so none comes first for another reason: {names:?}");
    }

    #[test]
    fn what_differs_per_domain_is_asked() {
        assert_eq!(asks("fastmail"), Some(vec![]));
        assert_eq!(asks("google"), Some(vec!["dkim"]));
        assert_eq!(asks("infomaniak"), Some(vec!["dkim"]));
        assert_eq!(asks("microsoft"), Some(vec!["mx", "dkim"]));
        assert_eq!(asks("other"), Some(vec!["mx", "spf", "dkim"]));
        assert_eq!(asks("nobody"), None);
    }

    #[test]
    fn the_domain_goes_into_the_records() {
        let needs = requirements("example.com", &setup("fastmail"), &[]);
        assert_eq!(needs.dkim[0].value, DkimValue::Cname("fm1.example.com.dkim.fmhosted.com".into()));
    }

    #[test]
    fn an_older_set_of_servers_stays_right() {
        let hosts = |found: &[(u16, String)]| requirements("example.com", &setup("google"), found).mx.len();
        assert_eq!(hosts(&[]), 1);
        assert_eq!(hosts(&[(10, "mx.elsewhere.example".into())]), 1);
        assert_eq!(hosts(&[(1, "ASPMX.L.GOOGLE.COM.".into())]), 5);
    }
}
