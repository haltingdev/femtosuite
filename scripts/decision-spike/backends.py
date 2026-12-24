"""Decision backends. Each one answers every question with a probability
per option: predict(record) -> {qid: {option: p}}.

Heavy libraries are imported inside each backend, so the baseline runs
without any of them installed.
"""

import json
import random
from collections import Counter

from common import HERE, normalise, option_texts, options_for, state_of


class Backend:
    name = "?"
    trains = False  # True: fit() learns from the training split

    def __init__(self, questions: dict, args):
        self.questions = questions
        self.args = args

    def fit(self, train: list[dict]) -> None:
        pass

    def predict(self, record: dict) -> dict[str, dict[str, float]]:
        raise NotImplementedError


class Baseline(Backend):
    """Always the most frequent training label. Anything worse is useless."""

    name = "baseline"
    trains = True

    def fit(self, train):
        self.priors = {}
        for qid, q in self.questions.items():
            counts = Counter(r["labels"][qid] for r in train if qid in r["labels"])
            self.priors[qid] = normalise(dict(counts), options_for(q))

    def predict(self, record):
        return dict(self.priors)


class GLiClass(Backend):
    """Zero-shot: the option texts are the labels (knowledgator/GLiClass)."""

    name = "gliclass"

    def __init__(self, questions, args):
        super().__init__(questions, args)
        from gliclass import GLiClassModel, ZeroShotClassificationPipeline
        from transformers import AutoTokenizer

        model = GLiClassModel.from_pretrained(args.gliclass_model)
        tokenizer = AutoTokenizer.from_pretrained(args.gliclass_model)
        self.pipeline = ZeroShotClassificationPipeline(
            model, tokenizer, classification_type="multi-label", device=args.device
        )

    def _scores(self, text, labels):
        results = self.pipeline(text, labels, threshold=0.0)[0]
        return {r["label"]: r["score"] for r in results}

    def predict(self, record):
        text = state_of(record)
        out = {}
        for qid, q in self.questions.items():
            options = options_for(q)
            if q["type"] == "yes_no" and "labels" in q:
                # Two contrasting labels (questions.json "labels"), normalised.
                scores = self._scores(text, list(q["labels"].values()))
                out[qid] = normalise({k: scores.get(v, 0.0) for k, v in q["labels"].items()}, options)
            elif q["type"] == "yes_no":
                # One label, the question as a statement; its score is P(yes).
                # Tends to score high for every text: prefer "labels".
                p = self._scores(text, [q["instructions"]]).get(q["instructions"], 0.0)
                out[qid] = {"yes": p, "no": 1.0 - p}
            else:
                texts = option_texts(q)
                scores = self._scores(text, list(texts.values()))
                out[qid] = normalise({k: scores.get(v, 0.0) for k, v in texts.items()}, options)
        return out


class Laya(Backend):
    """Laya typed decisions (convaiinnovations/laya). With --laya-fit the
    checkpoint is fine-tuned on the training split first."""

    name = "laya"

    def __init__(self, questions, args):
        super().__init__(questions, args)
        import laya

        self.trains = args.laya_fit
        kwargs = {"subfolder": args.laya_subfolder} if args.laya_subfolder else {}
        self.agent = laya.load(args.laya_model, **kwargs)
        self.laya_questions = {}
        for qid, q in questions.items():
            if q["type"] == "yes_no":
                self.laya_questions[qid] = {"type": "noul", "instructions": q["instructions"]}
            else:
                self.laya_questions[qid] = {
                    "type": q["type"],
                    "instructions": q["instructions"],
                    "criteria": q["criteria"],
                }
        if self.trains:
            self.name = "laya-fit"

    def fit(self, train):
        """Fine-tune (laya.train.finetune) on the train split, then load the result."""
        if not self.trains:
            return
        import laya
        from laya.train import TrainConfig, finetune

        work = HERE / "models" / "laya-ft"
        work.mkdir(parents=True, exist_ok=True)
        data = work / "train.jsonl"
        with data.open("w") as f:
            for r in train:
                gold = {}
                for qid, value in r["labels"].items():
                    q = self.questions.get(qid)
                    if q is None:
                        continue
                    if q["type"] == "yes_no":
                        key = "true" if value == "yes" else "false"
                    else:
                        key = value  # choice key, or the level index for score
                    gold[qid] = {"probabilities": {key: 1.0}}
                row = {"state": state_of(r), "questions": self.laya_questions, "gold": gold}
                f.write(json.dumps(row, ensure_ascii=False) + "\n")
        # laya resolves "multilingual" / "english" as aliases, or a Hub id / local path.
        base = self.args.laya_subfolder or self.args.laya_model
        out = work / "checkpoint"
        finetune(
            str(data),
            base,
            str(out),
            TrainConfig(epochs=self.args.laya_epochs, seed=self.args.seed),
            device=self.args.device,
        )
        self.agent = laya.load(str(out))

    def predict(self, record):
        result = self.agent.predict(state_of(record), self.laya_questions)
        answers = result["answers"]
        out = {}
        for qid, q in self.questions.items():
            a = answers[qid]
            options = options_for(q)
            if q["type"] == "yes_no":
                p = float(a["noul"])
                out[qid] = {"yes": p, "no": 1.0 - p}
            elif q["type"] == "choice":
                probs = a.get("probabilities")
                if probs:
                    out[qid] = normalise(probs, options)
                else:
                    c = float(a.get("answer_confidence", 1.0))
                    rest = (1.0 - c) / (len(options) - 1)
                    out[qid] = {o: (c if o == a["choice"] else rest) for o in options}
            else:
                # score: expected level index; spread it over the two nearest levels.
                value = float(a["score"])
                low = max(0, min(len(options) - 1, int(value)))
                high = min(len(options) - 1, low + 1)
                frac = value - low
                probs = {o: 0.0 for o in options}
                probs[options[low]] += 1.0 - frac
                probs[options[high]] += frac
                out[qid] = probs
        return out


