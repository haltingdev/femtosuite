//! The deal edit form must round-trip: saving it unchanged succeeds, and
//! a bad amount comes back as the form with an error (HTTP 200), not as a
//! 400 the HTMX modal would silently drop.

use tiny_crm_client::api::CreateDeal;
use tiny_crm_client::TinyCrmClient;

#[tokio::test]
async fn deal_edit_form_round_trips_and_reports_bad_amounts() {
    let path = std::env::temp_dir().join(format!("tiny-crm-deal-edit-{}.db", std::process::id()));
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
    let deal = crm
        .create_deal(&CreateDeal {
            title: "Relaunch".into(),
            contact_id: None,
            value_cents: 480000,
            currency: "EUR".into(),
            stage: "lead".into(),
        })
        .await
        .unwrap();

    let http = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
    let form = http.get(format!("http://{addr}/deals/{}/edit", deal.id)).send().await.unwrap().text().await.unwrap();
    assert!(form.contains("value=\"4800.00\""), "prefilled as a plain decimal");

    let save = |value: &'static str| {
        let http = http.clone();
        async move {
            http.post(format!("http://{addr}/deals/{}/edit", deal.id))
                .header("HX-Request", "true")
                .header("content-type", "application/x-www-form-urlencoded")
                .body(format!("title=Relaunch&contact_id=&value={}&stage=lead&next=%2Fdeals", tiny_core::web::urlencode(value)))
                .send()
                .await
                .unwrap()
        }
    };
    let unchanged = save("4800.00").await;
    assert!(unchanged.status().is_success() || unchanged.status().is_redirection(), "{}", unchanged.status());
    assert_eq!(crm.list_deals_by_ids(&[deal.id]).await.unwrap()[0].value_cents, 480000);

    let bad = save("$48").await;
    assert_eq!(bad.status(), 200);
    assert!(bad.text().await.unwrap().contains("not an amount"));
    let _ = std::fs::remove_file(&path);
}
