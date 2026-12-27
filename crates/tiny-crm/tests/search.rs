//! The CRM's part of the suite-wide search (plan search.md): records
//! and message text are found, edits and deletes update the index, and
//! tickets of a members-only mailbox stay hidden from non-members
//! (ADR 32) even when the match is in a message.

use tiny_core::search::SearchParams;
use tiny_crm::api::search_records;
use tiny_crm::db::Viewer;

async fn pool() -> sqlx::SqlitePool {
    let path = std::env::temp_dir().join(format!("tiny-crm-search-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    tiny_core::db::init_pool(&format!("sqlite:{}", path.display()), tiny_crm::migrator()).await.unwrap()
}

fn q(s: &str) -> SearchParams {
    SearchParams { q: s.into(), ..Default::default() }
}

async fn exec(pool: &sqlx::SqlitePool, sql: &'static str) {
    sqlx::query(sql).execute(pool).await.unwrap();
}

#[tokio::test]
async fn search_finds_records_and_respects_ticket_visibility() {
    let pool = pool().await;
    exec(&pool, "INSERT INTO companies (id, name) VALUES (1, 'Müller GmbH')").await;
    exec(&pool, "INSERT INTO contacts (id, name, email, notes) VALUES (1, 'Jane Doe', 'jane@example.com', 'prefers phone calls')").await;
    exec(&pool, "INSERT INTO mailboxes (id, name, address, visibility) VALUES (1, 'Billing', 'billing@example.com', 'members')").await;
    exec(&pool, "INSERT INTO mailbox_members (mailbox_id, user_id) VALUES (1, 7)").await;
    exec(&pool, "INSERT INTO tickets (id, subject, mailbox_id) VALUES (1, 'Refund request', 1)").await;
    exec(&pool, "INSERT INTO tickets (id, subject) VALUES (2, 'Login problem')").await;
    exec(&pool, "INSERT INTO messages (ticket_id, direction, body) VALUES (1, 'inbound', 'Please refund invoice RE-2026-0042')").await;
    exec(&pool, "INSERT INTO messages (ticket_id, direction, body) VALUES (2, 'inbound', 'the magic link expired')").await;

    let all = Viewer::All;
    let r = search_records(&pool, &all, &q("muller")).await.unwrap();
    assert_eq!(r.app, "crm");
    assert_eq!((r.hits[0].kind.as_str(), r.hits[0].path.as_str()), ("company", "/companies/1"));

    // Text in notes and messages; a message hit shows as its ticket.
    let r = search_records(&pool, &all, &q("phone")).await.unwrap();
    assert_eq!(r.hits[0].kind, "contact");
    let r = search_records(&pool, &all, &q("magic link")).await.unwrap();
    assert_eq!((r.hits[0].kind.as_str(), r.hits[0].id), ("ticket", 2));
    assert!(r.hits[0].snippet.iter().any(|p| p.hit && p.text == "magic"));
    let r = search_records(&pool, &all, &q("RE-2026-0042")).await.unwrap();
    assert_eq!(r.hits.len(), 1);

    // Members-only mailbox: member 7 sees it, user 8 doesn't, not even via the message.
    assert_eq!(search_records(&pool, &Viewer::User { id: Some(7), groups: vec![] }, &q("refund")).await.unwrap().hits.len(), 1);
    assert!(search_records(&pool, &Viewer::User { id: Some(8), groups: vec![] }, &q("refund")).await.unwrap().hits.is_empty());
    assert!(search_records(&pool, &Viewer::User { id: Some(8), groups: vec![] }, &q("RE-2026")).await.unwrap().hits.is_empty());
    assert_eq!(search_records(&pool, &Viewer::User { id: Some(8), groups: vec![] }, &q("login")).await.unwrap().hits.len(), 1);

    // Edits and deletes keep the index current.
    exec(&pool, "UPDATE tickets SET subject = 'Sign-in problem' WHERE id = 2").await;
    assert!(search_records(&pool, &all, &q("login")).await.unwrap().hits.is_empty());
    let r = search_records(&pool, &all, &q("expired")).await.unwrap();
    assert_eq!(r.hits[0].title, "Sign-in problem", "message hits carry the new subject");
    exec(&pool, "DELETE FROM contacts WHERE id = 1").await;
    assert!(search_records(&pool, &all, &q("jane")).await.unwrap().hits.is_empty());
    exec(&pool, "DELETE FROM tickets WHERE id = 2").await;
    assert!(search_records(&pool, &all, &q("expired")).await.unwrap().hits.is_empty());
}