class SetFit(Backend):
    """Few-shot fine-tuning of a sentence encoder, one model per question."""

    name = "setfit"
    trains = True

    def fit(self, train):
        from datasets import Dataset
        from setfit import SetFitModel, Trainer, TrainingArguments

        self.models = {}
        for qid, q in self.questions.items():
            rows = [r for r in train if qid in r["labels"]]
            labels = sorted({r["labels"][qid] for r in rows})
            if len(labels) < 2:
                continue
            ds = Dataset.from_dict(
                {"text": [state_of(r) for r in rows], "label": [r["labels"][qid] for r in rows]}
            )
            model = SetFitModel.from_pretrained(self.args.setfit_model, labels=labels)
            trainer = Trainer(
                model=model,
                args=TrainingArguments(batch_size=16, num_epochs=1, seed=self.args.seed),
                train_dataset=ds,
            )
            trainer.train()
            self.models[qid] = (model, labels)

    def predict(self, record):
        text = state_of(record)
        out = {}
        for qid, q in self.questions.items():
            options = options_for(q)
            if qid not in self.models:
                out[qid] = {o: 1.0 / len(options) for o in options}
                continue
            model, labels = self.models[qid]
            probs = model.predict_proba([text])[0].tolist()
            out[qid] = normalise(dict(zip(labels, probs)), options)
        return out


class Claude(Backend):
    """Hosted LLM as an upper bound. Sends the (anonymised) ticket text to
    the Claude API; one request per ticket answers every question."""

    name = "claude"

    def __init__(self, questions, args):
        super().__init__(questions, args)
        import anthropic

        self.client = anthropic.Anthropic()
        props = {}
        for qid, q in questions.items():
            props[qid] = {
                "type": "object",
                "properties": {
                    "answer": {"type": "string", "enum": options_for(q)},
                    "confidence": {"type": "number"},
                },
                "required": ["answer", "confidence"],
                "additionalProperties": False,
            }
        self.schema = {
            "type": "object",
            "properties": props,
            "required": list(props),
            "additionalProperties": False,
        }
        lines = []
        for qid, q in questions.items():
            opts = "; ".join(f"{k} = {v}" for k, v in option_texts(q).items())
            lines.append(f"- {qid}: {q['instructions']} Optionen: {opts}")
        self.system = (
            "Du klassifizierst eingehende Kundenmails für ein kleines CRM. "
            "Beantworte jede Frage mit genau einer Option und gib an, wie sicher du bist "
            "(confidence zwischen 0 und 1).\n\nFragen:\n" + "\n".join(lines)
        )

    def predict(self, record):
        response = self.client.beta.messages.create(
            model=self.args.claude_model,
            max_tokens=1024,
            betas=["server-side-fallback-2026-07-01"],
            fallbacks="default",
            output_config={"effort": "low", "format": {"type": "json_schema", "schema": self.schema}},
            system=self.system,
            messages=[{"role": "user", "content": state_of(record)}],
        )
        if response.stop_reason == "refusal":
            data = {}
        else:
            text = next(b.text for b in response.content if b.type == "text")
            data = json.loads(text)
        out = {}
        for qid, q in self.questions.items():
            options = options_for(q)
            a = data.get(qid)
            if not a:
                out[qid] = {o: 1.0 / len(options) for o in options}
                continue
            c = min(1.0, max(0.0, float(a["confidence"])))
            rest = (1.0 - c) / (len(options) - 1)
            out[qid] = {o: (c if o == a["answer"] else rest) for o in options}
        return out


BACKENDS = {b.name: b for b in (Baseline, GLiClass, Laya, SetFit, Claude)}


def shuffled(records, seed):
    records = list(records)
    random.Random(seed).shuffle(records)
    return records
