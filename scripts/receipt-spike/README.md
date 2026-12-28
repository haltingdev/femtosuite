# Receipt reading spike

Step 5 of [docs/plans/receipts.md](../../docs/plans/receipts.md): measure
how well models read photos of receipts, before one is built into
tiny-books. Python, outside the Rust workspace, run with
[uv](https://docs.astral.sh/uv/).

Receipts in `data/` and answers in `results/` are git-ignored.

## 1. Collect

Put 30 to 50 real receipts into `data/`, as JPEG, PNG, HEIC or PDF, one
receipt per file. Mix them: supermarket receipts with two tax rates,
restaurants, fuel, train tickets, invoices as PDF. About a third should
be creased or faded. Only the first page of a PDF is read. Leave out
receipts you don't want a provider to see.

## 2. Type in what they say

```bash
uv run label.py
```

Opens each receipt and asks for its details. What isn't on the receipt
stays empty. Nothing leaves the machine. `q` stops, and running it again
goes on.

Someone else, or a model, can read the receipts first: entries in
`data/truth.json` with `"draft": true` are left out of the comparison
until a person has confirmed them.

```bash
uv run label.py --check
```

`"also": {"number": ["..."]}` in an entry lists further right answers,
for receipts that print a long and a short number.

## 3. Compare

Copy `.env.example` to `.env`, which is git-ignored, and fill in the keys
of the providers you compare. **This sends the pictures to the providers named.** They are
turned upright, reduced to 2,000 pixels and stripped of metadata such as
the place where the photo was taken.

```bash
uv run --env-file .env compare.py --models mistral-ocr
uv run --env-file .env compare.py --models mistral-ocr infomaniak-mistral-small infomaniak-ministral infomaniak-qwen
```

A provider that refuses the first receipt isn't asked again. Answers are
kept in `results/`, so a second run only asks for what is missing; delete
a model's file there to ask again. The report is in `results/report.md`.

What to look at:

- **wrong** counts more than empty: an empty field is typed in, a wrong
  one has to be noticed.
- **wrong, but adds up**: total or rates are wrong and the check of
  tiny-books would not notice.

`models.json` holds models, addresses and prices (looked up 2026-12-28
on [mistral.ai](https://docs.mistral.ai/models/model-cards/ocr-4-1) and
[infomaniak.com](https://www.infomaniak.com/en/hosting/ai-services/prices)).
Infomaniak's FAQ says that reading images is still being looked into, so
its models may refuse.

## Tests

```bash
uv run python -m unittest
```
