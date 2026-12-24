//! Bank matching (plan bank-matching.md): a statement is imported once
//! however often it is uploaded, confirming records payments, payments
//! entered by hand are linked, and only people who record payments see
//! any of it.

#![allow(linker_messages, reason = "macOS notes the large unwind table")]

use axum::http::HeaderMap;
use serde_json::{json, Value};
use sqlx::SqlitePool;
use tiny_crm_client::api::{BillingDetails, CreateCompany};
use tiny_crm_client::TinyCrmClient;

struct World {
    base: String,
    http: reqwest::Client,
    pool: SqlitePool,
    company: i64,
}

fn entry(date: &str, amount: &str, name: &str, purpose: &str) -> String {
    format!(
        r#"<Ntry><Amt Ccy="EUR">{amount}</Amt><CdtDbtInd>CRDT</CdtDbtInd><Sts><Cd>BOOK</Cd></Sts><BookgDt><Dt>{date}</Dt></BookgDt>
<NtryDtls><TxDtls><RltdPties><Dbtr><Pty><Nm>{name}</Nm></Pty></Dbtr></RltdPties><RmtInf><Ustrd>{purpose}</Ustrd></RmtInf></TxDtls></NtryDtls></Ntry>"#
    )
}

fn statement(entries: &[String]) -> Vec<u8> {
    format!(
        r#"<Document xmlns="urn:iso:std:iso:20022:tech:xsd:camt.053.001.08"><BkToCstmrStmt><Stmt>
<Acct><Id><IBAN>DE89370400440532013000</IBAN></Id></Acct>{}</Stmt></BkToCstmrStmt></Document>"#,
        entries.concat()
    )
    .into_bytes()
}

