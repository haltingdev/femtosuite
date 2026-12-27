//! Page handlers.

use super::*;

// ---- Overview ----

pub(super) async fn home(State(state): State<AppState>, c: CallerExt, headers: HeaderMap) -> AppResult<HtmlTemplate<HomeTemplate>> {
    require_reader(&c)?;
    let fmt = Fmt::from_headers(&headers);
    let r = reader(&state, &c).await?;
    let recent = r.recent_pages(8).await?;
    let pages = r.list_pages().await?;
    let missing = r.missing_pages().await?;
    Ok(HtmlTemplate(HomeTemplate {
        tr: tr(&headers),
        recent: recent
            .iter()
            .map(|p| TreeRow {
                title: p.title.clone(),
                path: page_path(p.id, &p.slug),
                depth: 0,
                is_template: p.is_template,
                updated: fmt.datetime(&p.updated_at),
            })
            .collect(),
        tree: tree_rows(&pages, &fmt),
        missing,
    }))
}

pub(super) async fn all_pages(State(state): State<AppState>, c: CallerExt, headers: HeaderMap) -> AppResult<HtmlTemplate<PagesTemplate>> {
    require_reader(&c)?;
    let fmt = Fmt::from_headers(&headers);
    let pages = reader(&state, &c).await?.list_pages().await?;
    Ok(HtmlTemplate(PagesTemplate { tr: tr(&headers), tree: tree_rows(&pages, &fmt) }))
}

// ---- Reading ----

pub(super) async fn view_page(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Path(key): Path<String>,
) -> AppResult<Response> {
    require_reader(&c)?;
    let id = page_id(&key)?;
    let r = reader(&state, &c).await?;
    let page = r.get_page(id).await?;
    let canonical = page_path(page.id, &page.slug);
    if format!("/p/{key}") != canonical {
        // Old slug or bare id: one canonical URL per page. Not permanent:
        // browsers remember that, and a page renamed back would loop.
        return Ok(Redirect::temporary(&canonical).into_response());
    }
    Ok(page_view(&state, &c, &headers, &r, page, None).await?.into_response())
}

/// The page as its screen shows it. `trash_blocked` is set when the
/// page was just refused by the trash.
async fn page_view(
    state: &AppState,
    c: &CallerExt,
    headers: &HeaderMap,
    r: &Reader,
    page: Page,
    trash_blocked: Option<TrashBlockedView>,
) -> AppResult<HtmlTemplate<PageTemplate>> {
    let id = page.id;
    let tr = tr(headers);
    let fmt = Fmt::from_headers(headers);
    let token = tiny_core::web::session_token(headers);
    let html = service::render_for_reader(state, r, &page.body, token.as_deref(), &tr).await;
    let crumbs = r.ancestors(id).await?.iter().map(PageLink::from).collect();
    let children = r.children(id).await?.iter().map(PageLink::from).collect();
    let title_key = format!("wiki:title:{}", page.title.trim().to_lowercase());
    let backlinks = r
        .backlinks(&format!("wiki:page:{id}"), Some(&title_key))
        .await?
        .into_iter()
        .filter(|b| b.page_id != id)
        .map(|b| PageLink { path: b.path(), title: b.title })
        .collect();
    let share_count = r.list_share_links(id).await?.len();
    let access = access_view(state, r, c, &page, &tr).await;
    let mut args = tiny_core::i18n::FluentArgs::new();
    args.set("by", page.updated_by.clone());
    args.set("at", fmt.datetime(&page.updated_at));
    Ok(HtmlTemplate(PageTemplate {
        meta: tr.t_args("page-meta", Some(&args)),
        tr,
        id,
        path: page_path(page.id, &page.slug),
        title: page.title,
        html,
        is_template: page.is_template,
        crumbs,
        children,
        backlinks,
        can_delete: can_delete(c),
        share_count,
        body: page.body,
        revision_id: page.revision_id,
        parent_id: page.parent_id.map(|p| p.to_string()).unwrap_or_default(),
        access,
        trash_blocked,
        error: String::new(),
    }))
}

