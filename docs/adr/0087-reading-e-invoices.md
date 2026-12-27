# 87. E-invoices are read without a model and fill in a receipt's details

- Status: accepted
- Date: 2026-12-27
- Plan: [receipts.md](../plans/receipts.md), step 2
- Extends: [ADR 85](0085-tiny-books-receipts.md)

## Context

A supplier's e-invoice holds everything that is typed in by hand for a
paper receipt. It arrives as XML, or as a PDF with the XML inside, and
from strangers.

## Decision

- **Read are** EN 16931 invoices in both syntaxes, CII and UBL
  (XRechnung is either), and the XML attached to a ZUGFeRD or Factur-X
  PDF, with `roxmltree` and `lopdf`, which tiny-orders uses already.
  Under the names the standards prescribe, an attachment that can't be
  read is reported. Under another name it counts only if it is an
  invoice.
- **It happens on handing in**, in the same transaction as storing the
  file, and is an entry of its own in the history. What the e-invoice
  says is stored beside the receipt, as a view of an XML original and to
  point out where the typed details differ.
- **A person still checks.** The page says where the details came from.
  For a PDF it asks to compare them with the visible page, because the
  two can differ.
- **The total with tax counts**, not what is left to pay after a down
  payment. Credit notes state positive amounts and become receipts with
  negative ones. Categories with the same rate become one line.
- **Whatever makes no sense is left out** for the person to type in: a
  date that doesn't exist, amounts that are none. An XML file that isn't
  an invoice is still taken, and marked as unreadable.
- **Limits:** no DTDs, 10 MB of XML and 300,000 nodes, bounded
  decompression, PDFs up to 15 MB, two files at a time beside the request
  threads and ten seconds each.
- **A file replaced before the check** is read again, but the typed
  details stay.

## Consequences

- The e-invoice is not validated against the rules of the standard. A
  wrong one is noticed when its amounts don't add up.
- The readable view shows what a receipt needs, not every field.
- Due date and account number are shown for XML files only; nothing pays
  or reminds yet.
