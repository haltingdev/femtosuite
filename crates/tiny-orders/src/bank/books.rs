//! Outgoing payments go on to tiny-books (ADR 98), which finds their
//! receipts. This app stores none of them.

use std::time::Duration;

use axum::http::HeaderMap;
use tiny_books_client::api::{BankEntry, BankStatement};
use tiny_books_client::TinyBooksClient;
use tiny_orders_api::{BankImport, PassedOn};

use super::{Imported, Take};
use crate::billing::Reader;
use crate::{AppState, CallerExt};

/// A year of a busy account takes seconds.
const TIMEOUT: Duration = Duration::from_secs(60);

/// tiny-books as the person who imports; `None` when they don't manage
/// receipts there. Then nothing leaves this app: salaries and private
/// spending are among the payments. The same while the org doesn't use
/// tiny-books or its bank matching (ADR 97), which is no fault to report.
pub fn of(state: &AppState, caller: &CallerExt, headers: &HeaderMap) -> Option<TinyBooksClient> {
    let caller = caller.as_ref().map(|c| &c.0).filter(|c| c.can("books.receipts.manage") && tiny_core::features::on("books.bank"))?;
    let client = TinyBooksClient::new(&state.books_url).with_timeout(TIMEOUT);
    Some(match Reader::of(Some(caller), headers).user_token() {
        Some(token) => client.with_token(token),
        None => client,
    })
}

/// Whether an import would pass anything on right now (the CSV preview).
pub async fn ready(state: &AppState, caller: &CallerExt, headers: &HeaderMap) -> bool {
    of(state, caller, headers).is_some() && tiny_core::availability::is_available(&state.books_url).await
}

/// Pass on what an import left over. What this app stored stays stored if
/// it fails; importing the file again passes on the rest.
pub async fn pass_on(state: &AppState, books: Option<TinyBooksClient>, imported: Imported, take: &Take) -> BankImport {
    let Imported { mut done, outgoing } = imported;
    let Some(books) = books.filter(|_| !outgoing.is_empty()) else { return done };
    let mut passed = PassedOn::default();
    if tiny_core::availability::is_available(&state.books_url).await {
        for s in outgoing {
            let entries = s.entries.into_iter().map(|e| BankEntry {
                booked_on: e.booked_on.to_string(),
                amount_cents: e.amount_cents,
                currency: e.currency,
                name: e.name,
                iban: e.iban,
                purpose: e.purpose,
                reference: e.reference,
            });
            let statement = BankStatement { account: s.account, entries: entries.collect(), take_similar: *take == Take::All };
            match books.import_bank_statement(&statement).await {
                Ok(i) => {
                    passed.added += i.added;
                    passed.known += i.known;
                    passed.similar += i.similar;
                }
                Err(e) => {
                    tracing::warn!("tiny-books didn't take the outgoing payments: {e}");
                    passed.failed = true;
                    break;
                }
            }
        }
    } else {
        passed.failed = true;
    }
    done.books = Some(passed);
    done
}