/// Who sees `page`: names from tiny-auth's group directory (cached).
async fn access_view(state: &AppState, r: &Reader, c: &CallerExt, page: &Page, tr: &Tr) -> AccessView {
    let directory = state.auth.list_groups().await.ok().flatten();
    let name = |id: i64| {
        directory.as_ref().and_then(|d| d.iter().find(|g| g.id == id)).map(|g| g.name.clone()).unwrap_or_else(|| format!("#{id}"))
    };
    let names = |ids: &[i64]| ids.iter().map(|g| name(*g)).collect::<Vec<_>>().join(", ");
    let inherited = match r.tree().inherited(page.id) {
        Some((above, groups)) => {
            let title = r.get_page(above).await.map(|p| p.title).unwrap_or_else(|_| "…".into());
            let mut args = tiny_core::i18n::FluentArgs::new();
            args.set("page", title);
            args.set("groups", names(&groups));
            tr.t_args("access-inherited", Some(&args))
        }
        None => String::new(),
    };
    AccessView {
        is_member: !caller(c).is_some_and(|c| c.is_guest()),
        restricted_to: names(&page.group_ids),
        inherited,
        groups: directory
            .as_ref()
            .map(|d| d.iter().map(|g| GroupOption { id: g.id, name: g.name.clone(), checked: page.group_ids.contains(&g.id) }).collect())
            .unwrap_or_default(),
        directory_missing: directory.is_none(),
    }
}

/// Save who sees a page: checkboxes `group_<id>`; none ticked lifts the
/// page's own restriction.
pub(super) async fn set_access(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Path(key): Path<String>,
    Form(form): Form<std::collections::HashMap<String, String>>,
) -> AppResult<Response> {
    require_reader(&c)?;
    let Some(who) = caller(&c) else {
        return Err(AppError::Unauthorized("authentication required".into()));
    };
    let id = page_id(&key)?;
    let groups: Vec<i64> = form.keys().filter_map(|k| k.strip_prefix("group_")?.parse().ok()).collect();
    match service::set_access(&state, who, id, &groups).await {
        Ok(page) => Ok(Redirect::to(&page_path(page.id, &page.slug)).into_response()),
        Err(service::AccessError::App(e)) => Err(e),
        Err(service::AccessError::Code(code, args)) => {
            let r = reader(&state, &c).await?;
            let page = r.get_page(id).await?;
            let mut view = page_view(&state, &c, &headers, &r, page, None).await?;
            view.0.error = view.0.tr.t_code(code, &args);
            Ok((StatusCode::UNPROCESSABLE_ENTITY, view).into_response())
        }
    }
}

// ---- Sidebar ----

#[derive(Deserialize)]
pub(super) struct SidebarQuery {
    /// The page being shown; empty on other screens.
    #[serde(default)]
    current: String,
}

/// The page tree beside every wiki screen (loaded by HTMX).
pub(super) async fn sidebar(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Query(q): Query<SidebarQuery>,
) -> AppResult<HtmlTemplate<SidebarTemplate>> {
    require_reader(&c)?;
    let pages = reader(&state, &c).await?.list_pages().await?;
    Ok(HtmlTemplate(SidebarTemplate { tr: tr(&headers), rows: side_rows(&pages, q.current.trim().parse().ok()) }))
}

// ---- Editing in place ----

#[derive(Deserialize)]
pub(super) struct AutosaveInput {
    title: String,
    body: String,
    base_revision_id: i64,
}

