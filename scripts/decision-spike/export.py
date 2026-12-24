"""Export tiny-crm tickets as an anonymised corpus for labelling.

    uv run export.py --db ../../tiny-crm.db --out data/corpus.jsonl
    uv run export.py --db ../../tiny-crm.db --inbox --out data/inbox.jsonl

One record per ticket: the subject and the first inbound message. Names,
addresses, phone numbers, IBANs, URLs and long numbers are replaced with
placeholders. This is best-effort: read the output before it leaves the
machine. Existing labels in --out are kept, so re-running only adds new
tickets.

With --inbox it exports the triage inbox decisions instead (ADR 50): one
record per decided conversation, already labelled by the person who
decided — is it a ticket, why not, and what happened to the sender.
Mail dismissed because its sender is blocked is left out: no one decided
on it. Stripped items (dismissed more than 90 days ago) have only a subject.
"""

import argparse
import json
import re
import sqlite3
from pathlib import Path

PATTERNS = [
    (re.compile(r"[\w.+-]+@[\w-]+(\.[\w-]+)+"), "<email>"),
    (re.compile(r"https?://\S+|www\.\S+"), "<url>"),
    (re.compile(r"\b[A-Z]{2}\d{2}(?: ?[A-Z0-9]{4}){3,7}(?: ?[A-Z0-9]{1,4})?\b"), "<iban>"),
    (re.compile(r"(?:\+|\b00)\d[\d /().-]{6,}\d"), "<phone>"),
    (re.compile(r"\b0\d{2,5}[ /-]?\d[\d -]{4,}\d\b"), "<phone>"),
    (re.compile(r"\b\d{6,}\b"), "<number>"),
]

# Quoted history and signatures add noise and personal data.
CUT_MARKERS = re.compile(
    r"^(>|-- ?$|Am .+ schrieb|On .+ wrote|-----Original|Von: |From: |Mit freundlichen Grüßen|Viele Grüße|Beste Grüße|Best regards)",
    re.MULTILINE,
)


def anonymise(text: str, names: list[str]) -> str:
    for pattern, placeholder in PATTERNS:
        text = pattern.sub(placeholder, text)
    for name in names:
        for part in name.split():
            if len(part) > 2:
                text = re.sub(rf"\b{re.escape(part)}\b", "<name>", text, flags=re.IGNORECASE)
    return text


def strip_history(body: str) -> str:
    match = CUT_MARKERS.search(body)
    return (body[: match.start()] if match else body).strip()


def export_inbox(db: sqlite3.Connection, existing: dict, max_chars: int) -> int:
    rows = db.execute(
        """
        SELECT i.id, i.subject, i.body, i.requester_name, i.from_name, i.status,
               i.dismiss_reason, i.contact_action, i.joined_existing, i.priority,
               c.name, i.stripped_at IS NOT NULL
        FROM inbox_mails i LEFT JOIN ticket_categories c ON c.id = i.category_id
        WHERE i.parent_id IS NULL AND i.status <> 'waiting' AND i.by_rule = 0
        ORDER BY i.id
        """
    ).fetchall()
    added = 0
    for (inbox_id, subject, body, requester_name, from_name, status, reason,
         contact_action, joined, priority, category, stripped) in rows:
        record_id = f"inbox-{inbox_id}"
        if record_id in existing:
            continue
        names = [n for n in (requester_name, from_name) if n]
        labels = {
            "is_ticket": status == "accepted",
            "contact": contact_action,
        }
        if status == "dismissed":
            labels["dismiss_reason"] = reason
        else:
            labels["joined_existing"] = bool(joined)
            if priority:
                labels["priority"] = priority
            if category:
                labels["category"] = category
        existing[record_id] = {
            "id": record_id,
            "subject": anonymise(subject or "", names),
            "text": anonymise(strip_history(body or ""), names)[:max_chars],
            "stripped": bool(stripped),
            "labels": labels,
        }
        added += 1
    return added


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--db", required=True, help="path to tiny-crm.db")
    parser.add_argument("--out", default="data/corpus.jsonl")
    parser.add_argument("--max-chars", type=int, default=2000)
    parser.add_argument("--inbox", action="store_true", help="export triage inbox decisions (ADR 50)")
    args = parser.parse_args()

    out = Path(args.out)
    existing = {}
    if out.exists():
        for line in out.read_text().splitlines():
            if line.strip():
                record = json.loads(line)
                existing[record["id"]] = record

    db = sqlite3.connect(f"file:{args.db}?mode=ro", uri=True)
    if args.inbox:
        added = export_inbox(db, existing, args.max_chars)
        out.parent.mkdir(parents=True, exist_ok=True)
        with out.open("w") as f:
            for record in existing.values():
                f.write(json.dumps(record, ensure_ascii=False) + "\n")
        print(f"{added} new decisions, {len(existing)} in {out}")
        return

    rows = db.execute(
        """
        SELECT t.id, t.subject, t.requester_name, m.body, m.from_name
        FROM tickets t
        JOIN messages m ON m.id = (
            SELECT id FROM messages
            WHERE ticket_id = t.id AND direction = 'inbound'
            ORDER BY created_at, id LIMIT 1)
        ORDER BY t.id
        """
    ).fetchall()

    added = 0
    for ticket_id, subject, requester_name, body, from_name in rows:
        record_id = f"ticket-{ticket_id}"
        if record_id in existing:
            continue
        names = [n for n in (requester_name, from_name) if n]
        text = anonymise(strip_history(body or ""), names)[: args.max_chars]
        existing[record_id] = {
            "id": record_id,
            "subject": anonymise(subject or "", names),
            "text": text,
            "labels": {},
        }
        added += 1

    out.parent.mkdir(parents=True, exist_ok=True)
    with out.open("w") as f:
        for record in existing.values():
            f.write(json.dumps(record, ensure_ascii=False) + "\n")
    print(f"{added} new tickets, {len(existing)} in {out}")


if __name__ == "__main__":
    main()
