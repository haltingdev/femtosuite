//! Web UI: Form actions.

use super::*;

// ---- Form actions ----

pub(super) async fn sync_web(State(state): State<AppState>, caller: crate::CallerExt, headers: HeaderMap) -> AppResult<Redirect> {
    crate::require_capability(&caller, "orders.sources.manage")?;
    let result = external::sync_all(&state.pool, &state.crm, state.internal_hosts).await;
    Ok(Redirect::to(&after_sync("/orders", result, &tr(&headers))))
}

/// Where a sync leads: `page` with what it did, or with why it, or some of
/// the orders, failed.
pub(super) fn after_sync(page: &str, result: AppResult<SyncReport>, tr: &Tr) -> String {
    const REASONS: usize = 3;
    let error = match result {
        Ok(r) if r.errors.is_empty() => return format!("{page}?created={}&updated={}&failed=0", r.created, r.updated),
        Ok(r) => {
            let mut args = tiny_core::i18n::FluentArgs::new();
            args.set("created", r.created);
            args.set("updated", r.updated);
            args.set("failed", r.errors.len());
            let more = if r.errors.len() > REASONS { " …" } else { "" };
            format!("{}. {}{more}", tr.t_args("sync-complete", Some(&args)), r.errors[..r.errors.len().min(REASONS)].join("; "))
        }
        Err(AppError::BadRequest(m) | AppError::Unavailable(m)) => m,
        Err(e @ AppError::BadRequestCode { .. }) => e.localized(tr),
        Err(e) => {
            tracing::error!("a sync failed: {e:?}");
            tr.t("sync-failed")
        }
    };
    format!("{page}?error={}", urlencode(&error))
}

/// "Create invoice" on an order: a draft from its lines, then its page.
pub(super) async fn create_invoice_web(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> AppResult<Redirect> {
    crate::require_capability(&caller, "orders.invoices.issue")?;
    if let Some(existing) = db::invoice_for_order(&state.pool, id).await? {
        return Ok(Redirect::to(&format!("/invoices/{}", existing.id)));
    }
    let input = CreateInvoice { order_id: Some(id), status: "draft".to_string(), ..Default::default() };
    match crate::invoices::create(&state, &input).await {
        Ok(invoice) => Ok(Redirect::to(&format!("/invoices/{}", invoice.id))),
        Err(crate::invoices::Fail::Invalid(e)) => {
            Ok(Redirect::to(&format!("/orders?error={}", urlencode(&tr(&headers).t_code(e.code, &e.args)))))
        }
        Err(crate::invoices::Fail::Other(e)) => Err(e),
    }
}
