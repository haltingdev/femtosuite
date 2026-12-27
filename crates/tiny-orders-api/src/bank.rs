//! Bank matching (plan bank-matching.md): statements, the transactions
//! kept from them, and the payments they paid.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Query of `POST /api/v1/bank/imports`. The body is the file itself:
/// CAMT, or a CSV whose columns were chosen on the bank page before.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct BankImportParams {
    /// Also import transactions that seem to be there already from a
    /// file in another format.
    #[serde(default)]
    pub take_similar: bool,
}

/// What an import did. Nothing is recorded on invoices yet.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct BankImport {
    /// New incoming payments.
    pub added: i64,
    /// New outgoing payments that fit money owed back.
    pub refunds: i64,
    /// Already there.
    pub known: i64,
    /// Other outgoing payments, not stored here.
    pub outgoing: i64,
    /// Not booked at the bank yet, left out.
    pub pending: i64,
    /// Left out: probably there already from another file, in other
    /// words (`take_similar`).
    pub similar: i64,
    /// The file is from another account than the one in the settings.
    pub other_account: bool,
    /// What became of the outgoing payments in tiny-books. Missing when
    /// there were none, or when the caller doesn't manage receipts there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub books: Option<PassedOn>,
}

/// Outgoing payments passed on to tiny-books (ADR 98), which keeps them
/// to find their receipts.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PassedOn {
    pub added: i64,
    /// Already there.
    pub known: i64,
    /// Left out, like `similar` here.
    pub similar: i64,
    /// tiny-books didn't take all of them. Importing the same file again
    /// passes on what is missing.
    pub failed: bool,
}

/// Query of `GET /api/v1/bank/transactions`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct ListBankTransactions {
    /// `open` (the default: money left to assign), `matched` or
    /// `set_aside`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub view: String,
    /// The newest so many, 200 by default and 1000 at most.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<i64>,
}

/// A transaction at the bank. Outgoing ones, refunds, are negative.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct BankTransaction {
    pub id: i64,
    /// `YYYY-MM-DD`.
    pub booked_on: String,
    pub amount_cents: i64,
    /// What is not assigned to an invoice yet.
    pub unassigned_cents: i64,
    pub currency: String,
    /// Who paid, or was paid. Empty once set aside, as is the purpose.
    pub payer_name: String,
    pub payer_iban: String,
    pub purpose: String,
    pub set_aside_at: Option<String>,
    pub matches: Vec<BankMatch>,
    /// Only for open ones.
    pub suggestion: Option<BankSuggestion>,
}

/// A payment that came with a transaction.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct BankMatch {
    pub payment_id: i64,
    pub invoice_id: i64,
    pub invoice_number: String,
    pub amount_cents: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct BankSuggestion {
    /// It names its invoices and the amount fits. A person still
    /// confirms it.
    pub sure: bool,
    /// `number_and_amount`, `number_only`, `amount_and_payer`,
    /// `amount_and_payer_several` or `by_hand`.
    pub reason: String,
    /// What confirming posts.
    pub confirm: MatchTransaction,
}

/// `POST /api/v1/bank/transactions/{id}/matches`: all of it is done or
/// nothing.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct MatchTransaction {
    /// Record a payment on each of these.
    #[serde(default)]
    pub invoices: Vec<MatchShare>,
    /// Link payments that are there already.
    #[serde(default)]
    pub payments: Vec<i64>,
    /// Record more on an invoice than is open; it is then owed back.
    #[serde(default)]
    pub allow_overpayment: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct MatchShare {
    pub invoice_id: i64,
    /// With the transaction's sign. Without one: what is open, as far
    /// as the transaction goes; if nothing is, a payment of the rest
    /// that was entered by hand is linked.
    #[serde(default)]
    pub amount_cents: Option<i64>,
}
