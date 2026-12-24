//! The "Add …" forms (ADR 7 amendment): `GET /{entity}/new` renders the
//! form as a modal for HTMX and as a page without it; `POST` creates the
//! record and redirects, or re-renders the form with the error (HTTP 200
//! so the modal shows it) and keeps what the user typed.

use tiny_crm_client::TinyCrmClient;

#[tokio::test]
async fn add_forms_render_create_and_report_errors() {
    let path = std::env::temp_dir().join(format!("tiny-crm-add-forms-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let pool = tiny_core::db::init_pool(&format!("sqlite:{}", path.display()), tiny_crm::migrator()).await.unwrap();
    let (addr, _server) = tiny_crm::spawn_ephemeral(
        pool,
        tiny_crm::projects::ProjectsLink::new("http://127.0.0.1:1"),
        tiny_crm::orders::OrdersLink::new("http://127.0.0.1:1"),
    )
    .await
    .unwrap();
    let crm = TinyCrmClient::new(format!("http://{addr}"));
    let http = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
    let base = format!("http://{addr}");

    // Modal for HTMX, full page without.
    let modal = http.get(format!("{base}/deals/new")).header("HX-Request", "true").send().await.unwrap().text().await.unwrap();
    assert!(modal.contains("modal-card") && modal.contains("New deal"));
    assert!(!modal.contains("<html"));
    let page = http.get(format!("{base}/deals/new")).send().await.unwrap().text().await.unwrap();
    assert!(page.contains("<html") && page.contains("action=\"/deals/new\""));

    let post = |path: &str, body: String, htmx: bool| {
        let http = http.clone();
        let url = format!("{base}{path}");
        async move {
            let mut req = http.post(url).header("content-type", "application/x-www-form-urlencoded").body(body);
            if htmx {
                req = req.header("HX-Request", "true");
            }
            req.send().await.unwrap()
        }
    };

    // Bad amount: the form comes back with the error and the typed title.
    let bad = post("/deals/new", "title=Relaunch&contact_id=&value=%2448&stage=lead&next=%2Fdeals".into(), true).await;
    assert_eq!(bad.status(), 200);
    let body = bad.text().await.unwrap();
    assert!(body.contains("not an amount") && body.contains("value=\"Relaunch\""));

    // Success: HTMX gets HX-Redirect, plain posts a 303.
    let ok = post("/deals/new", "title=Relaunch&contact_id=&value=1200&stage=lead&next=%2Fdeals".into(), true).await;
    assert_eq!(ok.headers().get("hx-redirect").unwrap(), "/deals");
    let ok = post("/companies/new", "name=Acme&next=%2Fcompanies".into(), false).await;
    assert_eq!(ok.status(), 303);
    let ok = post("/contacts/new", "name=Jane&company_id=&email=jane%40acme.example&phone=&notes=&next=%2Fcontacts".into(), false).await;
    assert_eq!(ok.status(), 303);
    let ok = post("/tickets/new", "subject=Help&contact_id=&next=%2Ftickets".into(), false).await;
    assert_eq!(ok.status(), 303);

    assert_eq!(crm.list_deals().await.unwrap().len(), 1);
    assert_eq!(crm.list_companies().await.unwrap()[0].name, "Acme");

    // Companies are editable again (the inline cell was their only edit).
    let company = crm.list_companies().await.unwrap()[0].id;
    let ok = post(&format!("/companies/{company}/edit"), "name=Acme+GmbH&next=%2Fcompanies".into(), false).await;
    assert_eq!(ok.status(), 303);
    assert_eq!(crm.list_companies().await.unwrap()[0].name, "Acme GmbH");

    // The list pages no longer carry a create form.
    let list = http.get(format!("{base}/deals")).send().await.unwrap().text().await.unwrap();
    assert!(!list.contains("<form class=\"box\"") && list.contains("href=\"/deals/new"));

    // REST API: a validation failure returns 400 with the stable code
    // next to the English message (i18n plan step 5).
    let api = http
        .post(format!("{base}/api/v1/companies"))
        .header("content-type", "application/json")
        .body(r#"{"name": "  "}"#)
        .send()
        .await
        .unwrap();
    assert_eq!(api.status(), 400);
    let body = api.text().await.unwrap();
    assert!(body.contains("\"code\":\"name-required\""), "{body}");
    assert!(body.contains("\"error\":\"Name must not be empty\""), "{body}");

    let _ = std::fs::remove_file(&path);
}