/// Autosave from the page view (JSON). 200 `{revision_id, path, title}`;
/// 409 `{error, revision_id, updated_by}` when someone else saved in
/// between; 422 `{error}` when the title or text is not valid.
pub(super) async fn autosave_page(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Path(key): Path<String>,
    axum::Json(f): axum::Json<AutosaveInput>,
) -> AppResult<Response> {
    use axum::Json;
    use serde_json::json;
    require_reader(&c)?;
    let tr = tr(&headers);
    let id = page_id(&key)?;
    let page = reader(&state, &c).await?.get_page(id).await?;
    let input = UpdatePage {
        title: f.title,
        body: normalize(&f.body),
        parent_id: page.parent_id,
        is_template: page.is_template,
        note: String::new(),
        base_revision_id: f.base_revision_id,
    };
    if let Err(e) = input.validate() {
        return Ok((StatusCode::UNPROCESSABLE_ENTITY, Json(json!({ "error": tr.t_code(e.code, &e.args) }))).into_response());
    }
    match service::autosave(&state, id, &input.title, &input.body, input.base_revision_id, &service::author(caller(&c))).await {
        Ok(p) => Ok(Json(json!({ "revision_id": p.revision_id, "path": page_path(p.id, &p.slug), "title": p.title })).into_response()),
        Err(SaveError::Conflict(current)) => Ok((
            StatusCode::CONFLICT,
            Json(json!({ "error": tr.t("inline-conflict"), "revision_id": current.revision_id, "updated_by": current.updated_by })),
        )
            .into_response()),
        Err(SaveError::ParentCycle) => {
            Ok((StatusCode::UNPROCESSABLE_ENTITY, Json(json!({ "error": tr.t("parent-cycle") }))).into_response())
        }
        Err(SaveError::Db(e)) => Err(e.into()),
    }
}

// ---- Creating and editing ----

#[derive(Deserialize, Default)]
pub(super) struct NewPageQuery {
    #[serde(default)]
    parent: Option<i64>,
    #[serde(default)]
    title: Option<String>,
    /// `starter:<id>` or `page:<id>`.
    #[serde(default)]
    template: Option<String>,
}

async fn template_options(r: &Reader, tr: &Tr, selected: &str) -> AppResult<Vec<SelectOption>> {
    let mut out = vec![SelectOption { value: String::new(), label: tr.t("template-blank"), selected: selected.is_empty() }];
    for s in starters::STARTERS {
        let value = format!("starter:{}", s.id);
        out.push(SelectOption { selected: value == selected, label: tr.t(s.name_key), value });
    }
    for p in r.list_templates().await? {
        let value = format!("page:{}", p.id);
        out.push(SelectOption { selected: value == selected, label: p.title, value });
    }
    Ok(out)
}

pub(super) async fn new_page(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Query(q): Query<NewPageQuery>,
) -> AppResult<HtmlTemplate<EditTemplate>> {
    require_reader(&c)?;
    let tr = tr(&headers);
    let r = reader(&state, &c).await?;
    let selected = q.template.clone().unwrap_or_default();
    let body = match selected.split_once(':') {
        Some(("starter", id)) => starters::find(id).map(|s| s.body(tr.locale()).to_string()).unwrap_or_default(),
        Some(("page", id)) => match id.parse::<i64>() {
            Ok(id) => r.get_page(id).await.map(|p| p.body).unwrap_or_default(),
            Err(_) => String::new(),
        },
        _ => String::new(),
    };
    let pages = r.list_pages().await?;
    Ok(HtmlTemplate(EditTemplate {
        form: EditForm {
            action: "/new".into(),
            heading: tr.t("page-new"),
            title: q.title.unwrap_or_default(),
            body,
            note: String::new(),
            is_template: false,
            parent_options: parent_options(&pages, None, q.parent, &tr),
            base_revision_id: 0,
            cancel_url: q.parent.map(|p| format!("/p/{p}")).unwrap_or_else(|| "/".into()),
            error: String::new(),
            template_options: template_options(&r, &tr, &selected).await?,
            conflict: None,
        },
        tr,
    }))
}

#[derive(Deserialize)]
pub(super) struct PageForm {
    title: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    parent_id: String,
    #[serde(default)]
    is_template: Option<String>,
    #[serde(default)]
    note: String,
    #[serde(default)]
    base_revision_id: i64,
}

impl PageForm {
    fn parent(&self) -> Option<i64> {
        self.parent_id.trim().parse().ok()
    }
}

