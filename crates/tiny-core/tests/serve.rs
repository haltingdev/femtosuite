//! Serving with a drain on shutdown (ADR 73), through a real socket.
//! One test: it ends by closing this process's job leases for good.

use std::time::Duration;

use axum::routing::get;
use axum::Router;
use tiny_core::health::HealthResponse;
use tiny_core::serve::{Drain, Draining, Shutdown};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// The whole answer to `GET path`, head and body, or `None` when
/// nothing answers.
async fn fetch_raw(addr: std::net::SocketAddr, path: &str) -> Option<String> {
    let mut s = tokio::net::TcpStream::connect(addr).await.ok()?;
    s.write_all(format!("GET {path} HTTP/1.1\r\nhost: x\r\nconnection: close\r\n\r\n").as_bytes()).await.ok()?;
    let mut buf = Vec::new();
    s.read_to_end(&mut buf).await.ok()?;
    Some(String::from_utf8_lossy(&buf).to_string())
}

/// Status and body of `GET path`, or `None` when nothing answers.
async fn fetch(addr: std::net::SocketAddr, path: &str) -> Option<(u16, String)> {
    let text = fetch_raw(addr, path).await?;
    let status = text.split(' ').nth(1)?.parse().ok()?;
    Some((status, text.split("\r\n\r\n").nth(1).unwrap_or_default().to_string()))
}

#[tokio::test]
async fn a_shutdown_drains_requests_mail_and_leases() {
    let pool = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
    sqlx::query("CREATE TABLE job_leases (name TEXT PRIMARY KEY, holder TEXT NOT NULL, expires_at TEXT NOT NULL)")
        .execute(&pool)
        .await
        .unwrap();
    let leases = || async { sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM job_leases").fetch_one(&pool).await.unwrap() };

    let app = Router::new()
        .route("/api/v1/health", get(|draining: Draining| async move { HealthResponse::answer("tiny-test", draining) }))
        .route(
            "/peer",
            get(|axum::extract::ConnectInfo(peer): axum::extract::ConnectInfo<std::net::SocketAddr>| async move { peer.ip().to_string() }),
        )
        .route("/own-policy", get(|| async { ([("content-security-policy", "sandbox")], "file") }))
        .route(
            "/slow",
            get(|| async {
                tokio::time::sleep(Duration::from_millis(700)).await;
                "done"
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let shutdown = Shutdown::new();
    let drain = Drain { delay: Duration::from_millis(300), grace: Duration::from_secs(5) };
    let server = tokio::spawn(tiny_core::serve::serve_with(listener, app, shutdown.clone(), drain));

    let (status, body) = fetch(addr, "/api/v1/health").await.unwrap();
    assert_eq!(status, 200);
    assert_eq!(serde_json::from_str::<serde_json::Value>(&body).unwrap(), serde_json::json!({"status": "ok", "app": "tiny-test"}));
    assert_eq!(fetch(addr, "/peer").await.unwrap(), (200, "127.0.0.1".to_string()), "handlers know the peer address");

    // Every answer carries the security headers (ADR 74); a policy a
    // handler set itself stays.
    let head = fetch_raw(addr, "/peer").await.unwrap().to_lowercase();
    assert!(head.contains("content-security-policy: default-src 'self'; script-src 'self';"), "{head}");
    assert!(head.contains("x-content-type-options: nosniff"), "{head}");
    assert!(head.contains("referrer-policy: strict-origin-when-cross-origin"), "{head}");
    let head = fetch_raw(addr, "/own-policy").await.unwrap().to_lowercase();
    assert!(head.contains("content-security-policy: sandbox"), "{head}");
    assert!(!head.contains("default-src"), "{head}");

    // A job holds a lease, a mail is on its way, a request is running.
    let _job = tiny_core::lease::acquire(&pool, "job").await.unwrap().expect("free");
    assert_eq!(leases().await, 1);
    let (mail_sent, mut mail) = tokio::sync::oneshot::channel();
    tokio::spawn(async move {
        let _busy = tiny_core::serve::busy();
        tokio::time::sleep(Duration::from_millis(900)).await;
        let _ = mail_sent.send(());
    });
    let slow = tokio::spawn(fetch(addr, "/slow"));
    tokio::time::sleep(Duration::from_millis(100)).await;

    shutdown.trigger();
    let (status, body) = fetch(addr, "/api/v1/health").await.expect("still serving during the delay");
    assert_eq!(status, 503, "the health check turns at once");
    assert_eq!(serde_json::from_str::<serde_json::Value>(&body).unwrap(), serde_json::json!({"status": "draining", "app": "tiny-test"}));

    // The request outlasts the delay: it finishes after the app stopped accepting.
    assert_eq!(slow.await.unwrap(), Some((200, "done".to_string())), "a request in flight finishes");
    assert!(mail.try_recv().is_err(), "the mail is still on its way");
    server.await.unwrap().unwrap();
    assert!(mail.try_recv().is_ok(), "the end waited for the mail");
    assert!(fetch(addr, "/api/v1/health").await.is_none(), "no longer accepting");
    assert_eq!(leases().await, 0, "the lease was given back");
    assert!(tiny_core::lease::acquire(&pool, "job").await.unwrap().is_none(), "no new lease while exiting");
}
