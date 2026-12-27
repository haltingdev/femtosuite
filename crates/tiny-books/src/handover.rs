//! Handing a month over to the tax adviser (ADR 88): which receipts
//! belong to it, and the ZIP with their originals and lists.
//!
//! A handover is a snapshot. The same ZIP can be made again later, and a
//! receipt that changed since is listed once more in the next handover.

use std::io::Write;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};
use sqlx::{AssertSqlSafe, SqliteConnection};
use tiny_books_api::*;
use tiny_core::csv::{defuse, quote};
use tiny_core::error::{AppError, AppResult};
use tiny_core::fmt::Fmt;
use tiny_core::i18n::{Locale, Tr};

use crate::access::Person;
use crate::i18n::validation_err;
use crate::service::{coded, files_err};
use crate::{db, AppState};

/// A receipt as it was handed over.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Snapshot {
    receipt: Receipt,
    /// Its category then, which may have another name by now.
    category: Option<Category>,
}

/// A receipt that was still in the inbox. Its file name stays here: it
/// may say something private.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, sqlx::FromRow)]
struct Open {
    id: i64,
    supplier: String,
    number: String,
    date: Option<String>,
    total_cents: Option<i64>,
    currency: String,
}

/// A month on the handover page.
#[derive(Debug, Clone, Default, PartialEq, sqlx::FromRow)]
pub struct Month {
    pub month: String,
    pub checked: i64,
    /// Dated in this month and still in the inbox.
    pub open: i64,
    /// Checked and never handed over.
    pub fresh: i64,
    /// Handed over, and changed since.
    pub changed: i64,
    /// The last handover of this month.
    pub handed_over_at: Option<String>,
}

/// The last handover each receipt was in.
const LAST: &str = "LEFT JOIN (SELECT receipt_id, MAX(handover_id), revision, reason FROM handover_receipts GROUP BY receipt_id) l
     ON l.receipt_id = r.id";

/// The months that have receipts, newest first.
pub async fn months(state: &AppState, who: &Person) -> AppResult<Vec<Month>> {
    who.require_manage()?;
    let sql = format!(
        "SELECT substr(r.receipt_date, 1, 7) AS month, SUM(r.state = 'checked') AS checked, SUM(r.state = 'inbox') AS open,
             SUM(r.state = 'checked' AND l.revision IS NULL) AS fresh,
             COALESCE(SUM(r.state = 'checked' AND l.revision < r.revision), 0) AS changed,
             (SELECT MAX(created_at) FROM handovers h WHERE h.month = substr(r.receipt_date, 1, 7)) AS handed_over_at
         FROM receipts r {LAST}
         WHERE r.receipt_date IS NOT NULL AND r.file_id IS NOT NULL AND r.state <> 'set_aside' GROUP BY 1 ORDER BY 1 DESC LIMIT 36"
    );
    Ok(sqlx::query_as(AssertSqlSafe(sql)).fetch_all(&state.pool).await?)
}

/// How many receipts in the inbox have no date, so that nobody knows
/// their month.
pub async fn undated(state: &AppState, who: &Person) -> AppResult<i64> {
    who.require_manage()?;
    let sql = "SELECT COUNT(*) FROM receipts WHERE state = 'inbox' AND receipt_date IS NULL AND file_id IS NOT NULL";
    Ok(sqlx::query_scalar(sql).fetch_one(&state.pool).await?)
}

/// The handovers, newest first, counting only what `who` may see.
pub async fn list(state: &AppState, who: &Person) -> AppResult<Vec<Handover>> {
    find(state, who, None).await
}

async fn find(state: &AppState, who: &Person, id: Option<i64>) -> AppResult<Vec<Handover>> {
    who.require_handovers()?;
    let sql = format!(
        "SELECT h.id, h.month, h.created_at, h.by, COUNT(r.id) - COALESCE(SUM(p.supplement AND r.id IS NOT NULL), 0),
             COALESCE(SUM(p.supplement AND r.id IS NOT NULL), 0)
         FROM handovers h LEFT JOIN handover_receipts p ON p.handover_id = h.id
         LEFT JOIN receipts r ON r.id = p.receipt_id AND {}
         WHERE ?1 IS NULL OR h.id = ?1 GROUP BY h.id ORDER BY h.id DESC LIMIT 200",
        who.sql("r")
    );
    let rows: Vec<(i64, String, String, String, i64, i64)> = sqlx::query_as(AssertSqlSafe(sql)).bind(id).fetch_all(&state.pool).await?;
    let row = |(id, month, created_at, by, receipts, supplements)| Handover { id, month, created_at, by, receipts, supplements };
    Ok(rows.into_iter().map(row).collect())
}

