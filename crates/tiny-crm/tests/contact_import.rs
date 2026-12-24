//! Contact import from CSV (backlog "Contact import"): a German Excel
//! export (semicolons, Windows-1252) goes through upload → mapping and
//! preview → import; duplicates by email are skipped and reported, a
//! company-only row adds the company, and a second run adds nothing.

use tiny_crm_api::{CreateCompany, CreateContact};
use tiny_crm_client::TinyCrmClient;

const FILE: &str = "Vorname;Nachname;E-Mail-Adresse;Firma;Notizen;Schlagwörter\r\n\
Jürgen;Müller;juergen@mueller.example;Müller & Söhne;\"Kunde seit 2020; mag Kaffee\";VIP, Messe\r\n\
Jane;Roe;JANE@acme.example;Acme GmbH;;\r\n\
Max;Muster;keine-adresse;;;\r\n\
Erika;Muster;erika@muster.example;acme  gmbh;;\r\n\
Erika;Doppelt;Erika@Muster.example;;;\r\n\
;;;Nur Firma AG;;\r\n\
;;;;Notiz ohne Name;\r\n";

/// Excel on Windows: every character here is in Latin-1, which
/// Windows-1252 matches above 0x9F.
fn windows_1252(s: &str) -> Vec<u8> {
    s.chars().map(|c| u8::try_from(c as u32).expect("Latin-1")).collect()
}

#[tokio::test]
async fn imports_an_excel_export_once() {
    let path = std::env::temp_dir().join(format!("tiny-crm-import-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let pool = tiny_core::db::init_pool(&format!("sqlite:{}", path.display()), tiny_crm::migrator()).await.unwrap();
    let (addr, _server) = tiny_crm::spawn_ephemeral(
        pool,
        tiny_crm::projects::ProjectsLink::new("http://127.0.0.1:1"),
        tiny_crm::orders::OrdersLink::new("http://127.0.0.1:1"),
    )
    .await
    .unwrap();
    let base = format!("http://{addr}");
    let crm = TinyCrmClient::new(base.clone());
    let http = reqwest::Client::new();

    let acme = crm.create_company(&CreateCompany { name: "Acme GmbH".into() }).await.unwrap();
    crm.create_contact(&CreateContact {
        name: "Jane Roe".into(),
        company_id: Some(acme.id),
        email: "jane@acme.example".into(),
        phone: String::new(),
        notes: String::new(),
    })
    .await
    .unwrap();

    // The list pages link to the import.
    let contacts = http.get(format!("{base}/contacts")).send().await.unwrap().text().await.unwrap();
    assert!(contacts.contains("href=\"/contacts/import\""));

    // Upload: the encoding and separator are recognised, the German
    // headers mapped.
    let part = reqwest::multipart::Part::bytes(windows_1252(FILE)).file_name("kontakte.csv");
    let form = reqwest::multipart::Form::new().part("file", part);
    let page = http.post(format!("{base}/contacts/import")).multipart(form).send().await.unwrap();
    assert_eq!(page.status(), 200);
    let page = page.text().await.unwrap();
    assert!(page.contains("Windows-1252") && page.contains("semicolon"), "{page}");
    assert!(page.contains("Müller &amp; Söhne"));
    for (col, field) in [(0, "first_name"), (1, "last_name"), (2, "email"), (3, "company"), (4, "notes"), (5, "tags")] {
        let select = &page[page.find(&format!("name=\"col_{col}\"")).unwrap()..];
        let select = &select[..select.find("</select>").unwrap()];
        assert!(select.contains(&format!("value=\"{field}\" selected")), "col {col}: {select}");
    }
    // Two new contacts, two new companies (Acme is matched ignoring
    // case and spaces), four rows skipped with their reasons.
    assert!(page.contains("New contacts: 2 · new companies: 2 · skipped rows: 4"), "{page}");
    assert!(page.contains("JANE@acme.example is already in the CRM (Jane Roe)"));
    assert!(page.contains("Erika@Muster.example is already in row 5"));
    assert!(page.contains("not a valid email") || page.contains("keine-adresse"));
    assert!(page.contains("no name"));
    assert!(page.contains("Import 2 contacts"));

    // The mapping form as the browser sends it.
    let mut fields: Vec<(String, String)> = vec![("data".into(), FILE.into()), ("delimiter".into(), "semicolon".into())];
    for (i, f) in ["first_name", "last_name", "email", "company", "notes", "tags"].iter().enumerate() {
        fields.push((format!("col_{i}"), f.to_string()));
    }

    // A field set twice is refused before anything is written.
    let mut twice = fields.clone();
    twice[3].1 = "email".into();
    let page = http.post(format!("{base}/contacts/import/run")).form(&twice).send().await.unwrap().text().await.unwrap();
    assert!(page.contains("Two columns are set to “Email”"), "{page}");
    assert_eq!(crm.list_contacts().await.unwrap().len(), 1);

    let done = http.post(format!("{base}/contacts/import/run")).form(&fields).send().await.unwrap().text().await.unwrap();
    assert!(done.contains("Added contacts: 2 · added companies: 2 · skipped rows: 4"), "{done}");

    let contacts = crm.list_contacts().await.unwrap();
    assert_eq!(contacts.len(), 3);
    let juergen = contacts.iter().find(|c| c.name == "Jürgen Müller").unwrap();
    assert_eq!(juergen.company_name.as_deref(), Some("Müller & Söhne"));
    assert_eq!(juergen.notes, "Kunde seit 2020; mag Kaffee");
    let juergen = crm.get_contact(juergen.id).await.unwrap();
    assert_eq!(juergen.tags, vec!["Messe", "VIP"]);
    let erika = contacts.iter().find(|c| c.name == "Erika Muster").unwrap();
    assert_eq!(erika.company_id, Some(acme.id));
    let mut companies: Vec<String> = crm.list_companies().await.unwrap().into_iter().map(|c| c.name).collect();
    companies.sort();
    assert_eq!(companies, vec!["Acme GmbH", "Müller & Söhne", "Nur Firma AG"]);

    // The same file again: every contact is a duplicate now, no company
    // is new.
    let again = http.post(format!("{base}/contacts/import/run")).form(&fields).send().await.unwrap().text().await.unwrap();
    assert!(again.contains("Added contacts: 0 · added companies: 0 · skipped rows: 6"), "{again}");
    assert_eq!(crm.list_contacts().await.unwrap().len(), 3);
    assert_eq!(crm.list_companies().await.unwrap().len(), 3);

    // German UI, and an empty upload is refused on the upload page.
    let form = reqwest::multipart::Form::new().part("file", reqwest::multipart::Part::bytes(Vec::new()).file_name("leer.csv"));
    let page = http
        .post(format!("{base}/contacts/import"))
        .header("accept-language", "de")
        .multipart(form)
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(page.contains("Wähle zuerst eine Datei."), "{page}");
}
