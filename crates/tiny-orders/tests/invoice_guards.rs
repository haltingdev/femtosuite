//! Guards behind the invoice rules (ADR 15, 26): only a draft is ever
//! deleted, also when it was issued between the check and the delete;
//! the database refuses to delete a non-draft or change what an issued
//! invoice says; and a cancelled draft frees its order.

#![allow(linker_messages, reason = "macOS notes the large unwind table")]

use serde_json::{json, Value};

async fn world(tag: &str) -> (sqlx::SqlitePool, String, reqwest::Client) {
    let path = std::env::temp_dir().join(format!("tiny-orders-guards-{tag}-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let pool = tiny_core::db::init_pool(&format!("sqlite:{}", path.display()), tiny_orders::migrator()).await.unwrap();
    sqlx::query(
        "INSERT INTO orders (id, external_id, customer_email, ordered_at, total_cents, currency, crm_contact_id)
         VALUES (1, 'A-1', 'a@example.com', '2026-05-01', 10000, 'EUR', 4)",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO order_lines (order_id, name, quantity, unit_price_cents) VALUES (1, 'Widget', 1, 10000)")
        .execute(&pool)
        .await
        .unwrap();
    let crm = tiny_orders::crm::CrmLink::new("http://127.0.0.1:1");
    let (addr, _h) = tiny_orders::spawn_ephemeral(pool.clone(), crm).await.unwrap();
    (pool, format!("http://{addr}/api/v1"), reqwest::Client::new())
}

async fn call(http: &reqwest::Client, method: reqwest::Method, url: String, body: Value) -> (u16, Value) {
    let r = http.request(method, url).json(&body).send().await.unwrap();
    (r.status().as_u16(), r.json().await.unwrap_or(Value::Null))
}

/// What issuing does to the row, done behind the handlers' back: the
/// invoice another request issued between a handler's read and write.
async fn issue_behind(pool: &sqlx::SqlitePool, id: i64, number: &str) {
    sqlx::query("UPDATE invoices SET status = 'sent', number = ?1, issued_at = '2026-12-01', snapshot = '{}' WHERE id = ?2")
        .bind(number)
        .bind(id)
        .execute(pool)
        .await
        .unwrap();
}

#[tokio::test]
async fn only_drafts_are_deleted_even_in_a_race() {
    let (pool, base, http) = world("delete").await;
    let (s, draft) = call(&http, reqwest::Method::POST, format!("{base}/invoices"), json!({"order_id": 1})).await;
    assert_eq!(s, 200, "{draft}");
    let id = draft["id"].as_i64().unwrap();

    // The handler read a draft; before it deletes, the draft is issued.
    let stale = tiny_orders::db::get_invoice(&pool, id).await.unwrap();
    assert_eq!(stale.status, "draft");
    issue_behind(&pool, id, "RE-2026-0001").await;
    assert!(stale.validate_delete().is_ok(), "the stale copy still looks deletable");
    assert!(!tiny_orders::db::delete_invoice(&pool, id).await.unwrap(), "nothing is deleted, and the caller is told");
    assert!(!tiny_orders::db::cancel_draft(&pool, id).await.unwrap(), "nor cancelled as a draft");
    let kept = tiny_orders::db::get_invoice(&pool, id).await.unwrap();
    assert_eq!((kept.status.as_str(), kept.number.as_deref(), kept.order_id), ("sent", Some("RE-2026-0001"), Some(1)));
    let (s, v) = call(&http, reqwest::Method::DELETE, format!("{base}/invoices/{id}"), Value::Null).await;
    assert_eq!((s, v["code"].as_str()), (400, Some("invoice-delete-not-draft")));

    // The database refuses too, whatever the code does: no delete of a
    // non-draft, no change to what an issued invoice says.
    for sql in [
        "DELETE FROM invoices WHERE id = ?1",
        "UPDATE invoices SET number = 'RE-2026-0999' WHERE id = ?1",
        "UPDATE invoices SET number = NULL WHERE id = ?1",
        "UPDATE invoices SET amount_cents = amount_cents + 1 WHERE id = ?1",
        "UPDATE invoices SET net_cents = 1, tax_cents = 1 WHERE id = ?1",
        "UPDATE invoices SET snapshot = '{\"seller\":null}' WHERE id = ?1",
        "UPDATE invoices SET issued_at = '2027-01-01' WHERE id = ?1",
        "UPDATE invoices SET currency = 'USD' WHERE id = ?1",
        "UPDATE invoices SET kind = 'credit_note' WHERE id = ?1",
    ] {
        let err = sqlx::query(sql).bind(id).execute(&pool).await.expect_err(sql).to_string();
        assert!(err.contains("invoice is"), "{sql}: {err}");
    }
    let after = tiny_orders::db::get_invoice(&pool, id).await.unwrap();
    assert_eq!((after.number, after.amount_cents, after.snapshot), (kept.number, kept.amount_cents, kept.snapshot));
    // What may still change does: the status follows the balance, and
    // writing the same values again is no change.
    sqlx::query("UPDATE invoices SET status = 'paid', amount_cents = amount_cents WHERE id = ?1").bind(id).execute(&pool).await.unwrap();

    // A real draft still goes, with its lines.
    let (_, other) = call(&http, reqwest::Method::POST, format!("{base}/invoices"), json!({"crm_contact_id": 4})).await;
    let other = other["id"].as_i64().unwrap();
    let (s, _) = call(&http, reqwest::Method::DELETE, format!("{base}/invoices/{other}"), Value::Null).await;
    assert_eq!(s, 204);
    assert!(tiny_orders::db::get_invoice(&pool, other).await.is_err());
    assert!(!tiny_orders::db::delete_invoice(&pool, other).await.unwrap(), "already gone: nothing deleted");
}

#[tokio::test]
async fn a_cancelled_draft_frees_its_order() {
    let (pool, base, http) = world("cancel").await;
    let (s, draft) = call(&http, reqwest::Method::POST, format!("{base}/invoices"), json!({"order_id": 1})).await;
    assert_eq!(s, 200, "{draft}");
    let id = draft["id"].as_i64().unwrap();
    let (s, v) = call(&http, reqwest::Method::POST, format!("{base}/invoices"), json!({"order_id": 1})).await;
    assert_eq!((s, v["code"].as_str()), (400, Some("order-has-invoice")), "one invoice per order");

    let (s, v) = call(&http, reqwest::Method::PUT, format!("{base}/invoices/{id}/status"), json!({"status": "cancelled"})).await;
    assert_eq!((s, v["status"].as_str()), (200, Some("cancelled")), "{v}");
    let cancelled = tiny_orders::db::get_invoice(&pool, id).await.unwrap();
    assert_eq!((cancelled.status.as_str(), cancelled.number, cancelled.order_id), ("cancelled", None, None));

    // The order can be invoiced again; the cancelled draft stays as a
    // record and can't be deleted or revived.
    let (s, again) = call(&http, reqwest::Method::POST, format!("{base}/invoices"), json!({"order_id": 1})).await;
    assert_eq!(s, 200, "{again}");
    assert_ne!(again["id"].as_i64(), Some(id));
    let (s, v) = call(&http, reqwest::Method::DELETE, format!("{base}/invoices/{id}"), Value::Null).await;
    assert_eq!((s, v["code"].as_str()), (400, Some("invoice-delete-not-draft")));
    assert!(sqlx::query("DELETE FROM invoices WHERE id = ?1").bind(id).execute(&pool).await.is_err());
}
