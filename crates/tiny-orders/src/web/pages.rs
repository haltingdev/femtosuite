//! Web UI: Pages.

use super::*;

// ---- Pages ----

pub(super) async fn dashboard(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    headers: HeaderMap,
) -> AppResult<HtmlTemplate<DashboardTemplate>> {
    let fmt = Fmt::from_headers(&headers);
    let tr = tr(&headers);
    let stats = db::stats(&state.pool).await?;
    let (mut orders, mut invoices) = (Vec::new(), Vec::new());
    if tiny_core::features::on("orders.sources") {
        orders = db::list_orders(&state.pool, &ListOrdersParams::default()).await?;
    } else {
        invoices = db::list_invoices(&state.pool).await?;
        invoices.truncate(5);
    }
    let invoices = enrich_invoices(&state.pool, &state.crm, invoices).await;
    let invoices = invoices.iter().map(|i| InvoiceRow::from_invoice(i, "/", &fmt, &tr)).collect();
    let recent: Vec<OrderRow> =
        enrich_orders(&state.pool, &state.crm, orders).await.iter().take(5).map(|o| OrderRow::from_order(o, &fmt, &tr)).collect();
    let has_recent = !recent.is_empty();
    // ADR 15: totals are grouped by currency, never summed across.
    let revenue_lines: Vec<String> = stats.revenue.iter().map(|a| fmt.money(a.cents, &a.currency)).collect();
    let outstanding_lines: Vec<String> = stats.outstanding.iter().map(|a| fmt.money(a.cents, &a.currency)).collect();
    let has_revenue = !revenue_lines.is_empty();
    let has_outstanding = !outstanding_lines.is_empty();
    Ok(HtmlTemplate(DashboardTemplate {
        tr,
        stats,
        revenue_lines,
        has_revenue,
        outstanding_lines,
        has_outstanding,
        recent,
        has_recent,
        invoices,
        can_issue: crate::can_issue(&caller),
        can_manage_sources: caller.as_ref().is_some_and(|c| c.0.can("orders.sources.manage")),
    }))
}

pub(super) async fn orders_page(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    headers: HeaderMap,
    Query(flash): Query<FlashParams>,
) -> AppResult<HtmlTemplate<OrdersTemplate>> {
    let fmt = Fmt::from_headers(&headers);
    let tr = tr(&headers);
    let params = ListOrdersParams::default();
    let orders = db::list_orders(&state.pool, &params).await?;
    let rows: Vec<OrderRow> =
        enrich_orders(&state.pool, &state.crm, orders).await.iter().map(|o| OrderRow::from_order(o, &fmt, &tr)).collect();
    let has_orders = !rows.is_empty();
    let has_fetch_sources = db::list_sources(&state.pool).await?.iter().any(|s| s.enabled && s.can_fetch());
    let can_manage_sources = caller.as_ref().is_some_and(|c| c.0.can("orders.sources.manage"));
    Ok(HtmlTemplate(OrdersTemplate {
        can_issue: crate::can_issue(&caller),
        tr: tr.clone(),
        orders: rows,
        has_orders,
        flash: flash_view(&flash, &tr),
        has_fetch_sources,
        can_manage_sources,
    }))
}

pub(super) async fn order_detail(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> AppResult<HtmlTemplate<OrderDetailTemplate>> {
    let fmt = Fmt::from_headers(&headers);
    let order = db::get_order(&state.pool, id).await?;
    let lines = db::list_lines(&state.pool, id).await?;
    let enriched = enrich_orders(&state.pool, &state.crm, vec![order]).await.into_iter().next().expect("one order");
    let invoice = db::invoice_for_order(&state.pool, id).await?;
    let line_rows: Vec<LineRow> = lines
        .iter()
        .map(|l| LineRow {
            sku: l.sku.clone(),
            name: l.name.clone(),
            quantity: l.quantity,
            unit_price: fmt.money(l.unit_price_cents, &enriched.currency),
            line_total: fmt.money(l.unit_price_cents * l.quantity, &enriched.currency),
        })
        .collect();
    let has_lines = !line_rows.is_empty();
    let has_invoice = invoice.is_some();
    Ok(HtmlTemplate(OrderDetailTemplate {
        can_issue: crate::can_issue(&caller),
        tr: tr(&headers),
        id: enriched.id,
        external_id: enriched.external_id,
        ordered_at: fmt.datetime(&enriched.ordered_at),
        customer: enriched.customer_name.clone().unwrap_or_else(|| enriched.customer_email.clone()),
        status: enriched.status,
        total: fmt.money(enriched.total_cents, &enriched.currency),
        lines: line_rows,
        has_lines,
        has_invoice,
        invoice_id: invoice.as_ref().map(|i| i.id).unwrap_or(0),
        invoice_number: invoice.as_ref().map(|i| i.display_number()).unwrap_or_default(),
        invoice_status: invoice.as_ref().map(|i| i.status.clone()).unwrap_or_default(),
        invoice_amount: invoice.as_ref().map(|i| fmt.money(i.amount_cents, &i.currency)).unwrap_or_default(),
        invoice_due: invoice.as_ref().map(|i| fmt.date(&i.due_date)).unwrap_or_default(),
    }))
}

pub(super) async fn invoices_page(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    headers: HeaderMap,
) -> AppResult<HtmlTemplate<InvoicesTemplate>> {
    let fmt = Fmt::from_headers(&headers);
    let tr = tr(&headers);
    let invoices = db::list_invoices(&state.pool).await?;
    let rows: Vec<InvoiceRow> = enrich_invoices(&state.pool, &state.crm, invoices)
        .await
        .iter()
        .map(|i| InvoiceRow::from_invoice(i, "/invoices", &fmt, &tr))
        .collect();
    let has_invoices = !rows.is_empty();
    let overdue = db::overdue_invoices(&state.pool, &crate::clock::today().to_string()).await?.len();
    Ok(HtmlTemplate(InvoicesTemplate {
        can_issue: crate::can_issue(&caller),
        can_record: crate::can_record_payments(&caller),
        tr,
        invoices: rows,
        has_invoices,
        overdue,
    }))
}
