//! A deal and its quotes (plan quotes.md, step 3): the call that sets
//! only the stage, and the "Quotes" panel from tiny-orders, which here
//! is a small fake.

use axum::extract::{Query, State};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use tiny_crm_client::api::{CreateDeal, SetDealStage};
use tiny_crm_client::TinyCrmClient;

type Asked = Arc<Mutex<Vec<Value>>>;

async fn fake_orders(asked: Asked) -> String {
    use axum::routing::get;
    async fn quotes(State(asked): State<Asked>, Query(q): Query<Value>) -> axum::Json<Value> {
        asked.lock().unwrap().push(q.clone());
        if q["crm_deal_id"] != "1" {
            return axum::Json(json!([]));
        }
        let quote = |id: i64, number: &str, status: &str, expired: bool| {
            json!({"id": id, "number": number, "version": 1, "replaces_id": null, "status": status, "title": "Relaunch",
                   "crm_company_id": null, "crm_contact_id": null, "currency": "EUR", "tax_case": "standard", "valid_until": null,
                   "text_before": "", "text_after": "", "net_cents": 100_000, "tax_cents": 19_000, "amount_cents": 119_000,
                   "finalised_on": null, "created_by": "", "created_at": "", "display_number": number, "expired": expired,
                   "company_name": null, "contact_name": null})
        };
        axum::Json(json!([
            quote(3, "AN-2026-0002-2", "open", true),
            quote(2, "AN-2026-0002", "replaced", false),
            quote(1, "AN-2026-0001", "accepted", false)
        ]))
    }
    let app = axum::Router::new()
        .route("/api/v1/health", get(|| async { axum::Json(tiny_core::health::HealthResponse::ok("tiny-orders")) }))
        .route("/api/v1/quotes", get(quotes))
        .with_state(asked);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    format!("http://{addr}")
}

async fn crm(tag: &str, orders: &str) -> (String, TinyCrmClient, std::path::PathBuf) {
    let path = std::env::temp_dir().join(format!("tiny-crm-deal-quotes-{tag}-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let pool = tiny_core::db::init_pool(&format!("sqlite:{}", path.display()), tiny_crm::migrator()).await.unwrap();
    let (addr, _server) = tiny_crm::spawn_ephemeral(
        pool,
        tiny_crm::projects::ProjectsLink::new("http://127.0.0.1:1"),
        tiny_crm::orders::OrdersLink::new(orders),
    )
    .await
    .unwrap();
    let base = format!("http://{addr}");
    (base.clone(), TinyCrmClient::new(base), path)
}

fn deal(title: &str) -> CreateDeal {
    CreateDeal { title: title.into(), contact_id: None, value_cents: 480_000, currency: "EUR".into(), stage: "lead".into() }
}

#[tokio::test]
async fn only_the_stage_is_set() {
    let (_, crm, path) = crm("stage", "http://127.0.0.1:1").await;
    let id = crm.create_deal(&deal("Relaunch")).await.unwrap().id;
    let early = || vec!["lead".to_string(), "qualified".to_string()];

    let d = crm.set_deal_stage(id, &SetDealStage { stage: "proposal".into(), only_from: early() }).await.unwrap();
    assert_eq!((d.stage.as_str(), d.title.as_str(), d.value_cents), ("proposal", "Relaunch", 480_000));
    let d = crm.set_deal_stage(id, &SetDealStage { stage: "won".into(), only_from: vec![] }).await.unwrap();
    assert_eq!(d.stage, "won");
    // Further along than the caller expects: it stays.
    let d = crm.set_deal_stage(id, &SetDealStage { stage: "proposal".into(), only_from: early() }).await.unwrap();
    assert_eq!(d.stage, "won");

    let status = |r: Result<_, tiny_core::http::ApiError>| match r {
        Err(tiny_core::http::ApiError::Status { status, .. }) => status,
        other => panic!("expected an error status, got {:?}", other.map(|d: tiny_crm_client::api::Deal| d.stage)),
    };
    assert_eq!(status(crm.set_deal_stage(id, &SetDealStage { stage: "sold".into(), only_from: vec![] }).await), 400);
    assert_eq!(status(crm.set_deal_stage(id, &SetDealStage { stage: "won".into(), only_from: vec!["x".into()] }).await), 400);
    assert_eq!(status(crm.set_deal_stage(99, &SetDealStage { stage: "won".into(), only_from: vec![] }).await), 404);
    let _ = std::fs::remove_file(&path);
}

#[tokio::test]
async fn a_deal_shows_its_quotes() {
    let asked = Asked::default();
    let (base, crm, path) = crm("panel", &fake_orders(asked.clone()).await).await;
    let with_quotes = crm.create_deal(&deal("Relaunch")).await.unwrap().id;
    let without = crm.create_deal(&deal("Logo")).await.unwrap().id;
    let http = reqwest::Client::new();
    let get = |path: String, htmx: bool| {
        let mut req = http.get(format!("{base}{path}"));
        if htmx {
            req = req.header("HX-Request", "true");
        }
        async move { req.send().await.unwrap().text().await.unwrap() }
    };

    // Loaded into the deal's page and into its modal, outside the form.
    for htmx in [false, true] {
        let page = get(format!("/deals/{with_quotes}/edit"), htmx).await;
        let at = page.find(&format!("hx-get=\"/web/deals/{with_quotes}/quotes\"")).expect("the panel is loaded");
        assert!(at > page.find("</form>").unwrap());
    }
    assert!(!get("/deals/new".into(), true).await.contains("/quotes\""));

    let panel = get(format!("/web/deals/{with_quotes}/quotes"), true).await;
    assert_eq!(asked.lock().unwrap()[0]["crm_deal_id"], with_quotes.to_string());
    assert!(panel.contains("/quotes/3\">AN-2026-0002-2</a>") && panel.contains("Expired"), "{panel}");
    assert!(panel.contains("/quotes/1\">AN-2026-0001</a>") && panel.contains("Accepted"), "{panel}");
    assert!(!panel.contains("/quotes/2\""), "a replaced version isn't listed");
    assert!(panel.contains(&format!("/quotes/new?deal_id={with_quotes}")));
    let panel = get(format!("/web/deals/{without}/quotes"), true).await;
    assert!(panel.contains("No quotes for this deal yet."), "{panel}");
    let _ = std::fs::remove_file(&path);
}

#[tokio::test]
async fn without_tiny_orders_there_is_no_panel() {
    let (base, crm, path) = crm("down", "http://127.0.0.1:1").await;
    let id = crm.create_deal(&deal("Relaunch")).await.unwrap().id;
    let r = reqwest::get(format!("{base}/web/deals/{id}/quotes")).await.unwrap();
    assert_eq!((r.status().as_u16(), r.text().await.unwrap().as_str()), (200, ""));
    let _ = std::fs::remove_file(&path);
}
