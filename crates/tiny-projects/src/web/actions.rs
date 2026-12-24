//! Web UI: Form actions.

use super::*;

// ---- Form actions ----

pub(super) async fn set_task_status(
    State(state): State<AppState>,
    c: CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<StatusForm>,
) -> AppResult<Response> {
    let input = UpdateTaskStatus { status: form.status };
    input.validate().map_err(|e| AppError::bad_request(tr(&headers).t_code(e.code, &e.args)))?;
    reader(&state, &c).await?.get_task(id).await?;
    db::set_task_status(&state.pool, id, &input.status).await?;
    if is_htmx(&headers) {
        // The row's status select already shows the new value.
        Ok(StatusCode::NO_CONTENT.into_response())
    } else {
        Ok(Redirect::to(&safe_next(&form.next)).into_response())
    }
}
