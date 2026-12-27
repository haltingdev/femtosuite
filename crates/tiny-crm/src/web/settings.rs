//! Web UI: the settings page — ticket categories and tags (plan
//! crm-fields.md). Everyone may look; changing them needs
//! `crm.settings.manage`. Tags themselves are created while tagging.

use super::*;

/// Whether the caller may change categories and tags.
fn can_manage(caller: &crate::CallerExt) -> bool {
    caller.as_ref().is_some_and(|c| c.0.can("crm.settings.manage"))
}

pub(super) struct CategoryRowView {
    pub(super) id: i64,
    pub(super) name: String,
    pub(super) archived: bool,
    pub(super) uses: i64,
    pub(super) first: bool,
    pub(super) last: bool,
}

pub(super) struct TagRowView {
    pub(super) id: i64,
    pub(super) name: String,
    pub(super) uses: i64,
    /// The list the tag filters, such as `/companies` (the template adds `?tag=`).
    pub(super) list_base: &'static str,
}

pub(super) struct TagGroupView {
    pub(super) heading: String,
    pub(super) id: &'static str,
    pub(super) tags: Vec<TagRowView>,
}

#[derive(Template)]
#[template(path = "settings.html")]
pub(super) struct SettingsTemplate {
    pub(super) tr: Tr,
    pub(super) can_manage: bool,
    /// Setup pages of the integrations that are on.
    pub(super) integrations: Vec<crate::integrations::SettingsLink>,
    pub(super) error: String,
    pub(super) categories: Vec<CategoryRowView>,
    pub(super) tag_groups: Vec<TagGroupView>,
}

/// The add/edit form for a category, and the edit form for a tag (with
/// the merge picker).
pub(super) struct NameForm {
    pub(super) action: String,
    pub(super) heading: String,
    pub(super) submit_label: String,
    pub(super) name: String,
    /// Categories: the "archived" checkbox shows.
    pub(super) show_archived: bool,
    pub(super) archived: bool,
    /// Tags: where the merge form posts; empty hides it.
    pub(super) merge_action: String,
    pub(super) merge_options: Vec<SelectOption>,
    pub(super) cancel_url: String,
    pub(super) in_modal: bool,
    pub(super) has_error: bool,
    pub(super) error: String,
}

#[derive(Template)]
#[template(path = "_settings_name_modal.html")]
pub(super) struct NameModalTemplate {
    pub(super) tr: Tr,
    pub(super) form: NameForm,
}

#[derive(Template)]
#[template(path = "settings_name.html")]
pub(super) struct NamePageTemplate {
    pub(super) tr: Tr,
    pub(super) form: NameForm,
}

fn render_name_form(headers: &HeaderMap, form: NameForm) -> Response {
    if form.in_modal {
        HtmlTemplate(NameModalTemplate { tr: tr(headers), form }).into_response()
    } else {
        HtmlTemplate(NamePageTemplate { tr: tr(headers), form }).into_response()
    }
}

async fn render_settings(state: &AppState, caller: &crate::CallerExt, headers: &HeaderMap, error: String) -> AppResult<Response> {
    let tr = tr(headers);
    let all = db::list_ticket_categories(&state.pool, true).await?;
    let active = all.iter().filter(|c| !c.archived).count();
    let categories = all
        .into_iter()
        .enumerate()
        .map(|(i, c)| CategoryRowView {
            first: i == 0,
            last: c.archived || i + 1 == active,
            id: c.id,
            name: c.name,
            archived: c.archived,
            uses: c.uses,
        })
        .collect();
    let mut tag_groups = Vec::new();
    for (scope, heading, id, list) in [
        (db::TagScope::Company, "settings-company-tags", "sec-company-tags", "/companies"),
        (db::TagScope::Contact, "settings-contact-tags", "sec-contact-tags", "/contacts"),
        (db::TagScope::Ticket, "settings-ticket-tags", "sec-ticket-tags", "/tickets"),
        (db::TagScope::Deal, "settings-deal-tags", "sec-deal-tags", "/deals"),
    ] {
        if !db::TagScope::used().any(|s| s == scope) {
            continue;
        }
        let tags = db::list_tags(&state.pool, &crate::viewer(caller), scope)
            .await?
            .into_iter()
            .map(|t| TagRowView { list_base: list, id: t.id, name: t.name, uses: t.uses })
            .collect();
        tag_groups.push(TagGroupView { heading: tr.t(heading), id, tags });
    }
    let can_manage = can_manage(caller);
    let integrations = if can_manage { state.integrations.settings_links() } else { Vec::new() };
    Ok(HtmlTemplate(SettingsTemplate { tr, can_manage, integrations, error, categories, tag_groups }).into_response())
}

