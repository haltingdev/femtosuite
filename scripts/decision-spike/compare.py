"""Compare decision backends on a labelled corpus.

    uv run compare.py --corpus fixtures/synthetic.jsonl --backends baseline
    uv run --extra gliclass compare.py --corpus data/corpus.jsonl --backends gliclass
    uv run --extra laya compare.py --corpus data/corpus.jsonl --backends laya
    uv run --extra laya compare.py --corpus data/corpus.jsonl --backends laya --laya-fit
    uv run --extra setfit compare.py --corpus data/corpus.jsonl --backends setfit
    uv run --extra claude compare.py --corpus data/corpus.jsonl --backends claude

The corpus is shuffled with --seed and split into train and test
(--train-share). Every backend is scored on the same test split; only
backends that train see the train split. Results go to stdout and to
results/<time>-<backends>.{md,json}.

Metrics per question:
  acc       share of tickets where the most likely option is the label
  f1        macro F1 over the options (choice and yes/no)
  ece       expected calibration error: does 80 % confidence mean 80 % right?
  auto      share of tickets at or above --threshold confidence, i.e. what
            could be decided without a person, and the accuracy there
  mae       score questions: mean absolute error of the expected level
"""

import argparse
import json
import resource
import statistics
import sys
import time
from datetime import datetime
from pathlib import Path

from backends import BACKENDS, shuffled
from common import HERE, load_corpus, load_questions, options_for


def peak_rss_mb() -> float:
    rss = resource.getrusage(resource.RUSAGE_SELF).ru_maxrss
    return rss / (1024 * 1024) if sys.platform == "darwin" else rss / 1024


def macro_f1(pairs: list[tuple[str, str]], options: list[str]) -> float:
    f1s = []
    for o in options:
        tp = sum(1 for g, p in pairs if g == o and p == o)
        fp = sum(1 for g, p in pairs if g != o and p == o)
        fn = sum(1 for g, p in pairs if g == o and p != o)
        if tp + fp + fn == 0:
            continue
        f1s.append(2 * tp / (2 * tp + fp + fn))
    return sum(f1s) / len(f1s) if f1s else 0.0


def ece(items: list[tuple[float, bool]], bins: int = 10) -> float:
    total = len(items)
    err = 0.0
    for b in range(bins):
        lo, hi = b / bins, (b + 1) / bins
        bucket = [(c, ok) for c, ok in items if lo < c <= hi or (b == 0 and c == 0)]
        if bucket:
            conf = sum(c for c, _ in bucket) / len(bucket)
            acc = sum(ok for _, ok in bucket) / len(bucket)
            err += len(bucket) / total * abs(conf - acc)
    return err


def score_question(q: dict, rows: list[tuple[str, dict[str, float]]], threshold: float) -> dict:
    options = options_for(q)
    pairs, calib = [], []
    for gold, probs in rows:
        pred = max(probs, key=probs.get)
        pairs.append((gold, pred))
        calib.append((probs[pred], pred == gold))
    n = len(rows)
    auto = [ok for c, ok in calib if c >= threshold]
    metrics = {
        "n": n,
        "acc": sum(ok for _, ok in calib) / n,
        "ece": ece(calib),
        "auto_share": len(auto) / n,
        "auto_acc": (sum(auto) / len(auto)) if auto else None,
    }
    if q["type"] == "score":
        errors = []
        for gold, probs in rows:
            expected = sum(int(o) * p for o, p in probs.items())
            errors.append(abs(expected - int(gold)))
        metrics["mae"] = sum(errors) / n
    else:
        metrics["f1"] = macro_f1(pairs, options)
    return metrics


def run_backend(name, questions, train, test, args):
    t0 = time.perf_counter()
    backend = BACKENDS[name](questions, args)
    load_s = time.perf_counter() - t0

    t0 = time.perf_counter()
    if backend.trains:
        backend.fit(train)
    fit_s = time.perf_counter() - t0

    latencies, predictions = [], []
    per_question = {qid: [] for qid in questions}
    for record in test:
        t0 = time.perf_counter()
        probs = backend.predict(record)
        latencies.append((time.perf_counter() - t0) * 1000)
        predictions.append({"id": record["id"], "probs": probs})
        for qid in questions:
            if qid in record["labels"]:
                per_question[qid].append((record["labels"][qid], probs[qid]))

    latencies.sort()
    return {
        "backend": backend.name,
        "load_s": load_s,
        "fit_s": fit_s,
        "latency_ms_p50": statistics.median(latencies) if latencies else None,
        "latency_ms_p95": latencies[int(0.95 * (len(latencies) - 1))] if latencies else None,
        "peak_rss_mb": peak_rss_mb(),
        "questions": {
            qid: score_question(questions[qid], rows, args.threshold)
            for qid, rows in per_question.items()
            if rows
        },
        "predictions": predictions,
    }