pub(super) async fn create_page(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Form(f): Form<PageForm>,
) -> AppResult<Response> {
    require_reader(&c)?;
    let tr = tr(&headers);
    let input = CreatePage {
        title: f.title.clone(),
        body: normalize(&f.body),
        parent_id: f.parent(),
        is_template: f.is_template.is_some(),
        note: f.note.clone(),
    };
    let r = reader(&state, &c).await?;
    // Guests write only below pages shared with them.
    let problem = input.validate().map_err(|e| tr.t_code(e.code, &e.args)).and_then(|()| match input.parent_id {
        None if !r.sees_parent(None) => Err(tr.t("page-parent-required")),
        _ => Ok(()),
    });
    if let Err(message) = problem {
        let pages = r.list_pages().await?;
        return Ok(HtmlTemplate(EditTemplate {
            form: EditForm {
                action: "/new".into(),
                heading: tr.t("page-new"),
                title: f.title,
                body: input.body,
                note: f.note,
                is_template: input.is_template,
                parent_options: parent_options(&pages, None, input.parent_id, &tr),
                base_revision_id: 0,
                cancel_url: input.parent_id.map(|p| format!("/p/{p}")).unwrap_or_else(|| "/".into()),
                error: message,
                template_options: Vec::new(),
                conflict: None,
            },
            tr,
        })
        .into_response());
    }
    if !r.sees_parent(input.parent_id) {
        return Err(AppError::NotFound("page not found".into()));
    }
    let page = service::create(&state, &input, &service::author(caller(&c))).await?;
    Ok(Redirect::to(&page_path(page.id, &page.slug)).into_response())
}

pub(super) async fn edit_page(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Path(key): Path<String>,
) -> AppResult<HtmlTemplate<EditTemplate>> {
    require_reader(&c)?;
    let tr = tr(&headers);
    let id = page_id(&key)?;
    let r = reader(&state, &c).await?;
    let page = r.get_page(id).await?;
    let pages = r.list_pages().await?;
    let path = page_path(page.id, &page.slug);
    Ok(HtmlTemplate(EditTemplate {
        form: EditForm {
            action: format!("{path}/edit"),
            heading: tr.t_var("page-edit-heading", "title", page.title.clone()),
            title: page.title,
            body: page.body,
            note: String::new(),
            is_template: page.is_template,
            parent_options: parent_options(&pages, Some(id), page.parent_id, &tr),
            base_revision_id: page.revision_id,
            cancel_url: path,
            error: String::new(),
            template_options: Vec::new(),
            conflict: None,
        },
        tr,
    }))
}

/// Browsers send CRLF; store LF.
fn normalize(body: &str) -> String {
    body.replace("\r\n", "\n")
}

pub(super) async fn save_page(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Path(key): Path<String>,
    Form(f): Form<PageForm>,
) -> AppResult<Response> {
    require_reader(&c)?;
    let tr = tr(&headers);
    let fmt = Fmt::from_headers(&headers);
    let id = page_id(&key)?;
    let r = reader(&state, &c).await?;
    let current = r.get_page(id).await?;
    let input = UpdatePage {
        title: f.title.clone(),
        body: normalize(&f.body),
        parent_id: r.resolve_parent(current.parent_id, f.parent())?,
        is_template: f.is_template.is_some(),
        note: f.note.clone(),
        base_revision_id: f.base_revision_id,
    };
    let (error, conflict, base) = match input.validate() {
        Err(e) => (tr.t_code(e.code, &e.args), None, input.base_revision_id),
        Ok(()) => match service::update(&state, id, &input, &service::author(caller(&c))).await {
            Ok(page) => return Ok(Redirect::to(&page_path(page.id, &page.slug)).into_response()),
            Err(SaveError::Conflict(current)) => (
                tr.t("conflict-explained"),
                Some(Conflict {
                    by: current.updated_by.clone(),
                    at: fmt.datetime(&current.updated_at),
                    diff: diff_lines(&current.body, &input.body),
                    current_body: current.body.clone(),
                }),
                // The next save builds on the version now in the wiki.
                current.revision_id,
            ),
            Err(SaveError::ParentCycle) => (tr.t("parent-cycle"), None, input.base_revision_id),
            Err(SaveError::Db(e)) => return Err(e.into()),
        },
    };
    let pages = r.list_pages().await?;
    let page = r.get_page(id).await?;
    let path = page_path(page.id, &page.slug);
    let status = if conflict.is_some() { StatusCode::CONFLICT } else { StatusCode::UNPROCESSABLE_ENTITY };
    Ok((
        status,
        HtmlTemplate(EditTemplate {
            form: EditForm {
                action: format!("{path}/edit"),
                heading: tr.t_var("page-edit-heading", "title", page.title.clone()),
                title: f.title,
                body: input.body,
                note: f.note,
                is_template: input.is_template,
                parent_options: parent_options(&pages, Some(id), input.parent_id, &tr),
                base_revision_id: base,
                cancel_url: path,
                error,
                template_options: Vec::new(),
                conflict,
            },
            tr,
        }),
    )
        .into_response())
}

