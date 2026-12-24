# Decision model spike

Step 1 and 2 of [docs/plans/decision-models.md](../../docs/plans/decision-models.md):
label real tickets, then measure how well small decision models answer
CRM questions on them. Python, outside the Rust workspace, run with
[uv](https://docs.astral.sh/uv/).

Real ticket text stays in `data/` and results in `results/`; both are
git-ignored. `fixtures/synthetic.jsonl` holds 40 made-up, labelled
tickets for trying the pipeline. They are not an evaluation set.

## 1. Export

```bash
uv run export.py --db ../../tiny-crm.db --out data/corpus.jsonl
```

One record per ticket: subject plus the first inbound message, quoted
history and signature cut off, e-mail addresses, URLs, phone numbers,
IBANs, long numbers and the sender's name replaced with placeholders.
The anonymiser is best-effort: read `data/corpus.jsonl` before it
leaves the machine (for example before running the `claude` backend).

```bash
uv run export.py --db ../../tiny-crm.db --inbox --out data/inbox.jsonl
```

Exports the triage inbox decisions instead (ADR 50): one record per
decided conversation, labelled by the person who decided it with
`is_ticket`, `dismiss_reason`, `contact`, and for tickets their
priority and category. These are real labels for the `noise` question
and for "create a contact?".
Re-running keeps existing labels and adds new tickets.

## 2. Label

```bash
uv run label.py data/corpus.jsonl
```

Asks the questions in `questions.json` for every ticket that misses a
label. Enter skips, `q` saves and quits. Aim for about 300 tickets; the
corpus is split 50/50 into train and test.

The questions are the ones from the plan: `noise` (yes/no), `topic`
(choice), `urgency` (score 0–4), `needs_answer` (yes/no). Change
`questions.json` to try others; every backend reads it.

## 3. Compare

```bash
uv run compare.py --corpus data/corpus.jsonl --backends baseline
uv run --extra gliclass compare.py --corpus data/corpus.jsonl --backends gliclass
uv run --extra laya compare.py --corpus data/corpus.jsonl --backends laya
uv run --extra laya compare.py --corpus data/corpus.jsonl --backends laya --laya-fit
uv run --extra setfit compare.py --corpus data/corpus.jsonl --backends setfit
uv run --extra claude compare.py --corpus data/corpus.jsonl --backends claude
```

| Backend | What it is | Training |
|---|---|---|
| `baseline` | most frequent label; anything worse is useless | train split |
| `gliclass` | GLiClass zero-shot, option texts as labels (`--gliclass-model`) | none |
| `laya` | Laya typed decisions, multilingual checkpoint by default (`--laya-subfolder ''` for English) | none, or `--laya-fit`: fine-tunes with `laya.train.finetune` (`--laya-epochs`, checkpoint in `models/`) |
| `setfit` | SetFit on a multilingual sentence encoder, one model per question (`--setfit-model`) | train split |
| `claude` | Claude API as an upper bound, `--claude-model` (default `claude-opus-5-5`; try `claude-haiku-5-5` for the cheap end) | none |

Several backends in one run need all their extras, e.g.
`uv run --extra gliclass --extra laya --extra setfit compare.py --backends baseline,gliclass,laya,setfit …`.
Yes/no questions can carry a `labels` pair in `questions.json` (one text
for yes, one for no); GLiClass needs it, a single statement scores high
for every ticket.

The `claude` backend sends ticket text to the Claude API. It needs
credentials: `ant auth login` (or set `ANTHROPIC_API_KEY`).

Each run prints a report and writes `results/<time>-<backends>.md`
plus `.json` with every prediction. Per question it reports accuracy,
macro F1 (or the mean absolute error for `urgency`), calibration error,
and *auto share / auto acc*: how many tickets reach `--threshold`
(default 0.8) confidence and how often those are right. That last pair
is the number that decides whether a suggestion may act by itself.

Measure on a machine the size of the production VPS (CPU only) for the
latency and memory columns to mean anything; `--limit N` scores only the
first N test tickets for a quick run.
