//! Searching for a record to link an event with, while the org doesn't use
//! deals or projects (ADR 97): nobody asks for them.
//!
//! The switches are one value per process, so one test does all of it.

#[expect(dead_code, reason = "the other tests use the rest")]
mod common;

use std::sync::{Arc, Mutex};

use axum::http::Uri;
use common::*;
use tiny_core::config::SuiteApp;

#[tokio::test]
async fn what_is_off_is_not_searched() {
    let asked: Arc<Mutex<Vec<String>>> = Arc::default();
    let mut apps = Vec::new();
    for id in ["crm", "projects"] {
        let asked = asked.clone();
        let answer = move |uri: Uri| async move {
            if uri.path() == "/api/v1/search" {
                asked.lock().unwrap().push(format!("{id} {}", uri.query().unwrap_or_default()));
            }
            axum::Json(serde_json::json!({"app": id, "hits": []}))
        };
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, axum::Router::new().fallback(answer)).await });
        apps.push(SuiteApp { id, name: id, url, public_url: format!("https://{id}.test"), icon: "i-file" });
    }
    apps.push(SuiteApp {
        id: "time",
        name: "time",
        url: "http://127.0.0.1:1".into(),
        public_url: "https://time.test".into(),
        icon: "i-clock",
    });
    let w = World::among("link-areas", apps).await;
    for (off, expected) in [
        (vec![], vec!["crm q=we&limit=20&kinds=contact,deal", "projects q=we&limit=20&kinds=project"]),
        (vec!["crm.deals", "projects"], vec!["crm q=we&limit=20&kinds=contact"]),
        (vec!["crm", "projects"], vec![]),
    ] {
        let org = tiny_core::org::OrgDefaults::default().with_switched_off(off.iter().map(|id: &&str| id.to_string()).collect());
        tiny_core::org::set(Some(org));
        asked.lock().unwrap().clear();
        assert_eq!(w.page(MARA, "/records?q=we").await.0, 200);
        let mut got = asked.lock().unwrap().clone();
        got.sort();
        assert_eq!(got, expected, "off: {off:?}");
        let (_, form) = w.page(MARA, "/events/new?date=2026-06-02").await;
        assert_eq!(form.contains("id=\"e-link\""), !off.contains(&"crm"), "nothing to search, no field");
    }
    // Without the roster nobody has shifts to show (ADR 99).
    for (off, shown) in [(vec![], true), (vec!["time.roster".to_string()], false)] {
        tiny_core::org::set(Some(tiny_core::org::OrgDefaults::default().with_switched_off(off)));
        let (_, page) = w.page(MARA, "/week").await;
        assert!(page.contains("layer_absence") && page.contains("layer_shift") == shown, "{page}");
    }
}