#[derive(Deserialize)]
pub(super) struct PreviewForm {
    #[serde(default)]
    body: String,
}

/// The editor's preview tab (HTMX partial).
pub(super) async fn preview(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Form(f): Form<PreviewForm>,
) -> AppResult<HtmlTemplate<PreviewTemplate>> {
    require_reader(&c)?;
    let tr = tr(&headers);
    let token = tiny_core::web::session_token(&headers);
    let r = reader(&state, &c).await?;
    let html = service::render_for_reader(&state, &r, &normalize(&f.body), token.as_deref(), &tr).await;
    Ok(HtmlTemplate(PreviewTemplate { tr, html }))
}

// ---- History ----

pub(super) async fn history(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Path(key): Path<String>,
) -> AppResult<HtmlTemplate<HistoryTemplate>> {
    require_reader(&c)?;
    let fmt = Fmt::from_headers(&headers);
    let id = page_id(&key)?;
    let r = reader(&state, &c).await?;
    let page = r.get_page(id).await?;
    let revisions = r
        .list_revisions(id)
        .await?
        .into_iter()
        .map(|rev| RevisionRow {
            current: rev.id == page.revision_id,
            id: rev.id,
            author: rev.author,
            note: rev.note,
            at: fmt.datetime(&rev.created_at),
        })
        .collect();
    Ok(HtmlTemplate(HistoryTemplate { tr: tr(&headers), path: page_path(page.id, &page.slug), title: page.title, revisions }))
}

pub(super) async fn view_revision(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Path((key, rev)): Path<(String, i64)>,
) -> AppResult<HtmlTemplate<RevisionTemplate>> {
    require_reader(&c)?;
    let tr = tr(&headers);
    let fmt = Fmt::from_headers(&headers);
    let id = page_id(&key)?;
    let reader = reader(&state, &c).await?;
    let page = reader.get_page(id).await?;
    let r = reader.get_revision(id, rev).await?;
    let previous = reader.previous_revision(id, rev).await?;
    let diff = diff_lines(previous.as_ref().map(|p| p.body.as_str()).unwrap_or(""), &r.body);
    let token = tiny_core::web::session_token(&headers);
    let html = service::render_for_reader(&state, &reader, &r.body, token.as_deref(), &tr).await;
    Ok(HtmlTemplate(RevisionTemplate {
        path: page_path(page.id, &page.slug),
        title: page.title,
        rev: RevisionRow { current: r.id == page.revision_id, id: r.id, author: r.author, note: r.note, at: fmt.datetime(&r.created_at) },
        html,
        diff,
        has_previous: previous.is_some(),
        tr,
    }))
}

pub(super) async fn restore_revision(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Path((key, rev)): Path<(String, i64)>,
) -> AppResult<Response> {
    require_reader(&c)?;
    let tr = tr(&headers);
    let id = page_id(&key)?;
    let r = reader(&state, &c).await?;
    let page = r.get_page(id).await?;
    let old = r.get_revision(id, rev).await?;
    let input = UpdatePage {
        title: old.title,
        body: old.body,
        parent_id: page.parent_id,
        is_template: page.is_template,
        note: tr.t_var("revision-restored-note", "id", rev),
        base_revision_id: page.revision_id,
    };
    let page = service::update(&state, id, &input, &service::author(caller(&c))).await.map_err(service::save_err)?;
    Ok(Redirect::to(&page_path(page.id, &page.slug)).into_response())
}

// ---- Share links ----

/// The public address of a link that was just created; empty for a
/// stored one, whose token nobody has.
fn share_url(link: &ShareLink) -> String {
    let base = tiny_core::config::suite_apps().into_iter().find(|a| a.id == "wiki").map(|a| a.public_url).unwrap_or_default();
    link.token.as_ref().map(|t| format!("{base}/s/{t}")).unwrap_or_default()
}

