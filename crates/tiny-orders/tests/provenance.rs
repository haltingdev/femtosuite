//! Order provenance and CRM link handling during sync (ADR 25).

use tiny_orders::db::{self, ContactMatch, Upsert};
use tiny_orders_api::ExternalOrder;

async fn pool(tag: &str) -> sqlx::SqlitePool {
    let path = std::env::temp_dir().join(format!("tiny-orders-prov-{tag}-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    tiny_core::db::init_pool(&format!("sqlite:{}", path.display()), tiny_orders::migrator()).await.unwrap()
}

fn order(id: &str, total: i64) -> ExternalOrder {
    ExternalOrder {
        external_id: id.to_string(),
        customer_email: "a@example.com".to_string(),
        status: "completed".to_string(),
        total_cents: total,
        currency: "EUR".to_string(),
        ordered_at: "2026-01-15T10:30:00Z".to_string(),
        lines: vec![],
    }
}

async fn source(pool: &sqlx::SqlitePool, name: &str) -> i64 {
    db::create_source(pool, name, "", "", "push", true).await.unwrap().0.id
}

#[tokio::test]
async fn a_source_cannot_overwrite_another_sources_order() {
    let pool = pool("overwrite").await;
    let (shop, erp) = (source(&pool, "Shop").await, source(&pool, "ERP").await);
    assert!(matches!(db::upsert_order(&pool, &order("o-1", 1000), ContactMatch::NoMatch, shop).await.unwrap(), Upsert::Created(_)));
    // Another source delivering the same external_id is rejected...
    let res = db::upsert_order(&pool, &order("o-1", 1), ContactMatch::NoMatch, erp).await.unwrap();
    assert!(matches!(res, Upsert::Rejected(_)), "{res:?}");
    let stored = db::get_order_by_external_id(&pool, "o-1").await.unwrap();
    assert_eq!(stored.total_cents, 1000, "the order is untouched");
    assert_eq!(stored.source_id, Some(shop));
    // ...while its own source can update it.
    assert!(matches!(db::upsert_order(&pool, &order("o-1", 1200), ContactMatch::NoMatch, shop).await.unwrap(), Upsert::Updated(_)));
}

#[tokio::test]
async fn orders_from_before_provenance_are_claimed_once() {
    let pool = pool("legacy").await;
    sqlx::query(
        "INSERT INTO orders (external_id, customer_email, ordered_at, total_cents)
         VALUES ('old-1', 'a@example.com', '2026-01-01', 500)",
    )
    .execute(&pool)
    .await
    .unwrap();
    let (shop, erp) = (source(&pool, "Shop").await, source(&pool, "ERP").await);
    assert!(matches!(db::upsert_order(&pool, &order("old-1", 600), ContactMatch::NoMatch, shop).await.unwrap(), Upsert::Updated(_)));
    assert!(matches!(db::upsert_order(&pool, &order("old-1", 1), ContactMatch::NoMatch, erp).await.unwrap(), Upsert::Rejected(_)));
}

#[tokio::test]
async fn an_unreachable_crm_keeps_existing_links() {
    let pool = pool("links").await;
    let shop = source(&pool, "Shop").await;
    db::upsert_order(&pool, &order("o-1", 1000), ContactMatch::Matched(42), shop).await.unwrap();
    // CRM down during the next sync: the link survives (ADR 6).
    db::upsert_order(&pool, &order("o-1", 1000), ContactMatch::Unknown, shop).await.unwrap();
    let o = db::get_order_by_external_id(&pool, "o-1").await.unwrap();
    assert_eq!(o.crm_contact_id, Some(42));
    // The CRM answered "no such contact": the link is cleared.
    db::upsert_order(&pool, &order("o-1", 1000), ContactMatch::NoMatch, shop).await.unwrap();
    let o = db::get_order_by_external_id(&pool, "o-1").await.unwrap();
    assert_eq!(o.crm_contact_id, None);
}
