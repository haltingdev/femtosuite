//! Marketing consent (plan integrations.md, step 2): status with proof
//! and history, one answer per email address, an unsubscribe that only a
//! person can undo, the list filter, and the CSV import (G7).

use sqlx::SqlitePool;
use tiny_crm::consent::{self, ConsentError, Origin};
use tiny_crm::mail::outbox::Author;
use tiny_crm_api::{CreateContact, SetConsent, UpdateContact};
use tiny_crm_client::TinyCrmClient;

async fn boot(name: &str) -> (SqlitePool, String, TinyCrmClient) {
    let path = std::env::temp_dir().join(format!("tiny-crm-consent-{name}-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let pool = tiny_core::db::init_pool(&format!("sqlite:{}", path.display()), tiny_crm::migrator()).await.unwrap();
    let (addr, _server) = tiny_crm::spawn_ephemeral(
        pool.clone(),
        tiny_crm::projects::ProjectsLink::new("http://127.0.0.1:1"),
        tiny_crm::orders::OrdersLink::new("http://127.0.0.1:1"),
    )
    .await
    .unwrap();
    let base = format!("http://{addr}");
    (pool, base.clone(), TinyCrmClient::new(base))
}

fn contact(name: &str, email: &str) -> CreateContact {
    CreateContact { name: name.into(), company_id: None, email: email.into(), phone: String::new(), notes: String::new() }
}

fn change(status: &str, source: &str, on: Option<&str>) -> SetConsent {
    SetConsent { status: status.into(), source: source.into(), happened_on: on.map(str::to_string) }
}

fn code(e: ConsentError) -> &'static str {
    match e {
        ConsentError::Invalid(e) => e.code,
        ConsentError::Db(e) => panic!("{e}"),
    }
}

async fn status(crm: &TinyCrmClient, id: i64) -> String {
    crm.get_contact(id).await.unwrap().marketing_consent
}

#[tokio::test]
async fn a_change_keeps_its_proof_and_an_unsubscribe_stays() {
    let (pool, _base, crm) = boot("rules").await;
    let ada = crm.create_contact(&contact("Ada", "ada@example.com")).await.unwrap();
    assert_eq!(ada.marketing_consent, "unknown");
    let twin = crm.create_contact(&contact("Ada (work)", " ADA@example.com")).await.unwrap().id;
    let other = crm.create_contact(&contact("Bob", "bob@example.com")).await.unwrap().id;
    let ada = ada.id;

    // Refused: no source, a made-up or future date, no address.
    assert!(crm.set_consent(ada, &change("agreed", " ", None)).await.is_err());
    for (on, want) in
        [("2026-02-30", "consent-date-invalid"), ("31.12.2025", "consent-date-invalid"), ("2999-01-01", "consent-date-future")]
    {
        assert_eq!(consent::checked(&change("agreed", "Fair", Some(on))).unwrap_err().code, want);
    }
    let nobody = crm.create_contact(&contact("No mail", "")).await.unwrap().id;
    let by = Author::named("Mia");
    let e = consent::set(&pool, nobody, &change("agreed", "Fair", None), &by, Origin::Person).await.unwrap_err();
    assert_eq!(code(e), "consent-email-required");
    assert!(crm.list_consent_events(ada).await.unwrap().is_empty());

    // Agreed, with proof, for both contacts with the address only.
    let c = crm.set_consent(ada, &change("agreed", " Trade fair ", Some("2026-05-04"))).await.unwrap();
    assert_eq!(c.marketing_consent, "agreed");
    assert_eq!((status(&crm, twin).await.as_str(), status(&crm, other).await.as_str()), ("agreed", "unknown"));
    let events = crm.list_consent_events(ada).await.unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!((events[0].source.as_str(), events[0].happened_on.as_deref()), ("Trade fair", Some("2026-05-04")));
    assert_eq!((events[0].email.as_str(), events[0].origin.as_str()), ("ada@example.com", "manual"));

    // Unsubscribed through the twin reaches both; neither "unknown",
    // another app nor an import undoes it. A person can, with a source.
    crm.set_consent(twin, &change("unsubscribed", "", None)).await.unwrap();
    assert_eq!(status(&crm, ada).await, "unsubscribed");
    let agreed = change("agreed", "Import", None);
    for (input, origin, want) in [
        (change("unknown", "", None), Origin::Person, "consent-unsubscribe-stays"),
        (agreed.clone(), Origin::App, "consent-person-required"),
        (agreed.clone(), Origin::Import, "consent-person-required"),
    ] {
        assert_eq!(code(consent::set(&pool, ada, &input, &by, origin).await.unwrap_err()), want);
    }
    assert_eq!(consent::set(&pool, ada, &change("agreed", "Phone call", None), &by, Origin::Person).await.unwrap(), 2);
    let history: Vec<String> = crm.list_consent_events(ada).await.unwrap().into_iter().map(|e| e.status).collect();
    assert_eq!(history, ["agreed", "unsubscribed", "agreed"]);

    // The history can't be rewritten, and goes with the contact.
    assert!(sqlx::query("UPDATE contact_consent_events SET source = 'x'").execute(&pool).await.is_err());
    crm.delete_contact(twin).await.unwrap();
    let left: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM contact_consent_events WHERE contact_id = ?").bind(twin).fetch_one(&pool).await.unwrap();
    assert_eq!(left, 0);
}

#[tokio::test]
async fn an_address_brings_its_consent_along() {
    let (pool, _base, crm) = boot("address").await;
    let ada = crm.create_contact(&contact("Ada", "ada@example.com")).await.unwrap().id;
    crm.set_consent(ada, &change("unsubscribed", "Mail reply", None)).await.unwrap();

    // A new contact with the address, through the API or a plain insert
    // (as mail ingest does), is unsubscribed from the start.
    let new = crm.create_contact(&contact("Ada again", "Ada@Example.com")).await.unwrap();
    assert_eq!(new.marketing_consent, "unsubscribed");
    let events = crm.list_consent_events(new.id).await.unwrap();
    assert_eq!((events.len(), events[0].origin.as_str(), events[0].source.as_str()), (1, "address", "Mail reply"));
    let raw = sqlx::query("INSERT INTO contacts (name, email) VALUES ('Raw', 'ada@example.com')").execute(&pool).await.unwrap();
    assert_eq!(status(&crm, raw.last_insert_rowid()).await, "unsubscribed");

    // So is one that agreed under another address and moves to this one.
    let bob = crm.create_contact(&contact("Bob", "bob@example.com")).await.unwrap().id;
    crm.set_consent(bob, &change("agreed", "Fair", None)).await.unwrap();
    let mut update = UpdateContact::from(&crm.get_contact(bob).await.unwrap());
    update.phone = "123".into();
    crm.update_contact(bob, &update).await.unwrap();
    assert_eq!(status(&crm, bob).await, "agreed");
    update.email = "ada@example.com".into();
    crm.update_contact(bob, &update).await.unwrap();
    assert_eq!(status(&crm, bob).await, "unsubscribed");
}

#[tokio::test]
async fn contact_page_and_list_filter() {
    let (_pool, base, crm) = boot("web").await;
    let http = reqwest::Client::new();
    let ada = crm.create_contact(&contact("Ada", "ada@example.com")).await.unwrap().id;
    crm.create_contact(&contact("Bob", "bob@example.com")).await.unwrap();
    let text = |r: reqwest::RequestBuilder| async move { r.send().await.unwrap().text().await.unwrap() };

    let post = |fields: &[(&str, &str)]| http.post(format!("{base}/contacts/{ada}/consent")).form(fields);
    let page = text(post(&[("status", "agreed"), ("source", ""), ("happened_on", "")])).await;
    assert!(page.contains("needs a source"), "{page}");
    let page = text(post(&[("status", "agreed"), ("source", "Fair <2026>"), ("happened_on", "2026-05-04")])).await;
    assert!(page.contains("has been saved") && page.contains("Fair &lt;2026&gt;") && page.contains("2026-05-04"), "{page}");

    let agreed = text(http.get(format!("{base}/contacts?consent=agreed"))).await;
    assert!(agreed.contains(">Ada<") && !agreed.contains(">Bob<"), "{agreed}");
    assert!(agreed.contains("value=\"agreed\" selected"));
    let none = text(http.get(format!("{base}/contacts?consent=unsubscribed"))).await;
    assert!(none.contains("No contacts match this filter."));

    // The same filter over REST; a wrong value is refused there.
    let api = |c: &str| http.get(format!("{base}/api/v1/contacts?consent={c}"));
    let list: Vec<serde_json::Value> = api("unknown").send().await.unwrap().json().await.unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["name"], "Bob");
    assert_eq!(api("yes").send().await.unwrap().status(), 400);
}