pub(super) async fn settings_page(State(state): State<AppState>, caller: crate::CallerExt, headers: HeaderMap) -> AppResult<Response> {
    render_settings(&state, &caller, &headers, String::new()).await
}

// ---- Categories ----

fn category_form(in_modal: bool, tr: &Tr) -> NameForm {
    NameForm {
        action: "/settings/categories/new".to_string(),
        heading: tr.t("category-new-heading"),
        submit_label: tr.t("category-add"),
        name: String::new(),
        show_archived: false,
        archived: false,
        merge_action: String::new(),
        merge_options: Vec::new(),
        cancel_url: "/settings".to_string(),
        in_modal,
        has_error: false,
        error: String::new(),
    }
}

pub(super) async fn new_category(caller: crate::CallerExt, headers: HeaderMap) -> AppResult<Response> {
    crate::require_capability(&caller, "crm.settings.manage")?;
    Ok(render_name_form(&headers, category_form(is_htmx(&headers), &tr(&headers))))
}

#[derive(Deserialize)]
pub(super) struct NameInput {
    #[serde(default)]
    name: String,
    #[serde(default)]
    archived: Option<String>,
}

pub(super) async fn create_category_web(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    headers: HeaderMap,
    Form(input): Form<NameInput>,
) -> AppResult<Response> {
    crate::require_capability(&caller, "crm.settings.manage")?;
    let tr = tr(&headers);
    let create = CreateTicketCategory { name: input.name.trim().to_string() };
    let error = match create.validate() {
        Err(e) => tr.t_code(e.code, &e.args),
        Ok(()) => match db::create_ticket_category(&state.pool, &create.name).await? {
            Some(c) => {
                tracing::info!(target: "audit", log = "audit", event = "ticket_category.created", id = c.id, name = %c.name, by = %crate::caller_label(&caller));
                return Ok(redirect_response(&headers, "/settings"));
            }
            None => tr.t("category-name-taken"),
        },
    };
    let mut form = category_form(is_htmx(&headers), &tr);
    form.name = create.name;
    form.has_error = true;
    form.error = error;
    Ok(render_name_form(&headers, form))
}

fn category_edit_form(c: &TicketCategory, in_modal: bool, tr: &Tr) -> NameForm {
    NameForm {
        action: format!("/settings/categories/{}/edit", c.id),
        heading: tr.t_var("category-edit-heading", "name", c.name.as_str()),
        submit_label: tr.t("button-save"),
        name: c.name.clone(),
        show_archived: true,
        archived: c.archived,
        ..category_form(in_modal, tr)
    }
}