def fmt(value, pct=False):
    if value is None:
        return "–"
    return f"{value * 100:.0f} %" if pct else f"{value:.2f}"


def report(results, questions, args, n_train, n_test) -> str:
    lines = [
        f"# Decision model comparison — {datetime.now():%Y-%m-%d %H:%M}",
        "",
        f"Corpus `{args.corpus}`, seed {args.seed}: {n_train} train, {n_test} test. "
        f"Auto threshold {args.threshold:.2f}.",
        "",
        "| Backend | load s | fit s | p50 ms | p95 ms | peak RSS MB |",
        "|---|---|---|---|---|---|",
    ]
    for r in results:
        lines.append(
            f"| {r['backend']} | {r['load_s']:.1f} | {r['fit_s']:.1f} | "
            f"{fmt(r['latency_ms_p50'])} | {fmt(r['latency_ms_p95'])} | {r['peak_rss_mb']:.0f} |"
        )
    for qid, q in questions.items():
        lines += ["", f"## {qid} ({q['type']})", ""]
        second = "mae" if q["type"] == "score" else "f1"
        lines += [
            f"| Backend | n | acc | {second} | ece | auto share | auto acc |",
            "|---|---|---|---|---|---|---|",
        ]
        for r in results:
            m = r["questions"].get(qid)
            if not m:
                continue
            lines.append(
                f"| {r['backend']} | {m['n']} | {fmt(m['acc'], True)} | {fmt(m[second])} | "
                f"{fmt(m['ece'])} | {fmt(m['auto_share'], True)} | {fmt(m['auto_acc'], True)} |"
            )
    return "\n".join(lines) + "\n"


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--corpus", type=Path, required=True)
    parser.add_argument("--questions", type=Path, default=HERE / "questions.json")
    parser.add_argument("--backends", default="baseline", help=f"comma-separated: {', '.join(BACKENDS)}")
    parser.add_argument("--seed", type=int, default=7)
    parser.add_argument("--train-share", type=float, default=0.5)
    parser.add_argument("--threshold", type=float, default=0.8)
    parser.add_argument("--limit", type=int, help="score only the first N test tickets")
    parser.add_argument("--device", default="cpu")
    parser.add_argument("--gliclass-model", default="knowledgator/gliclass-modern-base-v2.0")
    parser.add_argument("--laya-model", default="convaiinnovations/laya")
    parser.add_argument("--laya-subfolder", default="multilingual", help="'' for the English root checkpoint")
    parser.add_argument("--laya-fit", action="store_true", help="fine-tune Laya on the train split")
    parser.add_argument("--laya-epochs", type=int, default=4)
    parser.add_argument(
        "--setfit-model", default="sentence-transformers/paraphrase-multilingual-mpnet-base-v2"
    )
    parser.add_argument("--claude-model", default="claude-opus-5-5")
    parser.add_argument("--out", type=Path, default=HERE / "results")
    args = parser.parse_args()

    questions = load_questions(args.questions)
    records = [r for r in load_corpus(args.corpus) if r.get("labels")]
    if len(records) < 4:
        raise SystemExit(f"only {len(records)} labelled tickets in {args.corpus}")
    records = shuffled(records, args.seed)
    cut = int(len(records) * args.train_share)
    train, test = records[:cut], records[cut:]
    if args.limit:
        test = test[: args.limit]

    names = [n.strip() for n in args.backends.split(",") if n.strip()]
    unknown = [n for n in names if n not in BACKENDS]
    if unknown:
        raise SystemExit(f"unknown backends: {', '.join(unknown)}")

    results = []
    for name in names:
        print(f"→ {name}", file=sys.stderr)
        results.append(run_backend(name, questions, train, test, args))

    text = report(results, questions, args, len(train), len(test))
    print(text)
    args.out.mkdir(parents=True, exist_ok=True)
    stem = f"{datetime.now():%Y%m%d-%H%M%S}-{'-'.join(names)}"
    (args.out / f"{stem}.md").write_text(text)
    (args.out / f"{stem}.json").write_text(json.dumps(results, indent=2, ensure_ascii=False))
    print(f"saved {args.out / stem}.md", file=sys.stderr)


if __name__ == "__main__":
    main()
