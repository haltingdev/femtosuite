"""Shared helpers: the receipts, their pictures, amounts and scoring."""

import io
import json
import re
import unicodedata
from datetime import date
from pathlib import Path

HERE = Path(__file__).parent
DATA = HERE / "data"
RESULTS = HERE / "results"
TYPES = {".jpg", ".jpeg", ".png", ".heic", ".pdf"}
CONDITIONS = ["good", "creased", "faded"]
FIELDS = ["supplier", "number", "date", "total", "currency", "taxes"]
# Long side in pixels: small print stays readable, tokens stay few.
LONG_SIDE = 2000


def receipts(folder: Path) -> list[Path]:
    if not folder.is_dir():
        raise SystemExit(f"Put the receipts into {folder} first.")
    return sorted(p for p in folder.iterdir() if p.suffix.lower() in TYPES)


def load_truth(folder: Path) -> dict[str, dict]:
    path = folder / "truth.json"
    return json.loads(path.read_text()) if path.exists() else {}


def picture(path: Path) -> bytes:
    """The first page as an upright JPEG without metadata: a phone writes
    where it was into its photos, and that is nobody's business."""
    from PIL import Image, ImageOps

    if path.suffix.lower() == ".pdf":
        import pypdfium2

        page = pypdfium2.PdfDocument(path)[0]
        image = page.render(scale=LONG_SIDE / max(page.get_size())).to_pil()
    else:
        import pillow_heif

        pillow_heif.register_heif_opener()
        image = ImageOps.exif_transpose(Image.open(path))
    image = image.convert("RGB")
    image.thumbnail((LONG_SIDE, LONG_SIDE))
    image.info.clear()
    out = io.BytesIO()
    image.save(out, "JPEG", quality=85)
    return out.getvalue()


def cents(value) -> int | None:
    """12.3, "12,30", "1.234,50 €" -> cents."""
    if value is None or isinstance(value, bool):
        return None
    if isinstance(value, (int, float)):
        return round(value * 100)
    text = re.sub(r"[^0-9,.\-]", "", str(value))
    last = max(text.rfind(","), text.rfind("."))
    if last >= 0 and len(text) - last - 1 <= 2:
        text = re.sub(r"[,.]", "", text[:last]) + "." + text[last + 1 :]
    else:
        text = re.sub(r"[,.]", "", text)
    try:
        return round(float(text) * 100)
    except ValueError:
        return None


def day(value) -> str | None:
    text = str(value or "").strip()
    for pattern, order in [(r"(\d{4})-(\d\d?)-(\d\d?)", (0, 1, 2)), (r"(\d\d?)\.(\d\d?)\.(\d{4})", (2, 1, 0))]:
        if m := re.fullmatch(pattern, text):
            try:
                return date(*(int(m.groups()[i]) for i in order)).isoformat()
            except ValueError:
                return None
    return None


def key(text) -> str:
    """Letters and digits only, as tiny-books compares them."""
    plain = unicodedata.normalize("NFKD", str(text or "").casefold())
    return "".join(c for c in plain if c.isalnum())


LEGAL_FORM = re.compile(r"\b(gmbh|ag|kg|ohg|ug|se|e\.?\s?k\.?|ltd|inc|co|mbh|haftungsbeschränkt)\b\.?", re.I)


def supplier_key(text) -> str:
    return key(LEGAL_FORM.sub(" ", str(text or "")))


def clean(raw: dict) -> dict:
    """An answer or a typed-in receipt in one shape. Nothing is guessed:
    what can't be read becomes None."""
    taxes = {}
    for t in raw.get("taxes") or []:
        if not isinstance(t, dict):
            continue
        rate, gross = cents(t.get("rate")), cents(t.get("gross"))
        net, tax = cents(t.get("net")), cents(t.get("tax"))
        # Many tills print only net and tax; tiny-books would add them up too.
        if gross is None and net is not None and tax is not None:
            gross = net + tax
        if rate is not None and gross is not None:
            taxes[rate] = taxes.get(rate, 0) + gross
    text = lambda name: str(raw.get(name) or "").strip() or None
    return {
        "supplier": text("supplier"),
        "number": text("number"),
        "date": day(raw.get("date")),
        "total": cents(raw.get("total")),
        "currency": (text("currency") or "").upper().replace("€", "EUR") or None,
        "taxes": sorted(taxes.items()) or None,
    }


def judge(field: str, truth, answer) -> str:
    """`right`, `empty` (a person types it in) or `wrong` (a person has to
    notice it, which is what costs trust)."""
    if answer is None:
        return "right" if truth is None else "empty"
    if truth is None:
        return "wrong"
    if field == "supplier":
        a, b = supplier_key(truth), supplier_key(answer)
        same = a == b or (min(len(a), len(b)) >= 4 and (a in b or b in a))
    elif field == "number":
        same = key(truth) == key(answer)
    elif field == "taxes":
        same = [list(t) for t in truth] == [list(t) for t in answer]
    else:
        same = truth == answer
    return "right" if same else "wrong"


def judge_all(field: str, truth: dict, answer: dict) -> str:
    """Some receipts have more than one right answer, such as a long and a
    short receipt number. `also` in truth.json lists the others."""
    options = [truth[field], *truth.get("also", {}).get(field, [])]
    verdicts = [judge(field, option, answer[field]) for option in options]
    return "right" if "right" in verdicts else verdicts[0]


def adds_up(answer: dict) -> bool:
    """The check tiny-books makes: do the rates add up to the total?"""
    return bool(answer["taxes"]) and answer["total"] == sum(gross for _, gross in answer["taxes"])