pub(super) async fn edit_category(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> AppResult<Response> {
    crate::require_capability(&caller, "crm.settings.manage")?;
    let c = db::get_ticket_category(&state.pool, id).await?;
    Ok(render_name_form(&headers, category_edit_form(&c, is_htmx(&headers), &tr(&headers))))
}

pub(super) async fn save_category_web(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Form(input): Form<NameInput>,
) -> AppResult<Response> {
    crate::require_capability(&caller, "crm.settings.manage")?;
    let tr = tr(&headers);
    let current = db::get_ticket_category(&state.pool, id).await?;
    let update = UpdateTicketCategory { name: input.name.trim().to_string(), archived: input.archived.is_some() };
    let error = match update.validate() {
        Err(e) => tr.t_code(e.code, &e.args),
        Ok(()) => match db::update_ticket_category(&state.pool, id, &update).await? {
            Some(c) => {
                tracing::info!(target: "audit", log = "audit", event = "ticket_category.updated", id, name = %c.name, archived = c.archived, by = %crate::caller_label(&caller));
                return Ok(redirect_response(&headers, "/settings"));
            }
            None => tr.t("category-name-taken"),
        },
    };
    let mut form = category_edit_form(&current, is_htmx(&headers), &tr);
    form.name = update.name;
    form.archived = update.archived;
    form.has_error = true;
    form.error = error;
    Ok(render_name_form(&headers, form))
}

#[derive(Deserialize)]
pub(super) struct MoveInput {
    step: i64,
}

pub(super) async fn move_category_web(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Form(input): Form<MoveInput>,
) -> AppResult<Response> {
    crate::require_capability(&caller, "crm.settings.manage")?;
    db::get_ticket_category(&state.pool, id).await?;
    db::move_ticket_category(&state.pool, id, input.step.signum()).await?;
    Ok(redirect_response(&headers, "/settings"))
}

// ---- Tags ----

async fn tag_edit_form(state: &AppState, viewer: &db::Viewer, tag: &Tag, in_modal: bool, tr: &Tr) -> AppResult<NameForm> {
    let scope = db::TagScope::parse(&tag.scope).expect("scope from the database");
    let merge_options = db::list_tags(&state.pool, viewer, scope)
        .await?
        .into_iter()
        .filter(|t| t.id != tag.id)
        .map(|t| SelectOption { value: t.id.to_string(), label: t.name, selected: false })
        .collect();
    Ok(NameForm {
        action: format!("/settings/tags/{}/edit", tag.id),
        heading: tr.t_var("tag-edit-heading", "name", tag.name.as_str()),
        submit_label: tr.t("tag-rename"),
        name: tag.name.clone(),
        show_archived: false,
        archived: false,
        merge_action: format!("/web/settings/tags/{}/merge", tag.id),
        merge_options,
        cancel_url: "/settings".to_string(),
        in_modal,
        has_error: false,
        error: String::new(),
    })
}

pub(super) async fn edit_tag(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> AppResult<Response> {
    crate::require_capability(&caller, "crm.settings.manage")?;
    let tag = db::get_tag(&state.pool, &crate::viewer(&caller), id).await?;
    Ok(render_name_form(&headers, tag_edit_form(&state, &crate::viewer(&caller), &tag, is_htmx(&headers), &tr(&headers)).await?))
}

pub(super) async fn rename_tag_web(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Form(input): Form<NameInput>,
) -> AppResult<Response> {
    crate::require_capability(&caller, "crm.settings.manage")?;
    let tr = tr(&headers);
    let tag = db::get_tag(&state.pool, &crate::viewer(&caller), id).await?;
    let error = match (RenameTag { name: input.name.clone() }).normalized() {
        Err(e) => tr.t_code(e.code, &e.args),
        Ok(name) => match db::rename_tag(&state.pool, id, &name).await? {
            Some(t) => {
                tracing::info!(target: "audit", log = "audit", event = "tag.renamed", id, scope = %t.scope, from = %tag.name, to = %t.name, by = %crate::caller_label(&caller));
                return Ok(redirect_response(&headers, "/settings"));
            }
            None => tr.t("tag-name-taken"),
        },
    };
    let mut form = tag_edit_form(&state, &crate::viewer(&caller), &tag, is_htmx(&headers), &tr).await?;
    form.name = input.name;
    form.has_error = true;
    form.error = error;
    Ok(render_name_form(&headers, form))
}

#[derive(Deserialize)]
pub(super) struct MergeInput {
    into: i64,
}

pub(super) async fn merge_tag_web(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Form(input): Form<MergeInput>,
) -> AppResult<Response> {
    crate::require_capability(&caller, "crm.settings.manage")?;
    let from = db::get_tag(&state.pool, &crate::viewer(&caller), id).await?;
    let into = db::get_tag(&state.pool, &crate::viewer(&caller), input.into).await?;
    if from.id == into.id || from.scope != into.scope {
        let tr = tr(&headers);
        return render_settings(&state, &caller, &headers, tr.t("tag-merge-invalid")).await;
    }
    db::merge_tag(&state.pool, &from, &into).await?;
    tracing::info!(target: "audit", log = "audit", event = "tag.merged", from = %from.name, into = %into.name, scope = %from.scope, by = %crate::caller_label(&caller));
    Ok(redirect_response(&headers, "/settings"))
}

pub(super) async fn delete_tag_web(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> AppResult<Response> {
    crate::require_capability(&caller, "crm.settings.manage")?;
    let tag = db::get_tag(&state.pool, &crate::viewer(&caller), id).await?;
    db::delete_tag(&state.pool, id).await?;
    tracing::info!(target: "audit", log = "audit", event = "tag.deleted", name = %tag.name, scope = %tag.scope, by = %crate::caller_label(&caller));
    Ok(redirect_response(&headers, "/settings"))
}
