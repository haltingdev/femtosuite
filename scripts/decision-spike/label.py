"""Label the exported corpus by hand, one ticket at a time.

    uv run label.py data/corpus.jsonl

Shows each ticket that still misses a label and asks every question from
questions.json. Enter skips a question, `q` saves and quits. Progress is
saved after every ticket.

Labels are stored as strings: yes_no -> "yes"/"no", choice -> the option
key, score -> the level index ("0".."4").
"""

import json
import sys
from pathlib import Path

from common import load_questions, options_for


def save(path: Path, records: list[dict]) -> None:
    tmp = path.with_suffix(".tmp")
    with tmp.open("w") as f:
        for record in records:
            f.write(json.dumps(record, ensure_ascii=False) + "\n")
    tmp.replace(path)


def ask(qid: str, question: dict) -> str | None:
    options = options_for(question)
    if question["type"] == "score":
        hint = "  ".join(f"{i}={level}" for i, level in enumerate(question["criteria"]))
    elif question["type"] == "choice":
        hint = "  ".join(f"{i}={key}" for i, key in enumerate(options))
    else:
        hint = "y=yes  n=no"
    while True:
        answer = input(f"[{qid}] {question['instructions']}\n    {hint}\n  > ").strip().lower()
        if answer == "":
            return None
        if answer == "q":
            raise KeyboardInterrupt
        if question["type"] == "yes_no" and answer in ("y", "n", "j"):
            return "no" if answer == "n" else "yes"
        if answer.isdigit() and int(answer) < len(options):
            return options[int(answer)]
        if answer in options:
            return answer
        print("  ? not an option")


def main() -> None:
    path = Path(sys.argv[1] if len(sys.argv) > 1 else "data/corpus.jsonl")
    questions = load_questions()
    records = [json.loads(line) for line in path.read_text().splitlines() if line.strip()]
    todo = [r for r in records if any(q not in r.get("labels", {}) for q in questions)]
    print(f"{len(todo)} of {len(records)} tickets need labels")
    try:
        for n, record in enumerate(todo, 1):
            print("\n" + "=" * 72)
            print(f"({n}/{len(todo)}) {record['id']}  —  {record['subject']}\n")
            print(record["text"])
            print("-" * 72)
            labels = record.setdefault("labels", {})
            for qid, question in questions.items():
                if qid not in labels:
                    value = ask(qid, question)
                    if value is not None:
                        labels[qid] = value
            save(path, records)
    except (KeyboardInterrupt, EOFError):
        save(path, records)
        print("\nsaved")


if __name__ == "__main__":
    main()
