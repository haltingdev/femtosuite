"""Type in what the receipts really say. Nothing leaves the machine."""

import argparse
import json
import subprocess
import sys
from pathlib import Path

from common import CONDITIONS, DATA, cents, clean, day, load_truth, receipts


def ask(question: str, valid=lambda _: True, hint="") -> str:
    while True:
        text = input(f"  {question}: ").strip()
        if text == "q":
            raise EOFError
        if not text or valid(text):
            return text
        print(f"    {hint}")


def rates() -> list[dict]:
    out = []
    while True:
        rate = ask(f"tax rate {len(out) + 1} in % (empty: no more)", lambda t: cents(t) is not None, "a number such as 19")
        if not rate:
            return out
        gross = ask(f"gross amount at {rate} %", lambda t: cents(t) is not None, "an amount such as 12,30")
        if gross:
            out.append({"rate": rate, "gross": gross})


def show(path: Path) -> None:
    """In the background, so that the terminal keeps the keyboard."""
    subprocess.run(["open", "-g", path] if sys.platform == "darwin" else ["xdg-open", path], check=False)


def type_in() -> dict:
    raw = {
        "supplier": ask("supplier"),
        "number": ask("receipt or invoice number"),
        "date": ask("date", lambda t: day(t) is not None, "2026-12-28 or 28.12.2026"),
        "total": ask("total to pay, tax included", lambda t: cents(t) is not None, "an amount such as 12,30"),
        "currency": ask("currency (empty: EUR)") or "EUR",
        "taxes": rates(),
    }
    c = clean(raw)
    options = "/".join(CONDITIONS)
    c["condition"] = ask(f"condition, {options} (empty: good)", lambda t: t in CONDITIONS, options) or "good"
    return c


def money(value: int | None) -> str:
    return "-" if value is None else f"{value / 100:.2f}"


def describe(t: dict) -> str:
    taxes = ", ".join(f"{rate / 100:g} %: {money(gross)}" for rate, gross in t["taxes"] or []) or "-"
    lines = [("supplier", t["supplier"]), ("number", t["number"]), ("date", t["date"]),
             ("total", f"{money(t['total'])} {t['currency']}"), ("tax rates, gross", taxes), ("condition", t["condition"])]
    return "\n".join(f"  {name:<17} {value or '-'}" for name, value in lines)


def warn(t: dict) -> None:
    if t["taxes"] and t["total"] != sum(gross for _, gross in t["taxes"]):
        print("  The rates don't add up to the total. Is that what the receipt says?")


def main() -> None:
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("folder", type=Path, nargs="?", default=DATA)
    p.add_argument("--check", action="store_true", help="go through the drafts someone else read")
    args = p.parse_args()
    truth = load_truth(args.folder)
    save = lambda: (args.folder / "truth.json").write_text(json.dumps(truth, indent=1, ensure_ascii=False))
    present = receipts(args.folder)
    if args.check:
        todo = [r for r in present if truth.get(r.name, {}).get("draft")]
        print(f"{len(todo)} drafts to check. Enter: right. n: type it in again. q: stop; what is done is saved.")
    else:
        todo = [r for r in present if r.name not in truth]
        print(f"{len(truth)} typed in, {len(todo)} to go. Empty: not on the receipt. q: stop; what is done is saved.")
    try:
        for i, r in enumerate(todo, 1):
            print(f"\n{r.name} ({i} of {len(todo)})")
            show(r)
            if args.check:
                print(describe(truth[r.name]))
                warn(truth[r.name])
                if ask("right? Enter or n", lambda t: t == "n", "Enter, n or q") != "n":
                    del truth[r.name]["draft"]
                    save()
                    continue
            typed = type_in()
            warn(typed)
            truth[r.name] = typed
            save()
    except (EOFError, KeyboardInterrupt):
        print()
    drafts = sum(bool(t.get("draft")) for t in truth.values())
    print(f"{len(truth)} receipts in {args.folder / 'truth.json'}, {drafts} of them drafts")


if __name__ == "__main__":
    main()