async fn render_share(r: &Reader, headers: &HeaderMap, id: i64, error: String) -> AppResult<HtmlTemplate<ShareTemplate>> {
    let tr = tr(headers);
    let fmt = Fmt::from_headers(headers);
    let page = r.get_page(id).await?;
    let links = r
        .list_share_links(id)
        .await?
        .into_iter()
        .map(|l| ShareRow {
            id: l.id,
            by: l.created_by,
            created: fmt.date(&l.created_at),
            expires: l.expires_on.map(|d| fmt.date(&d)).unwrap_or_else(|| tr.t("share-no-expiry")),
        })
        .collect();
    Ok(HtmlTemplate(ShareTemplate {
        id,
        path: page_path(page.id, &page.slug),
        title: page.title,
        links,
        today: today(),
        new_url: String::new(),
        error,
        tr,
    }))
}

pub(super) async fn share_page(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Path(key): Path<String>,
) -> AppResult<HtmlTemplate<ShareTemplate>> {
    require_reader(&c)?;
    crate::api::require_member(&c)?;
    let r = reader(&state, &c).await?;
    render_share(&r, &headers, page_id(&key)?, String::new()).await
}

#[derive(Deserialize)]
pub(super) struct ShareForm {
    #[serde(default)]
    expires_on: String,
}

pub(super) async fn create_share(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Path(key): Path<String>,
    Form(f): Form<ShareForm>,
) -> AppResult<Response> {
    require_reader(&c)?;
    crate::api::require_member(&c)?;
    let id = page_id(&key)?;
    let r = reader(&state, &c).await?;
    r.check(id)?;
    let input = CreateShareLink { expires_on: Some(f.expires_on.trim().to_string()).filter(|d| !d.is_empty()) };
    if let Err(e) = input.validate() {
        let t = tr(&headers);
        return Ok(render_share(&r, &headers, id, t.t_code(e.code, &e.args)).await?.into_response());
    }
    let by = service::author(caller(&c));
    let link = db::create_share_link(&state.pool, id, &by, input.expires_on.as_deref()).await?;
    tracing::info!(target: "audit", log = "audit", event = "share_link.created", page_id = id, link_id = link.id, by = %by);
    // No redirect: this page is the only one that can show the address.
    let mut page = render_share(&r, &headers, id, String::new()).await?;
    page.0.new_url = share_url(&link);
    let mut resp = page.into_response();
    resp.headers_mut().insert("cache-control", "private, no-store".parse().unwrap());
    Ok(resp)
}

pub(super) async fn revoke_share(
    State(state): State<AppState>,
    c: CallerExt,
    Path((key, link)): Path<(String, i64)>,
) -> AppResult<Response> {
    require_reader(&c)?;
    crate::api::require_member(&c)?;
    let id = page_id(&key)?;
    reader(&state, &c).await?.check(id)?;
    db::revoke_share_link(&state.pool, id, link).await.map_err(not_found)?;
    tracing::info!(target: "audit", log = "audit", event = "share_link.revoked", page_id = id, link_id = link, by = %service::author(caller(&c)));
    Ok(Redirect::to(&format!("/p/{id}/share")).into_response())
}

/// A shared page, for anyone with the link. Nothing about the suite is
/// looked up or shown (wiki plan, decision 3).
pub(super) async fn public_page(State(state): State<AppState>, headers: HeaderMap, Path(token): Path<String>) -> AppResult<Response> {
    let tr = tr(&headers);
    let fmt = Fmt::from_headers(&headers);
    let Some(page) = db::shared_page(&state.pool, &token, &today()).await? else {
        return Err(AppError::NotFound("link not found or expired".into()));
    };
    let html = service::render_public(&page.body, &tr);
    let mut resp = HtmlTemplate(PublicTemplate {
        updated: tr.t_var("public-updated", "date", fmt.date(&page.updated_at)),
        title: page.title,
        html,
        tr,
    })
    .into_response();
    let h = resp.headers_mut();
    h.insert("x-robots-tag", "noindex".parse().unwrap());
    h.insert("referrer-policy", "no-referrer".parse().unwrap());
    h.insert("cache-control", "private, no-store".parse().unwrap());
    Ok(resp)
}

