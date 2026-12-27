//! Shared by the `switched_off` test of every app (ADR 97), which
//! includes this file as a module: an app that is off is gone for people
//! and programs, keeps answering its health check, and is back when it is
//! switched on.
//!
//! The switches are one value per process, so each app has a single test
//! in a test binary of its own.

/// A database file of its own, removed first.
pub async fn pool(app: &str, migrator: sqlx::migrate::Migrator) -> sqlx::SqlitePool {
    let path = std::env::temp_dir().join(format!("tiny-switched-off-{app}-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    tiny_core::db::init_pool(&format!("sqlite:{}", path.display()), migrator).await.unwrap()
}

fn switch_off(ids: &[&str]) {
    let org = tiny_core::org::OrgDefaults::default().with_switched_off(ids.iter().map(|id| id.to_string()).collect());
    tiny_core::org::set(Some(org));
}

/// `later`: paths of programs that have to be told to come back.
pub async fn check(app: &str, addr: std::net::SocketAddr, page: &str, later: &[&str]) {
    let http = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
    let get = |path: &str| {
        let r = http.get(format!("http://{addr}{path}")).header("accept-language", "en");
        async move { r.send().await.unwrap() }
    };

    // Another app that is off doesn't matter here.
    let other = if app == "wiki" { "time" } else { "wiki" };
    switch_off(&[other]);
    assert_eq!(get(page).await.status(), 200, "{page}");

    switch_off(&[app]);
    for path in ["/", page, "/no/such/page"] {
        let r = get(path).await;
        assert_eq!(r.status(), 404, "{path}");
        let html = r.text().await.unwrap();
        assert!(html.contains("is switched off") && html.contains("/admin/apps"), "{path}: {html}");
    }
    let part = http.get(format!("http://{addr}{page}")).header("hx-request", "true").send().await.unwrap();
    assert_eq!((part.status().as_u16(), part.text().await.unwrap().as_str()), (404, ""), "a part of another page");
    for path in ["/api/v1/search?q=x", "/api/v1/no-such-thing", "/mcp"] {
        let r = http.post(format!("http://{addr}{path}")).send().await.unwrap();
        assert_eq!(r.status(), 404, "{path}");
        assert!(r.text().await.unwrap().contains("app-switched-off"), "{path}");
    }
    for path in later {
        let r = http.post(format!("http://{addr}{path}")).send().await.unwrap();
        assert_eq!(r.status(), 503, "{path}");
        assert!(r.headers().contains_key("retry-after"), "{path}");
    }
    assert_eq!(get("/api/v1/health").await.status(), 200);
    assert_eq!(get("/static/suite.css").await.status(), 200);

    switch_off(&[]);
    assert_eq!(get(page).await.status(), 200, "back again");
}