const FILE: &str = "Name,Email,Newsletter\n\
Ann,ann@example.com,yes\n\
Ben,ben@example.com,no\n\
Cem,cem@example.com,yes\n\
Cem again,CEM@example.com,opt-out\n\
Dee,dee@example.com,maybe\n\
Eve,,yes\n\
Old,old@example.com,unsubscribed\n\
Gone,gone@example.com,yes\n";

#[tokio::test]
async fn import_sets_only_what_a_person_said() {
    let (_pool, base, crm) = boot("import").await;
    let http = reqwest::Client::new();
    let old = crm.create_contact(&contact("Old", "old@example.com")).await.unwrap().id;
    crm.set_consent(old, &change("agreed", "Fair", None)).await.unwrap();
    let gone = crm.create_contact(&contact("Gone", "gone@example.com")).await.unwrap().id;
    crm.set_consent(gone, &change("unsubscribed", "", None)).await.unwrap();
    let run = |data: &str, newsletter: &str, extra: &[(&str, &str)]| {
        let f: Vec<(String, String)> =
            [("data", data), ("delimiter", "comma"), ("col_0", "name"), ("col_1", "email"), ("col_2", newsletter)]
                .iter()
                .chain(extra)
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect();
        let r = http.post(format!("{base}/contacts/import/run")).form(&f);
        async move { r.send().await.unwrap().text().await.unwrap() }
    };

    // Agreed rows without a source, or both ways at once: nothing is
    // written.
    let page = run(FILE, "consent", &[]).await;
    assert!(page.contains("needs a source"), "{page}");
    let page = run(FILE, "consent", &[("consent_all", "1"), ("consent_source", "Old tool")]).await;
    assert!(page.contains("not both"), "{page}");
    assert_eq!(crm.list_contacts().await.unwrap().len(), 2);

    let form = [
        ("data", FILE),
        ("delimiter", "comma"),
        ("col_0", "name"),
        ("col_1", "email"),
        ("col_2", "consent"),
        ("consent_source", "Old tool"),
    ];
    let preview = http.post(format!("{base}/contacts/import/preview")).form(&form).send().await.unwrap().text().await.unwrap();
    assert!(preview.contains("left as unknown: maybe"), "{preview}");
    assert!(preview.contains("1 agreed · 1 unsubscribed · 1 existing"), "{preview}");

    let done = run(FILE, "consent", &[("consent_source", "Old tool"), ("consent_date", "2025-01-31")]).await;
    assert!(done.contains("1 agreed · 1 unsubscribed · 1 existing"), "{done}");
    let all = crm.list_contacts().await.unwrap();
    let of = |name: &str| all.iter().find(|c| c.name == name).unwrap();
    for (name, want) in [
        ("Ann", "agreed"),
        ("Ben", "unknown"),
        ("Cem", "unsubscribed"), // the later row with the address says so
        ("Dee", "unknown"),
        ("Eve", "unknown"),      // no address, nothing to agree to
        ("Old", "unsubscribed"), // the file's unsubscribe wins
        ("Gone", "unsubscribed"),
    ] {
        assert_eq!(of(name).marketing_consent, want, "{name}");
    }
    let e = &crm.list_consent_events(of("Ann").id).await.unwrap()[0];
    assert_eq!((e.source.as_str(), e.happened_on.as_deref(), e.origin.as_str()), ("Old tool", Some("2025-01-31"), "import"));

    // Without a word about consent nobody agreed; with the box, everyone
    // new has.
    run("Name,Email,Newsletter\nFay,fay@example.com,yes\n", "ignore", &[]).await;
    run("Name,Email,Newsletter\nGus,gus@example.com,\n", "ignore", &[("consent_all", "1"), ("consent_source", "Event list")]).await;
    let all = crm.list_contacts().await.unwrap();
    let of = |name: &str| all.iter().find(|c| c.name == name).unwrap().marketing_consent.clone();
    assert_eq!((of("Fay").as_str(), of("Gus").as_str()), ("unknown", "agreed"));
}
