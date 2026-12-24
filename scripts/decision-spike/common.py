"""Shared helpers: questions, corpus, option lists."""

import json
from pathlib import Path

HERE = Path(__file__).parent


def load_questions(path: Path = HERE / "questions.json") -> dict:
    return json.loads(path.read_text())


def options_for(question: dict) -> list[str]:
    """The answer keys of a question, as stored in labels."""
    if question["type"] == "yes_no":
        return ["yes", "no"]
    if question["type"] == "choice":
        return list(question["criteria"])
    return [str(i) for i in range(len(question["criteria"]))]


def option_texts(question: dict) -> dict[str, str]:
    """Answer key -> human-readable text, for models that read the labels."""
    if question["type"] == "yes_no":
        return {"yes": "ja", "no": "nein"}
    if question["type"] == "choice":
        return {k: f"{k}: {v}" for k, v in question["criteria"].items()}
    return {str(i): level for i, level in enumerate(question["criteria"])}


def load_corpus(path: Path) -> list[dict]:
    return [json.loads(line) for line in path.read_text().splitlines() if line.strip()]


def state_of(record: dict) -> str:
    return f"Betreff: {record['subject']}\n\n{record['text']}".strip()


def normalise(probs: dict[str, float], options: list[str]) -> dict[str, float]:
    """Fill missing options with 0 and make the probabilities sum to 1."""
    full = {o: max(0.0, float(probs.get(o, 0.0))) for o in options}
    total = sum(full.values())
    if total <= 0:
        return {o: 1.0 / len(options) for o in options}
    return {o: p / total for o, p in full.items()}