async fn one(state: &AppState, who: &Person, id: i64) -> AppResult<Handover> {
    find(state, who, Some(id)).await?.pop().ok_or_else(|| AppError::NotFound("handover not found".into()))
}

/// Which receipts go into the handover of a month, with the reason, and
/// whether they are listed apart from the month's own.
///
/// - The month's checked receipts, all of them, so that one ZIP is
///   complete.
/// - Checked ones of an earlier month that came in after that month, or a
///   later one, had been handed over.
/// - Those that changed since they were handed over, and those that were
///   set aside, whatever their month.
async fn choose(conn: &mut SqliteConnection, month: &str) -> Result<Vec<(i64, String, bool)>, sqlx::Error> {
    let sql = format!(
        "WITH k AS (
             SELECT r.id, r.state, r.receipt_date, substr(r.receipt_date, 1, 7) AS month, l.reason AS last,
                 l.reason = 'withdrawn' OR l.revision < r.revision AS changed
             FROM receipts r {LAST} WHERE r.file_id IS NOT NULL)
         SELECT id, CASE WHEN last IS NULL THEN 'new' WHEN changed THEN 'changed' ELSE 'unchanged' END AS reason, 0 AS supplement, receipt_date
             FROM k WHERE state = 'checked' AND month = ?1
         UNION ALL
         SELECT id, CASE WHEN last IS NULL THEN 'late' ELSE 'changed' END, 1, receipt_date
             FROM k WHERE state = 'checked' AND month <> ?1
                 AND (changed OR (last IS NULL AND month < ?1 AND EXISTS (SELECT 1 FROM handovers h WHERE h.month >= k.month)))
         UNION ALL
         SELECT id, 'withdrawn', 1, receipt_date FROM k WHERE state = 'set_aside' AND last <> 'withdrawn'
         ORDER BY supplement, receipt_date, id"
    );
    let rows: Vec<(i64, String, bool, Option<String>)> = sqlx::query_as(AssertSqlSafe(sql)).bind(month).fetch_all(conn).await?;
    Ok(rows.into_iter().map(|(id, reason, supplement, _)| (id, reason, supplement)).collect())
}

