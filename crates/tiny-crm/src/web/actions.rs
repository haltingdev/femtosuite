//! Web UI: Form actions.

use super::*;

// ---- Form actions ----

pub(super) async fn add_message(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<MessageForm>,
) -> AppResult<Response> {
    let input = CreateMessage { ticket_id: id, direction: form.direction, body: form.body.trim().to_string() };
    input.validate().map_err(|e| AppError::bad_request(tr(&headers).t_code(e.code, &e.args)))?;
    db::get_ticket(&state.pool, &crate::viewer(&caller), id).await?;
    let author = crate::mail::outbox::Author::from_caller(caller.as_ref().map(|c| &c.0));
    let message = crate::mail::outbox::post_message(&state.pool, &state.mail, &input, &author).await?;
    if is_htmx(&headers) {
        let fmt = Fmt::from_headers(&headers);
        let tr = tr(&headers);
        let mut view = MessageView::from_message(message, &fmt, &tr);
        view.next = format!("/tickets/{id}");
        Ok(HtmlTemplate(MessageTemplate { tr, message: view }).into_response())
    } else {
        Ok(Redirect::to(&format!("/tickets/{id}")).into_response())
    }
}

pub(super) async fn set_status(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<StatusForm>,
) -> AppResult<Response> {
    let input = UpdateTicketStatus { status: form.status };
    input.validate().map_err(|e| AppError::bad_request(tr(&headers).t_code(e.code, &e.args)))?;
    db::get_ticket(&state.pool, &crate::viewer(&caller), id).await?;
    db::set_ticket_status(&state.pool, id, &input.status, &crate::author(&caller)).await?;
    if is_htmx(&headers) {
        // The badge, and the history with this change (ADR 49 follow-up).
        let tr = tr(&headers);
        let events = super::pages::ticket_event_views(&state, id, &Fmt::from_headers(&headers), &tr).await?;
        Ok(HtmlTemplate(StatusBadgeTemplate { tr, status: input.status, events, oob: true }).into_response())
    } else {
        Ok(Redirect::to(&format!("/tickets/{id}")).into_response())
    }
}

/// Put a failed outbound mail back into the outbox.
pub(super) async fn retry_message(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> AppResult<Response> {
    let ticket_id = db::message_ticket(&state.pool, &crate::viewer(&caller), id).await?;
    crate::mail::outbox::retry(&state.pool, &state.mail, id, &crate::caller_label(&caller)).await?;
    if is_htmx(&headers) {
        let fmt = Fmt::from_headers(&headers);
        let tr = tr(&headers);
        let message = sqlx::query_as::<_, Message>("SELECT * FROM messages WHERE id = ?").bind(id).fetch_one(&state.pool).await?;
        let mut view = MessageView::from_message(message, &fmt, &tr);
        view.next = format!("/tickets/{ticket_id}");
        Ok(HtmlTemplate(MessageTemplate { tr, message: view }).into_response())
    } else {
        Ok(Redirect::to(&format!("/tickets/{ticket_id}")).into_response())
    }
}
