//! The sign-in limit counts by client address (ADR 59): served the way
//! the binary serves (`tiny_core::serve`, ADR 73), a handler must still
//! learn the peer's address.

use axum::routing::get;
use axum::Router;
use tiny_auth::ClientAddr;
use tiny_core::serve::{Drain, Shutdown};

#[tokio::test]
async fn the_server_tells_handlers_the_peer_address() {
    let app = Router::new().route("/", get(|ClientAddr(key): ClientAddr| async move { key }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let shutdown = Shutdown::new();
    let drain = Drain { delay: std::time::Duration::ZERO, grace: std::time::Duration::from_secs(1) };
    let server = tokio::spawn(tiny_core::serve::serve_with(listener, app, shutdown.clone(), drain));

    let http = reqwest::Client::new();
    let direct = http.get(format!("http://{addr}/")).send().await.unwrap().text().await.unwrap();
    assert_eq!(direct, "127.0.0.1", "not `unknown`");
    // From a proxy on this machine, the address the proxy saw.
    let proxied = http.get(format!("http://{addr}/")).header("x-forwarded-for", "198.51.100.7").send().await.unwrap().text().await.unwrap();
    assert_eq!(proxied, "198.51.100.7");

    shutdown.trigger();
    server.await.unwrap().unwrap();
}