// ---- Trash ----

pub(super) async fn delete_page(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Path(key): Path<String>,
) -> AppResult<Response> {
    tiny_auth_client::require_capability(caller(&c), "wiki.pages.delete")?;
    let id = page_id(&key)?;
    let r = reader(&state, &c).await?;
    r.check(id)?;
    let by = service::author(caller(&c));
    match service::trash(&state, id, &by).await {
        Ok(()) => Ok(Redirect::to("/").into_response()),
        // Stay on the page and say which subpages are in the way. The
        // names go into the page, never into an address.
        Err(db::TrashError::SubpageAccess(blocking)) => {
            let blocked = service::TrashBlocked::new(&r, blocking);
            let (trashed, live): (Vec<_>, Vec<_>) = blocked.seen.into_iter().partition(|b| b.trashed);
            let notice = TrashBlockedView {
                live: live.into_iter().map(|b| PageLink { path: page_path(b.id, &b.slug), title: b.title }).collect(),
                trashed: trashed.into_iter().map(|b| b.title).collect(),
                hidden: blocked.hidden,
            };
            let page = r.get_page(id).await?;
            Ok((StatusCode::BAD_REQUEST, page_view(&state, &c, &headers, &r, page, Some(notice)).await?).into_response())
        }
        Err(e) => Err(service::trash_err(e, &r, &tr(&headers))),
    }
}

pub(super) async fn trash(State(state): State<AppState>, c: CallerExt, headers: HeaderMap) -> AppResult<HtmlTemplate<TrashTemplate>> {
    tiny_auth_client::require_capability(caller(&c), "wiki.pages.delete")?;
    let fmt = Fmt::from_headers(&headers);
    let rows = reader(&state, &c)
        .await?
        .list_trash()
        .await?
        .into_iter()
        .map(|t| TrashRow { id: t.id, title: t.title, by: t.deleted_by, at: fmt.datetime(&t.deleted_at) })
        .collect();
    Ok(HtmlTemplate(TrashTemplate { tr: tr(&headers), rows, days: db::TRASH_DAYS }))
}

pub(super) async fn restore_from_trash(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>) -> AppResult<Response> {
    tiny_auth_client::require_capability(caller(&c), "wiki.pages.delete")?;
    reader(&state, &c).await?.check(id)?;
    db::restore_page(&state.pool, id).await.map_err(not_found)?;
    tracing::info!(target: "audit", log = "audit", event = "page.restored", page_id = id, by = %service::author(caller(&c)));
    Ok(Redirect::to(&format!("/p/{id}")).into_response())
}

// ---- Rich editor support (ADR 34 amendment: Milkdown editor) ----

#[derive(Deserialize)]
pub(super) struct LinkSearchQuery {
    #[serde(default)]
    q: String,
}

#[derive(serde::Serialize)]
pub(super) struct LinkCandidate {
    /// What goes between `[[` and `]]`, e.g. `crm:contact:12`.
    target: String,
    title: String,
    app: String,
    kind: String,
}

/// Records for the editor's link picker: the suite search (every app,
/// the reader's permissions), restricted to kinds a wiki link can name.
pub(super) async fn link_search(
    c: CallerExt,
    headers: HeaderMap,
    Query(q): Query<LinkSearchQuery>,
) -> AppResult<axum::Json<Vec<LinkCandidate>>> {
    require_reader(&c)?;
    let query = q.q.trim();
    if query.chars().count() < 2 || tiny_core::search::fts_query(query).is_none() {
        return Ok(axum::Json(Vec::new()));
    }
    let tr = tiny_ui::suite_tr(tiny_core::i18n::resolve_locale(&headers));
    let (groups, _missing) = tiny_ui::search::fan_out(&headers, query, 6, &tr).await;
    let out = groups
        .into_iter()
        .flat_map(|g| {
            let app = g.name.clone();
            g.hits.into_iter().filter_map(move |h| {
                SuiteRef::parse(&h.target)?;
                Some(LinkCandidate {
                    title: h.title_parts.iter().map(|p| p.text.as_str()).collect(),
                    target: h.target,
                    app: app.clone(),
                    kind: h.kind,
                })
            })
        })
        .collect();
    Ok(axum::Json(out))
}

