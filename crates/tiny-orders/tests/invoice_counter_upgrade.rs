//! Upgrade regression (ADR 15): a database that already held invoices
//! before the per-year counter table existed must keep issuing unique
//! numbers after migrating. Before migration 0004 the first new
//! invoice reused `INV-<year>-0001`, failed the UNIQUE constraint and
//! rolled the counter back, so invoice creation stayed broken.

use std::borrow::Cow;
use std::str::FromStr;

use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use tiny_orders_api::CreateInvoice;

#[tokio::test]
async fn invoices_issued_before_the_counter_table_are_not_renumbered() {
    let path = std::env::temp_dir().join(format!("tiny-orders-counter-upgrade-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let options = SqliteConnectOptions::from_str(&format!("sqlite:{}", path.display())).unwrap().create_if_missing(true).foreign_keys(true);
    let pool = SqlitePoolOptions::new().max_connections(1).connect_with(options).await.unwrap();

    // Old database: only the initial schema, invoices numbered by the
    // old scheme for the current year.
    let full = tiny_orders::migrator();
    let mut initial = tiny_orders::migrator();
    initial.migrations = Cow::Owned(full.migrations[..1].to_vec());
    initial.run(&pool).await.unwrap();

    let year: i64 = sqlx::query_scalar("SELECT CAST(strftime('%Y','now') AS INTEGER)").fetch_one(&pool).await.unwrap();
    for (i, ext) in ["a", "b", "c"].iter().enumerate() {
        sqlx::query(
            "INSERT INTO orders (external_id, customer_email, ordered_at, total_cents)
             VALUES (?1, 'x@example.com', '2026-01-01', 1000)",
        )
        .bind(ext)
        .execute(&pool)
        .await
        .unwrap();
        if i < 2 {
            sqlx::query(
                "INSERT INTO invoices (order_id, number, issued_at, due_date)
                 VALUES (?1, ?2, date('now'), date('now'))",
            )
            .bind(i as i64 + 1)
            .bind(format!("INV-{year}-{:04}", i + 1))
            .execute(&pool)
            .await
            .unwrap();
        }
    }

    // Upgrade to the current schema, then issue a new invoice.
    full.run(&pool).await.unwrap();
    let draft = tiny_orders::db::create_invoice(
        &pool,
        &CreateInvoice { order_id: Some(3), crm_contact_id: Some(1), status: "draft".to_string(), ..Default::default() },
    )
    .await
    .expect("invoice creation works after the upgrade");
    let invoice = tiny_orders::db::issue_invoice(&pool, draft.id, "{}").await.expect("issuing works after the upgrade");
    // The yearly sequence goes on, in the new format (plan B17).
    assert_eq!(invoice.number, Some(format!("RE-{year}-0003")));

    let _ = std::fs::remove_file(&path);
}
