---
title: Small decision models for CRM flows (Laya and alternatives)
status: proposed
created: 2026-12-20
started:
done:
adrs: []
notes: >-
  Research only so far. Numbers below are mostly self-reported by the
  model authors or from unreviewed preprints; the spike (step 2) is
  what decides.
---

# Plan: small decision models for CRM flows

Some CRM steps are small, repeated decisions that people make today by
hand or that heuristics make badly: is this mail noise, which mailbox
or topic does it belong to, how urgent is it, can this ticket be
closed, what kind of organisation is this company. A *decision model*
answers exactly such a question — it picks from options we define and
returns a probability per option — instead of generating text. It runs
on CPU in milliseconds, next to our data, without a hosted LLM.

## Where we are

- tiny-crm ingests mail (ADR 32). Noise filtering is heuristic
  (`tiny_mail::classify`: auto-replies, bounces, own addresses);
  threading, contact matching and reopening are rule-based
  (`crates/tiny-crm/src/mail/ingest.rs`). There is no topic, urgency or
  routing decision.
- Companies have no type yet; the backlog wants tags such as *Schule*,
  *öffentliche Stelle*, *Firma*.
- Most of our text is **German**. Any model must be measured on German.
- Production is one VPS (ADR 27): CPU only, a few GB of RAM to spare.
  Apps degrade gracefully when a dependency is missing (ADR 6).
- No ML dependency in the workspace yet (no `ort`, no `candle`).

## What Laya is

Laya (Convai Innovations, Apache-2.0) is an open-weight,
non-autoregressive decision model: an encoder plus a small decision
head. The app sends a *state* (text) and typed questions:

| Type | Returns | CRM example |
|---|---|---|
| `choice` | probability per option | topic: billing / technical / order / other |
| `score` | expected value on an ordered scale | urgency 0–4 |
| `noul` | P(true) | "Does this reply still need an answer?" |

Checkpoints: English (~395–421M parameters, ModernBERT-large, 512
tokens), **multilingual** (mmBERT-base, ~322M parameters, 100+
languages, 1,024 tokens and up to 8k), and a fine-tuned
"typed-decisions" checkpoint. It ships as PyTorch, an ONNX fp32 export
and community ports (ONNX Runtime for Node.js, MLX). A third-party
serving engine, Verdict, offers CPU/CUDA Docker images and HTTP
endpoints (`/v1/choice`, `/v1/score`, `/v1/noul`, an OpenAI-compatible
endpoint).

What the sources say about quality (self-reported unless noted):

- **Zero-shot it is near random**: ~0.36 accuracy vs a 0.32 random
  baseline on the authors' typed-decisions set; 0.77 after fine-tuning.
  The model card itself calls it "a fast base to specialise", not a
  zero-shot engine.
- The multilingual checkpoint: 0.45 on non-English MASSIVE intent
  (English checkpoint: 0.31). No German-specific numbers anywhere.
- Latency: tens of milliseconds on a T4, ~7 ms for the multilingual
  model on an M3 Max (third-party port), 8–16 ms P50 via Verdict on an
  RTX 4090. CPU-on-a-VPS numbers: none.
- Weak spots the authors name: large flat label sets (use hierarchical
  questions, < ~20 options), ordinal scores are harder than categories,
  probabilities need recalibration on our own data.
- Hosted sibling: **Jev** (same request style, closed weights, cloud).

Caveats: the Hugging Face ecosystem around Laya is noisy — dozens of
mirrors under different names with numbers that don't agree. Use only
`convaiinnovations/laya` as reference. The supporting papers are 2026
arXiv preprints, not reviewed.

## Options

| Option | How | For | Against |
|---|---|---|---|
| **A. Laya multilingual** | Fine-tune on our labelled tickets; serve the ONNX file via `ort` or a Verdict sidecar | The typed-decision shape (choice / score / yes-no) fits our questions exactly; Apache-2.0; small | Useless until fine-tuned; young project, unverified numbers, no German results |
| **B. GLiClass** (Knowledgator) | Zero-shot classifier (GLiNER architecture): labels are given at request time; ONNX; Rust crate `gliclass-rs` | Works **without training data**; labels can be edited per org; multilingual models exist; in-process in Rust | Only `choice`/multi-label, no ordinal score; zero-shot quality on German CRM mail unknown |
| **C. Fine-tuned small encoder** (mmBERT, EuroBERT, gbert + SetFit or a classifier head) | Classic: one head per question, trained on our labels, served via `ort` | Mature, predictable, German-strong base models; SetFit needs only ~8–50 examples per class | Same as A, but without Laya's ready-made decision head; one model or head per question |
| **D. Small local LLM with a grammar** (e.g. Qwen3 0.6–1.7B, llama.cpp + JSON grammar) | Prompt + constrained output | Zero-shot, flexible, can explain | 10–100× slower on CPU, more RAM, probabilities not calibrated |
| **E. Hosted LLM** (Claude Haiku) | API call per decision | Best zero-shot quality, no ops | Customer mail leaves the server (GDPR, AVV), cost per mail, network dependency |

