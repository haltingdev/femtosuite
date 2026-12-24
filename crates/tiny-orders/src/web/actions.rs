//! Web UI: Form actions.

use super::*;

// ---- Form actions ----

pub(super) async fn sync_web(State(state): State<AppState>, caller: crate::CallerExt) -> AppResult<Redirect> {
    crate::require_capability(&caller, "orders.sources.manage")?;
    match external::sync_all(&state.pool, &state.crm, state.internal_hosts).await {
        Ok(report) => {
            Ok(Redirect::to(&format!("/orders?created={}&updated={}&failed={}", report.created, report.updated, report.errors.len())))
        }
        Err(e) => {
            let msg = match &e {
                AppError::BadRequest(m) => m.clone(),
                other => format!("{other:?}"),
            };
            Ok(Redirect::to(&format!("/orders?error={}", urlencode(&msg))))
        }
    }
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