#[derive(Deserialize)]
pub(super) struct LinkLabelsInput {
    links: Vec<String>,
}

#[derive(serde::Serialize)]
pub(super) struct LinkLabel {
    text: String,
    class: &'static str,
    href: Option<String>,
}

/// How the editor shows `[[…]]` links: the same names, pages and
/// "missing" state as the rendered page, with the reader's permissions.
/// Keys are the raw link texts as sent.
pub(super) async fn link_labels(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    axum::Json(input): axum::Json<LinkLabelsInput>,
) -> AppResult<axum::Json<std::collections::HashMap<String, LinkLabel>>> {
    require_reader(&c)?;
    let raws: Vec<String> = input.links.into_iter().take(200).collect();
    let parsed: Vec<(String, crate::markdown::WikiLink)> = raws
        .into_iter()
        .filter_map(|raw| {
            let link = crate::markdown::extract_links(&format!("[[{raw}]]"), |_| None).into_iter().next()?;
            Some((raw, link))
        })
        .collect();
    let links: Vec<crate::markdown::WikiLink> = parsed.iter().map(|(_, l)| l.clone()).collect();
    let tr = tr(&headers);
    let token = tiny_core::web::session_token(&headers);
    let r = reader(&state, &c).await?;
    let drawer = service::LinkDrawer::new(&state, &r, &links, token.as_deref(), &tr).await;
    let out = parsed
        .into_iter()
        .map(|(raw, l)| {
            let d = drawer.draw(&l, &state.links);
            (raw, LinkLabel { text: d.text, class: d.class, href: d.href })
        })
        .collect();
    Ok(axum::Json(out))
}

// ---- Sidebar actions ----

#[derive(Deserialize)]
pub(super) struct MoveInput {
    /// The new parent; none for the top level.
    parent_id: Option<i64>,
}

/// Move a page in the tree (sidebar drag and drop, or its menu). JSON;
/// 422 `{error}` for a page's own subtree.
pub(super) async fn move_page(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Path(key): Path<String>,
    axum::Json(f): axum::Json<MoveInput>,
) -> AppResult<Response> {
    use axum::Json;
    use serde_json::json;
    require_reader(&c)?;
    let tr = tr(&headers);
    let id = page_id(&key)?;
    let r = reader(&state, &c).await?;
    let current = r.get_page(id).await?.parent_id;
    let parent = r.resolve_parent(current, f.parent_id)?;
    match db::move_page(&state.pool, id, parent).await {
        Ok(()) => {
            tracing::info!(target: "audit", log = "audit", event = "page.moved", page_id = id, parent_id = ?f.parent_id, by = %service::author(caller(&c)));
            Ok(Json(json!({ "ok": true })).into_response())
        }
        Err(SaveError::ParentCycle) => {
            Ok((StatusCode::UNPROCESSABLE_ENTITY, Json(json!({ "error": tr.t("parent-cycle") }))).into_response())
        }
        Err(SaveError::Db(e)) => Err(not_found(e)),
        Err(SaveError::Conflict(_)) => Err(AppError::Conflict("the page changed".into())),
    }
}

#[derive(Deserialize)]
pub(super) struct TemplateInput {
    is_template: bool,
}

/// Offer a page as a template, or stop (sidebar menu). JSON.
pub(super) async fn set_template(
    State(state): State<AppState>,
    c: CallerExt,
    Path(key): Path<String>,
    axum::Json(f): axum::Json<TemplateInput>,
) -> AppResult<Response> {
    require_reader(&c)?;
    let id = page_id(&key)?;
    reader(&state, &c).await?.check(id)?;
    db::set_template(&state.pool, id, f.is_template).await.map_err(not_found)?;
    tracing::info!(target: "audit", log = "audit", event = "page.template_changed", page_id = id, is_template = f.is_template, by = %service::author(caller(&c)));
    Ok(axum::Json(serde_json::json!({ "ok": true })).into_response())
}