impl World {
    async fn boot(name: &str) -> World {
        let dir = std::env::temp_dir().join(format!("tiny-orders-bank-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db = |file: &str| format!("sqlite:{}", dir.join(file).display());
        let crm_pool = tiny_core::db::init_pool(&db("crm.db"), tiny_crm::migrator()).await.unwrap();
        let settings = tiny_crm::mail::MailSettings::for_tests(dir.join("mail"));
        let (crm_addr, _) =
            tiny_crm::spawn_ephemeral_with_auth(crm_pool, settings, tiny_auth_client::AuthClient::disabled()).await.unwrap();
        let crm = TinyCrmClient::new(format!("http://{crm_addr}"));
        let company = crm.create_company(&CreateCompany { name: "Acme GmbH".into() }).await.unwrap().id;
        let billing = BillingDetails {
            street: "Industriestr. 7".into(),
            postcode: "80331".into(),
            city: "München".into(),
            country: "DE".into(),
            invoice_email: "rechnung@acme.test".into(),
            ..Default::default()
        };
        crm.save_company_billing(company, &billing).await.unwrap();
        let pool = tiny_core::db::init_pool(&db("orders.db"), tiny_orders::migrator()).await.unwrap();
        let seller = tiny_orders_api::Seller {
            name: "Tiny GmbH".into(),
            street: "Hauptstr. 1".into(),
            postcode: "10115".into(),
            city: "Berlin".into(),
            country: "DE".into(),
            vat_id: "DE123456789".into(),
            email: "billing@example.com".into(),
            phone: "+49 30 1234567".into(),
            iban: "DE89 3704 0044 0532 0130 00".into(),
            ..Default::default()
        };
        tiny_orders::db::save_seller(&pool, &seller).await.unwrap();
        let link = tiny_orders::crm::CrmLink::new(format!("http://{crm_addr}"));
        let (addr, _) = tiny_orders::spawn_ephemeral(pool.clone(), link).await.unwrap();
        World { base: format!("http://{addr}"), http: reqwest::Client::new(), pool, company }
    }

    async fn call(&self, method: reqwest::Method, path: &str, body: Value) -> Value {
        let r = self.http.request(method, format!("{}/api/v1{path}", self.base)).json(&body).send().await.unwrap();
        assert!(r.status().is_success(), "{path}: {}", r.text().await.unwrap());
        r.json().await.unwrap_or(Value::Null)
    }

    /// An issued invoice of `net` euros: (id, number, gross in cents).
    async fn invoice(&self, net: i64) -> (i64, String, i64) {
        let draft = self.call(reqwest::Method::POST, "/invoices", json!({"crm_company_id": self.company})).await;
        let id = draft["id"].as_i64().unwrap();
        let body = json!({"crm_company_id": self.company, "currency": "EUR", "tax_case": "standard", "service_from": "2026-01-01",
            "service_to": "2026-01-31", "due_date": "2026-02-15", "note": "",
            "lines": [{"text": "Work", "quantity_milli": 1000, "unit": "h", "unit_price_cents": net * 100, "tax": "19"}]});
        self.call(reqwest::Method::PUT, &format!("/invoices/{id}"), body).await;
        self.call(reqwest::Method::POST, &format!("/invoices/{id}/issue"), json!({})).await;
        let inv = tiny_orders::db::get_invoice(&self.pool, id).await.unwrap();
        (id, inv.number.unwrap(), inv.amount_cents)
    }

    async fn upload(&self, files: Vec<Vec<u8>>) -> String {
        let form = files.into_iter().fold(reqwest::multipart::Form::new(), |form, f| {
            form.part("file", reqwest::multipart::Part::bytes(f).file_name("statement.xml"))
        });
        self.http.post(format!("{}/bank/import", self.base)).multipart(form).send().await.unwrap().text().await.unwrap()
    }

    async fn page(&self, path: &str) -> String {
        self.http.get(format!("{}{path}", self.base)).send().await.unwrap().text().await.unwrap()
    }

    async fn post(&self, path: &str, fields: &[(&str, &str)]) -> String {
        let body: Vec<String> = fields.iter().map(|(k, v)| format!("{k}={}", tiny_core::web::urlencode(v))).collect();
        let r = self
            .http
            .post(format!("{}{path}", self.base))
            .header("content-type", "application/x-www-form-urlencoded")
            .body(body.join("&"))
            .send()
            .await
            .unwrap();
        assert!(r.status().is_success(), "{path}: {}", r.status());
        r.text().await.unwrap()
    }

    async fn status(&self, invoice: i64) -> String {
        tiny_orders::db::get_invoice(&self.pool, invoice).await.unwrap().status
    }

    async fn count(&self, table: &str) -> i64 {
        sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT COUNT(*) FROM {table}"))).fetch_one(&self.pool).await.unwrap()
    }
}

/// The values of the page's suggestions: (sure, value).
fn suggestions(html: &str) -> Vec<(bool, String)> {
    html.split("name=\"match\" value=\"")
        .skip(1)
        .map(|rest| {
            let (value, tail) = rest.split_once('"').unwrap();
            (tail.starts_with(" checked"), value.to_string())
        })
        .collect()
}

fn euros(cents: i64) -> String {
    format!("{}.{:02}", cents / 100, cents % 100)
}

#[tokio::test]
async fn a_statement_is_imported_once_and_confirmed_together() {
    let w = World::boot("flow").await;
    let (a, a_no, a_gross) = w.invoice(100).await;
    let (b, b_no, b_gross) = w.invoice(200).await;
    let outgoing = entry("2026-03-02", "50.00", "Landlord", "Rent").replace("CRDT", "DBIT");
    let same = entry("2026-03-03", "9.99", "Someone", "Gift");
    let first = [
        entry("2026-03-01", &euros(a_gross), "X", &format!("Rechnung {}", a_no.replace('-', " "))),
        outgoing.clone(),
        same.clone(),
        same.clone(),
    ];
    assert!(!w.page("/reminders").await.contains("Bank data"));
    let html = w.upload(vec![statement(&first)]).await;
    assert!(html.contains("3 incoming payments added") && html.contains("1 outgoing payment was not stored"), "{html}");
    assert!(!html.contains("another account"), "{html}");
    assert!(w.page("/reminders").await.contains("Bank data up to 2026-03-03"));
    let stored: String =
        sqlx::query_scalar("SELECT group_concat(payer_name || purpose) FROM bank_transactions").fetch_one(&w.pool).await.unwrap();
    assert!(!stored.contains("Landlord") && !stored.contains("Rent"), "{stored}");

    // The same days again, and an overlapping file next to it.
    let both = entry("2026-03-04", &euros(b_gross), "Y", &b_no);
    let html = w.upload(vec![statement(&first), statement(&[same.clone(), same.clone(), both])]).await;
    assert!(html.contains("1 incoming payment added") && html.contains("5 were already there"), "{html}");
    assert_eq!(w.count("bank_transactions").await, 4, "two equal payments stay two");
    assert_eq!(w.count("invoice_payments").await, 0, "an import books nothing");

    // Confirm the ticked ones together, twice (a second click).
    let sure: Vec<String> = suggestions(&html).into_iter().filter(|s| s.0).map(|s| s.1).collect();
    assert_eq!(sure.len(), 2, "{html}");
    let fields: Vec<(&str, &str)> = sure.iter().map(|v| ("match", v.as_str())).collect();
    let html = w.post("/bank/confirm", &fields).await;
    assert!(html.contains("2 payments assigned"), "{html}");
    let html = w.post("/bank/confirm", &fields).await;
    assert!(html.contains("already been assigned"), "{html}");
    assert_eq!((w.status(a).await.as_str(), w.status(b).await.as_str(), w.count("invoice_payments").await), ("paid", "paid", 2));
    let invoice = w.page(&format!("/invoices/{a}")).await;
    assert!(invoice.contains("2026-03-01") && invoice.contains("<span class=\"tag is-light\">Bank</span>"), "{invoice}");

    // Deleting the payment frees the transaction.
    let payment: i64 =
        sqlx::query_scalar("SELECT id FROM invoice_payments WHERE invoice_id = ?1").bind(a).fetch_one(&w.pool).await.unwrap();
    w.post(&format!("/web/invoices/{a}/payments/{payment}/delete"), &[]).await;
    assert_eq!(w.status(a).await, "sent");
    assert_eq!(suggestions(&w.page("/bank").await).len(), 1);
}

#[tokio::test]
async fn payments_entered_by_hand_are_linked_and_the_rest_is_assigned_by_number() {
    let w = World::boot("hand").await;
    let (a, a_no, a_gross) = w.invoice(100).await;
    let (b, b_no, b_gross) = w.invoice(200).await;
    w.call(reqwest::Method::POST, &format!("/invoices/{a}/payments"), json!({"paid_on": "2026-03-02", "amount_cents": a_gross})).await;
    let html = w
        .upload(vec![statement(&[
            entry("2026-03-01", &euros(a_gross), "Acme", &a_no),
            entry("2026-03-05", &euros(b_gross + 500), "Unknown", "thanks"),
        ])])
        .await;
    let found = suggestions(&html);
    assert_eq!(found.len(), 1, "{html}");
    assert!(found[0].0 && found[0].1.contains(":link:") && html.contains("Already recorded by hand on 2026-03-02"), "{html}");
    w.post("/bank/confirm", &[("match", &found[0].1)]).await;
    assert_eq!((w.count("invoice_payments").await, w.count("bank_matches").await), (1, 1));

    // By number, as people type it: only what is open goes on it.
    let id: i64 = sqlx::query_scalar("SELECT id FROM bank_transactions WHERE purpose = 'thanks'").fetch_one(&w.pool).await.unwrap();
    let html = w.post(&format!("/bank/{id}/assign"), &[("number", "RE-1999-0001")]).await;
    assert!(html.contains("There is no invoice"), "{html}");
    let html = w.post(&format!("/bank/{id}/assign"), &[("number", &b_no.to_lowercase())]).await;
    assert_eq!(w.status(b).await, "paid");
    assert!(html.contains("5.00 EUR of it is not assigned yet"), "{html}");
    let html = w.post(&format!("/bank/{id}/assign"), &[("number", &b_no)]).await;
    assert!(html.contains("Less is open on invoice"), "{html}");

    // The rest is set aside; what paid an invoice keeps its text.
    w.post(&format!("/bank/{id}/set-aside"), &[]).await;
    assert!(w.page("/bank").await.contains("Every payment is assigned"));
    assert!(w.page("/bank?view=set_aside").await.contains("thanks"));
}

#[tokio::test]
async fn an_invoice_paid_in_between_is_refused() {
    let w = World::boot("stale").await;
    let (a, a_no, a_gross) = w.invoice(100).await;
    let html = w.upload(vec![statement(&[entry("2026-03-01", &euros(a_gross), "Acme", &a_no)])]).await;
    let value = suggestions(&html).remove(0).1;
    w.call(reqwest::Method::POST, &format!("/invoices/{a}/payments"), json!({"paid_on": "2026-08-01", "amount_cents": a_gross})).await;
    let html = w.post("/bank/confirm", &[("match", &value)]).await;
    assert!(html.contains("Less is open on invoice"), "{html}");
    assert_eq!((w.count("invoice_payments").await, w.count("bank_matches").await), (1, 0));
}

#[tokio::test]
async fn setting_aside_clears_the_text_and_a_new_import_does_not_bring_it_back() {
    let w = World::boot("aside").await;
    let file = statement(&[entry("2026-03-01", "12.00", "Grandma", "Birthday")]);
    w.upload(vec![file.clone()]).await;
    w.post("/bank/1/set-aside", &[]).await;
    let text = || async {
        sqlx::query_scalar::<_, String>("SELECT payer_name || payer_iban || purpose FROM bank_transactions")
            .fetch_one(&w.pool)
            .await
            .unwrap()
    };
    assert_eq!(text().await, "");
    let html = w.upload(vec![file.clone()]).await;
    assert!(html.contains("Nothing new") && !html.contains("Grandma"), "{html}");
    assert_eq!(text().await, "");
    w.post("/bank/1/take-back", &[]).await;
    assert!(w.upload(vec![file]).await.contains("Birthday"));
}

#[tokio::test]
async fn bad_files_import_nothing() {
    let w = World::boot("bad").await;
    let good = statement(&[entry("2026-03-01", "12.00", "A", "B")]);
    for (files, message) in [
        (vec![], "Choose a file first"),
        (vec![vec![]], "Choose a file first"),
        (vec![good.clone(), b"<html/>".to_vec()], "not a CAMT statement"),
        (vec![good.clone(), b"Datum;Betrag".to_vec()], "one at a time"),
        (vec![b"%PDF-1.7".to_vec()], "This is a PDF"),
        (vec![b"PK\x03\x04 xl/workbook.xml".to_vec()], "Excel file"),
        (vec![b"PK\x03\x04".to_vec()], "ZIP file"),
        (vec![vec![b' '; 10 * 1024 * 1024 + 1]], "too large"),
        (vec![vec![b' '; 41 * 1024 * 1024]], "too large"),
    ] {
        let html = w.upload(files).await;
        assert!(html.contains(message), "{message}: {html}");
    }
    assert_eq!((w.count("bank_transactions").await, w.count("bank_imports").await), (0, 0));
    let other = String::from_utf8(good).unwrap().replace("DE89370400440532013000", "DE02120300000000202051");
    assert!(w.upload(vec![other.into_bytes()]).await.contains("another account"));
}

/// The form a CSV page would send: its file and its chosen columns.
fn csv_fields(html: &str, file: &str) -> Vec<(String, String)> {
    let mut out = vec![("data".to_string(), file.to_string()), ("delimiter".into(), "semicolon".into())];
    for select in html.split("name=\"col_").skip(1) {
        let (index, rest) = select.split_once('"').unwrap();
        let options = rest.split_once("</select>").unwrap().0;
        let chosen = options.split("<option value=\"").find(|o| o.contains(" selected")).unwrap();
        out.push((format!("col_{index}"), chosen.split_once('"').unwrap().0.to_string()));
    }
    out
}

fn refs(fields: &[(String, String)]) -> Vec<(&str, &str)> {
    fields.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect()
}

#[tokio::test]
async fn a_csv_is_checked_first_and_its_columns_are_remembered() {
    let w = World::boot("csv").await;
    let (_, a_no, a_gross) = w.invoice(100).await;
    let amount = euros(a_gross).replace('.', ",");
    let file = format!("Tag;Wer;Wofuer;Wert\n01.03.2026;Acme GmbH;{a_no};{amount}\n02.03.2026;Vermieter;Miete;-50,00\n");
    let html = w.upload(vec![file.clone().into_bytes()]).await;
    assert!(html.contains("1 new incoming payment") && html.contains("1 outgoing payment will not be stored"), "{html}");
    assert!(!html.contains("last time"), "{html}");
    assert_eq!(w.count("bank_transactions").await, 0, "nothing is stored before the import");

    // The app can't know what "Wer" and "Wofuer" are; a person says so.
    let mut fields = csv_fields(&html, &file);
    assert_eq!(fields[2..].iter().map(|f| f.1.as_str()).collect::<Vec<_>>(), ["date", "ignore", "ignore", "amount"]);
    fields[3].1 = "name".into();
    fields[4].1 = "purpose".into();
    let html = w.post("/bank/csv/preview", &refs(&fields)).await;
    assert!(html.contains("Acme GmbH") && html.contains(&a_no), "{html}");
    let html = w.post("/bank/csv/import", &refs(&fields)).await;
    assert!(html.contains("1 incoming payment added") && suggestions(&html)[0].0, "{html}");

    // The next file with this header needs no answer.
    let next = "Tag;Wer;Wofuer;Wert\n05.03.2026;Beta;hello;7,00\n";
    let html = w.upload(vec![next.as_bytes().to_vec()]).await;
    assert!(html.contains("last time") && html.contains("hello"), "{html}");
    let html = w.upload(vec![file.into_bytes()]).await;
    assert!(html.contains("No new incoming payments") && html.contains("1 was already there"), "{html}");
}

#[tokio::test]
async fn the_same_payment_from_two_formats_is_left_out() {
    let w = World::boot("formats").await;
    let camt = |purpose: &str| statement(&[entry("2026-03-01", "12.00", "Acme GmbH", purpose)]);
    w.upload(vec![camt("Invoice 7 from bank")]).await;

    // CSV after CAMT: not ticked, and not imported without the tick.
    let file = "Buchungstag;Betrag;Name;Verwendungszweck\n01.03.2026;12,00;ACME;SEPA Invoice 7\n01.03.2026;12,00;Zeta;Other\n";
    let html = w.upload(vec![file.as_bytes().to_vec()]).await;
    assert!(html.contains("Probably there already") && html.contains("name=\"take\" value=\"2\"> "), "{html}");
    let mut fields = csv_fields(&html, file);
    w.post("/bank/csv/import", &refs(&fields)).await;
    assert_eq!(w.count("bank_transactions").await, 2, "Zeta is another payer");
    fields.push(("take".into(), "2".into()));
    w.post("/bank/csv/import", &refs(&fields)).await;
    assert_eq!(w.count("bank_transactions").await, 3);

    // CAMT after CSV has no preview: it says so and offers it.
    let w = World::boot("formats2").await;
    w.post("/bank/csv/import", &refs(&csv_fields(&html, file))).await;
    let html = w.upload(vec![camt("Invoice 7 from bank")]).await;
    assert!(html.contains("1 payment was left out") && html.contains("name=\"take_similar\""), "{html}");
    assert_eq!(w.count("bank_transactions").await, 2);
    let form = reqwest::multipart::Form::new()
        .part("file", reqwest::multipart::Part::bytes(camt("Invoice 7 from bank")).file_name("s.xml"))
        .text("take_similar", "1");
    w.http.post(format!("{}/bank/import", w.base)).multipart(form).send().await.unwrap();
    assert_eq!(w.count("bank_transactions").await, 3);
}

#[tokio::test]
async fn ambiguous_dates_are_asked_for_and_the_answer_is_remembered() {
    let w = World::boot("dates").await;
    let file = "Date;Amount;Payer\n03/04/2026;12.00;A\n";
    let html = w.upload(vec![file.as_bytes().to_vec()]).await;
    assert!(html.contains("can be read two ways"), "{html}");
    let mut fields = csv_fields(&html, file);
    let html = w.post("/bank/csv/import", &refs(&fields)).await;
    assert!(html.contains("can be read two ways"), "{html}");
    assert_eq!(w.count("bank_transactions").await, 0);
    fields.push(("date_order".into(), "month_first".into()));
    w.post("/bank/csv/import", &refs(&fields)).await;
    let day: String = sqlx::query_scalar("SELECT booked_on FROM bank_transactions").fetch_one(&w.pool).await.unwrap();
    assert_eq!(day, "2026-03-04");
    let html = w.upload(vec![b"Date;Amount;Payer\n05/06/2026;1.00;B\n".to_vec()]).await;
    assert!(html.contains("2026-05-06"), "{html}");
}

/// Money out to `name`.
fn paid_out(date: &str, amount: &str, name: &str, purpose: &str) -> String {
    entry(date, amount, name, purpose).replace("CRDT", "DBIT").replace("Dbtr>", "Cdtr>")
}

#[tokio::test]
async fn a_refund_that_is_owed_is_matched_and_can_be_undone() {
    let w = World::boot("refund").await;
    let (a, a_no, gross) = w.invoice(100).await;
    let paid = |cents: i64| json!({"paid_on": "2026-02-01", "amount_cents": cents});
    w.call(reqwest::Method::POST, &format!("/invoices/{a}/payments"), paid(gross)).await;
    let file = statement(&[
        paid_out("2026-03-01", &euros(gross), "Acme GmbH", "Gutschrift GS-2026-0001"),
        paid_out("2026-03-01", "900.00", "Landlord", "Rent"),
        paid_out("2026-03-01", "900.00", "Supplier", &format!("Your invoice {a_no}")),
    ]);
    // Nothing is owed yet, so nothing of it is stored.
    let html = w.upload(vec![file.clone()]).await;
    assert!(html.contains("3 outgoing payments were not stored"), "{html}");
    assert_eq!(w.count("bank_transactions").await, 0);

    let credit = w.call(reqwest::Method::POST, &format!("/invoices/{a}/credit-notes"), json!({"full": true})).await;
    let number = credit["number"].as_str().unwrap().to_string();
    let file = String::from_utf8(file).unwrap().replace("GS-2026-0001", &number).into_bytes();
    let html = w.upload(vec![file.clone()]).await;
    assert!(html.contains("1 refund you owed was added") && html.contains("2 outgoing payments were not stored"), "{html}");
    assert!(html.contains(&a_no) && html.contains(">Refund</span>"), "{html}");
    assert!(!html.contains("Landlord") && !html.contains("Supplier"), "{html}");
    let found = suggestions(&html);
    assert!(found.len() == 1 && found[0].0, "{found:?}");
    let html = w.post("/bank/confirm", &[("match", &found[0].1)]).await;
    assert!(html.contains("1 payment assigned"), "{html}");
    let last = "SELECT SUM(amount_cents) FROM invoice_payments";
    let sum: i64 = sqlx::query_scalar(last).fetch_one(&w.pool).await.unwrap();
    assert_eq!(sum, 0, "paid and paid back");

    // Known now, though nothing is owed any more.
    let html = w.upload(vec![file]).await;
    assert!(html.contains("Nothing new") && html.contains("1 was already there"), "{html}");

    let html = w.post("/bank/1/undo", &[]).await;
    assert!(suggestions(&html).len() == 1, "{html}");
    assert_eq!(w.count("invoice_payments").await, 1, "the payment from the customer stays");
}

#[tokio::test]
async fn one_payment_is_split_by_hand() {
    let w = World::boot("split").await;
    let (a, a_no, a_gross) = w.invoice(100).await;
    let (b, b_no, b_gross) = w.invoice(200).await;
    let total = a_gross + b_gross;
    w.upload(vec![statement(&[entry("2026-03-01", &euros(total), "Someone", "thanks")])]).await;
    let html = w.page("/bank/1/split").await;
    assert!(html.contains("to assign"));
    assert_eq!(html.matches("name=\"number\"").count(), 2, "two lines to start with: {html}");
    let split = |rows: &[(&str, &str)], more: &[(&str, &str)]| {
        let mut f: Vec<(String, String)> = Vec::new();
        for (n, a) in rows.iter().chain([&("", "")]) {
            f.push(("number".into(), n.to_string()));
            f.push(("amount".into(), a.to_string()));
        }
        f.extend(more.iter().map(|(k, v)| (k.to_string(), v.to_string())));
        f
    };
    for (rows, says) in [
        (vec![], "at least one invoice"),
        (vec![(a_no.as_str(), "1"), (a_no.as_str(), "2")], "only be there once"),
        (vec![(a_no.as_str(), "9999")], "more than is left"),
        (vec![(a_no.as_str(), "-1")], "amount"),
        (vec![("RE-1", "1")], "There is no invoice"),
        (vec![(a_no.as_str(), "130,00")], "Less is open"),
        (vec![(a_no.as_str(), "1"), (b_no.as_str(), "9999")], "more than is left"),
    ] {
        let html = w.post("/bank/1/split", &refs(&split(&rows, &[]))).await;
        assert!(html.contains(says), "{says}: {html}");
        assert!(rows.iter().all(|(n, _)| html.contains(&format!("value=\"{n}\""))), "typed lines stay: {html}");
    }
    // "Another line" keeps what was typed, adds a line and saves nothing.
    let html = w.post("/bank/1/split", &refs(&split(&[(&a_no, "1"), (&b_no, "2")], &[("more", "1")]))).await;
    assert_eq!(html.matches("name=\"number\"").count(), 4, "two typed, one free, one more: {html}");
    assert!(html.contains(&format!("value=\"{a_no}\"")) && html.contains(&format!("value=\"{b_no}\"")), "{html}");
    assert_eq!(w.count("invoice_payments").await, 0);

    // A part on one, what is open on the other; the rest stays.
    w.post("/bank/1/split", &refs(&split(&[(&a_no, "100,00"), (&b_no.to_lowercase(), "")], &[]))).await;
    assert_eq!((w.status(a).await.as_str(), w.status(b).await.as_str()), ("sent", "paid"));
    // More than is open only when it is said.
    let rest = euros(total - 10_000 - b_gross);
    w.post("/bank/1/split", &refs(&split(&[(&b_no, &rest)], &[("overpayment", "1")]))).await;
    let html = w.page("/bank?view=matched").await;
    assert!(html.contains(&a_no) && html.contains(&b_no), "{html}");
    let html = w.post("/bank/1/split", &refs(&split(&[(&a_no, "1")], &[]))).await;
    assert!(html.contains("already been assigned") && html.contains("bank-upload"), "the list, with the reason: {html}");
    w.post("/bank/1/undo", &[]).await;
    assert_eq!((w.count("invoice_payments").await, w.count("bank_matches").await), (0, 0));
    assert_ne!(w.status(b).await, "paid");
}

#[tokio::test]
async fn the_api_does_what_the_page_does() {
    use tiny_orders_client::api::{BankImportParams, ListBankTransactions, MatchShare, MatchTransaction};
    let w = World::boot("api").await;
    let client = tiny_orders_client::TinyOrdersClient::new(&w.base);
    let (a, a_no, gross) = w.invoice(100).await;
    let (b, _, _) = w.invoice(100).await;
    let file = statement(&[entry("2026-03-01", &euros(gross), "X", &a_no), entry("2026-03-02", &euros(gross), "Y", "hi")]);
    let done = client.import_bank_statement(file.clone(), &BankImportParams::default()).await.unwrap();
    assert_eq!((done.added, done.known), (2, 0));
    let open = client.list_bank_transactions(&ListBankTransactions::default()).await.unwrap();
    let (hi, named) = (&open[0], &open[1]);
    let suggestion = named.suggestion.as_ref().unwrap();
    assert!(suggestion.sure && suggestion.reason == "number_and_amount" && hi.suggestion.is_none());
    let matches = client.match_bank_transaction(named.id, &suggestion.confirm).await.unwrap();
    assert_eq!((matches[0].invoice_id, matches[0].amount_cents), (a, gross));
    let twice = client.match_bank_transaction(named.id, &suggestion.confirm).await.unwrap_err().to_string();
    assert!(twice.contains("bank-already-assigned"), "{twice}");

    // A payment entered by hand is linked, and undoing leaves it.
    w.call(reqwest::Method::POST, &format!("/invoices/{b}/payments"), json!({"paid_on": "2026-03-02", "amount_cents": gross})).await;
    let on_b = MatchTransaction { invoices: vec![MatchShare { invoice_id: b, amount_cents: None }], ..Default::default() };
    client.match_bank_transaction(hi.id, &on_b).await.unwrap();
    assert_eq!(w.count("invoice_payments").await, 2);
    let matched = ListBankTransactions { view: "matched".into(), limit: None };
    assert_eq!(client.list_bank_transactions(&matched).await.unwrap().len(), 2);
    client.unmatch_bank_transaction(hi.id).await.unwrap();
    client.unmatch_bank_transaction(named.id).await.unwrap();
    assert_eq!((w.status(a).await == "paid", w.status(b).await == "paid"), (false, true));
    assert!(client.unmatch_bank_transaction(named.id).await.unwrap_err().to_string().contains("bank-not-assigned"));

    // A CSV only once its columns are known.
    let csv = "Buchungstag;Betrag;Name\n05.03.2026;7,00;Beta\n";
    let params = BankImportParams::default();
    let send = || client.import_bank_statement(csv.into(), &params);
    assert!(send().await.unwrap_err().to_string().contains("bank-csv-unknown"));
    let html = w.upload(vec![csv.as_bytes().to_vec()]).await;
    w.post("/bank/csv/import", &refs(&csv_fields(&html, csv))).await;
    assert_eq!(send().await.unwrap().known, 1);
    assert!(client.import_bank_statement(Vec::new(), &BankImportParams::default()).await.is_err());
}

const PAYMENTS: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const MEMBER: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

#[tokio::test]
async fn only_people_who_record_payments_see_it() {
    async fn session(headers: HeaderMap) -> axum::Json<Value> {
        let token = headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
        let caps = if token.ends_with(PAYMENTS) { vec!["orders.payments.record"] } else { vec![] };
        axum::Json(json!({"user": {"id": 1, "email": "u@example.com", "name": "U", "role": "member",
            "created_at": "2026-01-01T00:00:00Z", "groups": [], "capabilities": caps}, "expires_at": "2099-01-01T00:00:00Z"}))
    }
    let app = axum::Router::new().route("/api/v1/session", axum::routing::get(session));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let auth_url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    let db = std::env::temp_dir().join(format!("tiny-orders-bank-caps-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&db);
    let pool = tiny_core::db::init_pool(&format!("sqlite:{}", db.display()), tiny_orders::migrator()).await.unwrap();
    let auth = tiny_auth_client::AuthClient::new(&auth_url, &auth_url);
    let (addr, _) = tiny_orders::spawn_ephemeral_with_auth(pool, tiny_orders::crm::CrmLink::new("http://127.0.0.1:1"), auth).await.unwrap();
    let http = reqwest::Client::new();
    let get = |token: &'static str, path: &str| http.get(format!("http://{addr}{path}")).bearer_auth(token).send();
    assert_eq!(get(PAYMENTS, "/bank").await.unwrap().status(), 200);
    for path in ["/bank", "/bank/1/split", "/api/v1/bank/transactions"] {
        assert_eq!(get(MEMBER, path).await.unwrap().status(), 403, "{path}");
    }
    assert!(get(PAYMENTS, "/invoices").await.unwrap().text().await.unwrap().contains("href=\"/bank\""));
    assert!(!get(MEMBER, "/invoices").await.unwrap().text().await.unwrap().contains("href=\"/bank\""));
    let form = reqwest::multipart::Form::new().part("file", reqwest::multipart::Part::bytes(b"x".to_vec()).file_name("x"));
    let r = http.post(format!("http://{addr}/bank/import")).bearer_auth(MEMBER).multipart(form).send().await.unwrap();
    assert_eq!(r.status(), 403);
    for path in [
        "/bank/csv/preview",
        "/bank/csv/import",
        "/bank/confirm",
        "/bank/1/assign",
        "/bank/1/set-aside",
        "/bank/1/take-back",
        "/bank/1/split",
        "/bank/1/undo",
        "/api/v1/bank/imports",
    ] {
        let r = http
            .post(format!("http://{addr}{path}"))
            .bearer_auth(MEMBER)
            .header("content-type", "application/x-www-form-urlencoded")
            .body("number=1")
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 403, "{path}");
    }
}