A, B and C share the same runtime (ONNX via `ort`) and the same
interface, so the choice between them is a model swap, not a redesign.

## Proposal

1. **Design to the decision interface, not to Laya.** A small
   `decide` contract in tiny-core: `choice(state, options)`,
   `score(state, scale)`, `yes_no(state, question)` → probabilities.
   Behind it, a backend that can be Laya, GLiClass or a fine-tuned
   encoder.
2. **Suggest, don't act.** A decision is stored as a suggestion with
   its confidence (e.g. "Topic: Billing · 92 %" on the ticket). Only
   above a per-question threshold that we have measured may a decision
   act by itself (e.g. drop newsletter noise); below it, it escalates
   to a person — the "accept when confident, escalate when unsure"
   pattern.
3. **Every correction is training data.** When someone changes a
   suggested value, log `(state, question, suggested, chosen)`. That is
   the labelled set A and C need, collected while B runs zero-shot.
4. **Separate service, optional.** `tiny-decide` as its own container
   with the model loaded once; apps call it over HTTP with the stack
   secret. Missing service → no suggestions, nothing else changes
   (ADR 6). Keeps 300–600 MB of weights out of every app image.

First CRM decisions, in order of value:

| Decision | Type | Where |
|---|---|---|
| Noise beyond the heuristics (newsletter, spam, cold sales) | `yes_no` | mail ingest, before a ticket is created |
| Ticket topic / target mailbox or group | `choice` | mail ingest; shown on the ticket |
| Urgency | `score` 0–4 | ticket list sort and badge |
| Reply needs an answer / ticket can be closed | `yes_no` | inbound message on an open ticket |
| Company type (Schule, öffentliche Stelle, Firma, …) | `choice` | company page, from name + domain + mail signatures |

## Steps

1. **Corpus.** Export ~300 real German tickets (anonymised) and label
   topic, urgency, noise by hand. This is the evaluation set for every
   option.
   Tooling: [`scripts/decision-spike/`](../../scripts/decision-spike/README.md)
   (`export.py` anonymises tickets from `tiny-crm.db`, `label.py` asks
   the questions in `questions.json`). Data stays in the git-ignored
   `data/` folder.
2. **Spike** (`scripts/decision-spike/compare.py`, Python, outside the
   workspace): measure on the corpus
   - GLiClass multilingual, zero-shot;
   - Laya multilingual, zero-shot and fine-tuned on half the corpus;
   - mmBERT / gbert + SetFit, trained on the same half;
   - Claude Haiku as an upper bound (with anonymised text only).

   Record accuracy, calibration (does 90 % mean 90 %?), CPU latency and
   RAM on a VPS-sized machine. Write the result into this plan.
3. **ADR**: decision interface, suggest-vs-act rule, `tiny-decide`
   service, chosen model.
4. **`tiny-decide`**: Rust + `ort`, one model, `choice`/`score`/
   `yes_no` endpoints, Docker Compose entry, dev mode without it.
5. **First flow**: ticket topic + noise suggestions in ingest, shown on
   the ticket, corrections logged.
6. Later (backlog): urgency, close suggestions, company type, periodic
   re-training from logged corrections, MCP tool so agents can ask the
   same questions.

## Open questions

- Does any zero-shot option reach usable accuracy on German mail, or do
  we need step 1's labels before shipping anything?
- One model for all orgs, or per-org fine-tuning (labels and topics
  differ per org)? GLiClass handles per-org labels without training.
- Licence and provenance check of the exact checkpoint before it ships.

## Sources

- Laya model family: https://huggingface.co/convaiinnovations/laya
- Verdict-packaged Laya (ONNX, endpoints, benchmarks):
  https://huggingface.co/odecide-models/laya
- Overview article (vendor blog):
  https://shop.zimaspace.com/blogs/tech-ai-hub/laya-open-source-decision-model-local-ai
- Survey of "System 1" decision models: https://arxiv.org/abs/2610.33775
- Laya and Jev as decision layers: https://arxiv.org/pdf/2609.28940
- GLiClass paper: https://arxiv.org/abs/2508.07662
- GLiClass in Rust: https://lib.rs/crates/gliclass-rs
- ONNX Runtime for Rust: https://github.com/pykeio/ort