/// Hand a month over. When nothing is new since the last handover of the
/// month, that one is the answer.
pub async fn create(state: &AppState, who: &Person, month: &str) -> AppResult<Handover> {
    who.require_manage()?;
    check_month(month).map_err(validation_err)?;
    let mut tx = tiny_core::db::begin_write(&state.pool).await?;
    let chosen = choose(&mut tx, month).await?;
    if chosen.is_empty() {
        return Err(coded("handover-empty"));
    }
    // A receipt being corrected counts as open, whatever its month.
    let open: Vec<Open> = sqlx::query_as(
        "SELECT id, supplier, number, receipt_date AS date, total_cents, currency FROM receipts
         WHERE state = 'inbox' AND file_id IS NOT NULL AND (receipt_date IS NULL OR substr(receipt_date, 1, 7) <= ? OR file_locked_at IS NOT NULL)
         ORDER BY receipt_date IS NULL, receipt_date, id",
    )
    .bind(month)
    .fetch_all(&mut *tx)
    .await?;
    let open = serde_json::to_string(&open).map_err(|e| AppError::Internal(e.into()))?;

    if chosen.iter().all(|(_, reason, _)| reason == "unchanged") {
        let last: Option<(i64, String, i64)> = sqlx::query_as(
            "SELECT h.id, h.open, (SELECT COUNT(*) FROM handover_receipts p WHERE p.handover_id = h.id AND NOT p.supplement)
             FROM handovers h WHERE h.month = ? ORDER BY h.id DESC LIMIT 1",
        )
        .bind(month)
        .fetch_optional(&mut *tx)
        .await?;
        if let Some((id, _, _)) = last.filter(|(_, was_open, n)| *was_open == open && *n == chosen.len() as i64) {
            drop(tx);
            return one(state, who, id).await;
        }
    }

    let id = sqlx::query("INSERT INTO handovers (month, by, open) VALUES (?, ?, ?)")
        .bind(month)
        .bind(&who.label)
        .bind(&open)
        .execute(&mut *tx)
        .await?
        .last_insert_rowid();
    for (receipt, reason, supplement) in chosen {
        let receipt = Receipt { duplicates: Vec::new(), ..db::get(&mut tx, who, receipt).await? };
        let category = match receipt.category_id {
            Some(c) => Some(db::get_category(&mut tx, c).await?),
            None => None,
        };
        let (receipt_id, revision) = (receipt.id, receipt.revision);
        let snapshot = serde_json::to_string(&Snapshot { receipt, category }).map_err(|e| AppError::Internal(e.into()))?;
        sqlx::query(
            "INSERT INTO handover_receipts (handover_id, receipt_id, revision, reason, supplement, snapshot) VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(id)
        .bind(receipt_id)
        .bind(revision)
        .bind(reason)
        .bind(supplement)
        .bind(snapshot)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    tracing::info!(target: "audit", log = "audit", event = "handover.created", handover_id = id, month = %month, by = %who.label);
    one(state, who, id).await
}

// ---- The ZIP ----

/// The ZIP of a handover, in a file that is gone once it is closed.
pub struct Zip {
    pub name: String,
    pub file: std::fs::File,
    pub size: u64,
}

/// One receipt of the ZIP.
struct Item {
    receipt: Receipt,
    category: String,
    reason: String,
    supplement: bool,
    /// Where its original is in the ZIP; empty for one withdrawn.
    path: String,
}

/// A file without a name that others can't open. The system removes it
/// even when this process ends in between.
fn unnamed_file() -> std::io::Result<std::fs::File> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
    let path = std::env::temp_dir().join(format!("tiny-books-{}-{now}-{n}.zip", std::process::id()));
    let mut options = std::fs::OpenOptions::new();
    options.read(true).write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let file = options.open(&path)?;
    std::fs::remove_file(&path)?;
    Ok(file)
}

/// Letters and digits of a text, for a file name on any system.
fn slug(text: &str) -> String {
    let words = text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join("-");
    words.chars().take(40).collect::<String>().trim_end_matches('-').to_string()
}

/// `2027-03-01_Müller-GmbH_RE-1_12.pdf`: sorted by date, and the id keeps
/// two of them apart.
fn file_name(r: &Receipt) -> String {
    let extension = match r.content_type.as_str() {
        "application/pdf" => "pdf",
        "image/jpeg" => "jpg",
        "image/png" => "png",
        _ => "xml",
    };
    let parts = [r.receipt_date.clone().unwrap_or_default(), slug(&r.supplier), slug(&r.number), r.id.to_string()];
    format!("{}.{extension}", parts.into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join("_"))
}

fn category_name(tr: &Tr, c: &Category) -> String {
    match &c.key {
        Some(key) if c.name.is_empty() => tr.t_enum("category", key),
        _ => c.name.clone(),
    }
}

/// Put the ZIP together, in the reader's language. The tax adviser gets
/// neither the list of what is open nor a receipt that is no longer
/// checked.
pub async fn zip(state: &AppState, who: &Person, id: i64, tr: &Tr, fmt: &Fmt) -> AppResult<Zip> {
    let handover = one(state, who, id).await?;
    let sql = format!(
        "SELECT p.snapshot, p.reason, p.supplement FROM handover_receipts p JOIN receipts r ON r.id = p.receipt_id
         WHERE p.handover_id = ? AND {} ORDER BY p.rowid",
        who.sql("r")
    );
    let rows: Vec<(String, String, bool)> = sqlx::query_as(AssertSqlSafe(sql)).bind(id).fetch_all(&state.pool).await?;
    let mut items = Vec::new();
    for (snapshot, reason, supplement) in rows {
        let s: Snapshot = serde_json::from_str(&snapshot).map_err(|e| AppError::Internal(e.into()))?;
        let folder = tr.t(if supplement { "zip-folder-supplements" } else { "zip-folder-receipts" });
        let path = if reason == "withdrawn" { String::new() } else { format!("{folder}/{}", file_name(&s.receipt)) };
        let category = s.category.map(|c| category_name(tr, &c)).unwrap_or_default();
        items.push(Item { category, path, receipt: s.receipt, reason, supplement });
    }

    let _slot = state.zips.acquire().await.map_err(|e| AppError::Internal(e.into()))?;
    let io = |e: std::io::Error| AppError::Internal(e.into());
    let mut zip = zip::ZipWriter::new(unnamed_file().map_err(io)?);
    let (month, supplements): (Vec<&Item>, Vec<&Item>) = items.iter().partition(|i| !i.supplement);
    zip = add(zip, format!("{}.csv", tr.t("zip-list-receipts")), csv(&month, tr, fmt).into_bytes()).await?;
    if !supplements.is_empty() {
        zip = add(zip, format!("{}.csv", tr.t("zip-list-supplements")), csv(&supplements, tr, fmt).into_bytes()).await?;
    }
    if who.manages {
        let open: String = sqlx::query_scalar("SELECT open FROM handovers WHERE id = ?").bind(id).fetch_one(&state.pool).await?;
        let open: Vec<Open> = serde_json::from_str(&open).map_err(|e| AppError::Internal(e.into()))?;
        if !open.is_empty() {
            zip = add(zip, format!("{}.csv", tr.t("zip-list-open")), open_csv(&open, tr).into_bytes()).await?;
        }
    }
    // As this app: `who` may see each of them, which was asked above, and
    // tiny-files would ask us once more for every file.
    let files = state.files_as_app();
    for i in items.into_iter().filter(|i| !i.path.is_empty()) {
        let file = i.receipt.file_id.ok_or_else(|| coded("file-missing"))?;
        let content = files.download(file).await.map_err(files_err)?;
        zip = add(zip, i.path, content).await?;
    }
    let mut file = tokio::task::spawn_blocking(move || zip.finish())
        .await
        .map_err(|e| AppError::Internal(e.into()))?
        .map_err(|e| AppError::Internal(e.into()))?;
    let size = file.metadata().map_err(io)?.len();
    std::io::Seek::rewind(&mut file).map_err(io)?;
    tracing::info!(target: "audit", log = "audit", event = "handover.downloaded", handover_id = id, by = %who.label);
    Ok(Zip { name: format!("{}-{}.zip", tr.t("zip-name"), handover.month), file, size })
}

type Writer = zip::ZipWriter<std::fs::File>;

/// Add one file, away from the request threads. Nothing is compressed:
/// photos and PDFs already are.
async fn add(mut zip: Writer, path: String, content: Vec<u8>) -> AppResult<Writer> {
    let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    tokio::task::spawn_blocking(move || {
        zip.start_file(path, options)?;
        zip.write_all(&content)?;
        Ok::<_, zip::result::ZipError>(zip)
    })
    .await
    .map_err(|e| AppError::Internal(e.into()))?
    .map_err(|e| AppError::Internal(e.into()))
}

/// How a spreadsheet in the reader's language opens a list by itself:
/// semicolons and decimal commas in German, and a mark for UTF-8.
struct Sheet {
    out: String,
    separator: char,
}

impl Sheet {
    fn new(tr: &Tr) -> Sheet {
        Sheet { out: "\u{feff}".into(), separator: if tr.locale() == Locale::De { ';' } else { ',' } }
    }

    fn row(&mut self, cells: &[String]) {
        let cells: Vec<String> = cells.iter().map(|c| quote(c, self.separator)).collect();
        self.out.push_str(&cells.join(&self.separator.to_string()));
        self.out.push_str("\r\n");
    }
}

/// A number for a cell. It may start with a minus, so it isn't defused.
fn number(text: String, tr: &Tr) -> String {
    if tr.locale() == Locale::De {
        text.replace('.', ",")
    } else {
        text
    }
}

fn typed(text: &str) -> String {
    defuse(text).into_owned()
}

/// One row per receipt and tax rate, so that the columns can be summed.
/// What belongs to the whole receipt is only in its first row. One that
/// was withdrawn has no amounts.
fn csv(items: &[&Item], tr: &Tr, fmt: &Fmt) -> String {
    let columns = [
        "csv-id",
        "csv-date",
        "csv-supplier",
        "csv-vat-id",
        "csv-number",
        "csv-service-from",
        "csv-service-to",
        "csv-category",
        "csv-tax-case",
        "csv-rate",
        "csv-net",
        "csv-tax",
        "csv-gross",
        "csv-currency",
        "csv-booked",
        "csv-paid",
        "csv-payments",
        "csv-file",
        "csv-reason",
    ];
    let mut sheet = Sheet::new(tr);
    sheet.row(&columns.map(|c| tr.t(c)));
    let cents = |c: i64| number(cents_text(c), tr);
    for i in items {
        let r = &i.receipt;
        let withdrawn = i.reason == "withdrawn";
        let taxes = if withdrawn || r.taxes.is_empty() { &[TaxLine::default()][..] } else { &r.taxes[..] };
        for (n, t) in taxes.iter().enumerate() {
            let first = |text: String| if n == 0 && !withdrawn { text } else { String::new() };
            let amount = |text: String| if withdrawn { String::new() } else { text };
            let payments = r.payments.iter().map(|p| format!("{}: {}", p.paid_on, cents(p.amount_cents))).collect::<Vec<_>>().join(" / ");
            sheet.row(&[
                r.id.to_string(),
                r.receipt_date.clone().unwrap_or_default(),
                typed(&r.supplier),
                typed(&r.supplier_vat_id),
                typed(&r.number),
                r.service_from.clone().unwrap_or_default(),
                r.service_to.clone().unwrap_or_default(),
                typed(&i.category),
                tr.t_enum("tax-case", &r.tax_case),
                amount(number(rate_text(t.rate_bp), tr)),
                amount(cents(t.net_cents)),
                amount(cents(t.tax_cents)),
                amount(cents(t.gross_cents)),
                r.currency.clone(),
                first(r.booked_cents.map(cents).unwrap_or_default()),
                first(tr.t_enum("payment", r.payment_state())),
                first(payments),
                i.path.clone(),
                reason(i, tr, fmt),
            ]);
        }
    }
    sheet.out
}

/// Why a receipt is in the list, unless it is simply new.
fn reason(i: &Item, tr: &Tr, fmt: &Fmt) -> String {
    match (i.reason.as_str(), &i.receipt.handed_over_at) {
        ("new" | "unchanged", _) => String::new(),
        ("changed" | "withdrawn", Some(at)) => tr.t_var(&format!("reason-{}", i.reason), "date", fmt.day(at)),
        _ => tr.t_enum("reason", "late"),
    }
}

fn open_csv(open: &[Open], tr: &Tr) -> String {
    let mut sheet = Sheet::new(tr);
    sheet.row(&["csv-id", "csv-date", "csv-supplier", "csv-number", "csv-gross", "csv-currency"].map(|c| tr.t(c)));
    for o in open {
        sheet.row(&[
            o.id.to_string(),
            o.date.clone().unwrap_or_default(),
            typed(&o.supplier),
            typed(&o.number),
            o.total_cents.map(|c| number(cents_text(c), tr)).unwrap_or_default(),
            o.currency.clone(),
        ]);
    }
    sheet.out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::tr_for;

    fn item(reason: &str) -> Item {
        let receipt = Receipt {
            id: 7,
            supplier: "=Müller; \"Söhne\"".into(),
            number: "../RE/2027 1".into(),
            receipt_date: Some("2027-03-01".into()),
            currency: "EUR".into(),
            total_cents: Some(1297),
            tax_case: "standard".into(),
            content_type: "application/pdf".into(),
            handed_over_at: Some("2027-04-02T10:00:00.000Z".into()),
            taxes: vec![
                TaxLine { rate_bp: 1900, net_cents: 1000, tax_cents: 190, gross_cents: 1190 },
                TaxLine { rate_bp: 700, net_cents: 100, tax_cents: 7, gross_cents: 107 },
            ],
            payments: vec![Payment { id: 1, paid_on: "2027-03-02".into(), amount_cents: 1297, from_bank: false }],
            paid_cents: 1297,
            ..Default::default()
        };
        Item { path: file_name(&receipt), receipt, category: "Büro".into(), reason: reason.into(), supplement: false }
    }

    #[test]
    fn names_are_safe_on_any_system() {
        assert_eq!(item("new").path, "2027-03-01_Müller-Söhne_RE-2027-1_7.pdf");
        assert_eq!(file_name(&Receipt { id: 3, supplier: "\u{202e}..\\".into(), ..Default::default() }), "3.xml");
        assert_eq!(slug(&"abc ".repeat(40)).chars().count(), 39);
    }

    #[test]
    fn the_list_can_be_summed_and_runs_nothing() {
        let (tr, fmt) = (tr_for(Locale::De), Fmt::new(Locale::De));
        let text = csv(&[&item("changed")], &tr, &fmt);
        assert!(text.starts_with('\u{feff}'));
        let rows = tiny_core::csv::parse_rows(&text, ';');
        assert!(rows.iter().all(|(_, r)| r.len() == 19), "{rows:?}");
        let (a, b) = (&rows[1].1, &rows[2].1);
        assert_eq!(a[2], "'=Müller; \"Söhne\"");
        assert_eq!(
            (&a[9..13], &b[9..13]),
            (&["19", "10,00", "1,90", "11,90"].map(String::from)[..], &["7", "1,00", "0,07", "1,07"].map(String::from)[..])
        );
        assert_eq!((a[16].as_str(), b[16].as_str()), ("2027-03-02: 12,97", ""), "once per receipt");
        assert!(a[18].ends_with("am 02.04.2027 geändert"), "{a:?}");

        let gone = csv(&[&item("withdrawn")], &tr, &fmt);
        assert!(!gone.contains("10,00") && gone.contains("RE/2027 1"), "{gone}");
        let english = csv(&[&item("new")], &tr_for(Locale::En), &Fmt::new(Locale::En));
        assert!(english.contains(",19,10.00,1.90,11.90,"), "{english}");
    }

    #[test]
    fn the_file_has_no_name() {
        let mut f = unnamed_file().unwrap();
        f.write_all(b"x").unwrap();
        assert_eq!(f.metadata().unwrap().len(), 1);
    }
}
