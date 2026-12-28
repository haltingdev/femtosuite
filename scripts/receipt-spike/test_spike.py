"""uv run python -m unittest: made-up receipts and a stand-in for the providers."""

import base64
import io
import json
import os
import tempfile
import threading
import unittest
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path
from unittest import mock

from PIL import Image, ImageDraw

import common
import compare
import label

TRUTH = {"supplier": "Bäckerei Sommer GmbH", "number": "A-17", "date": "03.12.2026", "total": "12,30", "currency": "EUR",
         "taxes": [{"rate": "7", "gross": "2,30"}, {"rate": "19", "gross": "10,00"}]}
ANSWER = {"supplier": "Bäckerei Sommer", "number": "A 17", "date": "2026-12-03", "total": 12.3, "currency": "EUR",
          "taxes": [{"rate": 19, "gross": 10}, {"rate": 7, "gross": 2.3}]}


class Provider(BaseHTTPRequestHandler):
    seen = []

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["content-length"])))
        Provider.seen.append((self.path, self.headers["authorization"], body))
        if self.path == "/ocr":
            out = {"pages": [{}], "document_annotation": json.dumps(ANSWER)}
        elif self.path == "/blind":
            self.send_response(400)
            self.end_headers()
            self.wfile.write(b"no image input")
            return
        else:
            wrong = ANSWER | {"number": None, "total": 13.3, "taxes": [{"rate": 19, "gross": 13.3}]}
            out = {"choices": [{"message": {"content": "<think>{}</think>```json\n" + json.dumps(wrong) + "\n```"}}],
                   "usage": {"prompt_tokens": 1000, "completion_tokens": 100}}
        self.send_response(200)
        self.end_headers()
        self.wfile.write(json.dumps(out).encode())

    def log_message(self, *_):
        pass


class Spike(unittest.TestCase):
    def test_amounts_and_dates_as_people_write_them(self):
        for text, want in [("12,30", 1230), ("1.234,50 €", 123450), ("1,234.5", 123450), ("1.234", 123400), ("-5", -500), (0.29, 29), ("x", None)]:
            self.assertEqual(common.cents(text), want, text)
        self.assertEqual(common.day("3.2.2026"), "2026-02-03")
        self.assertIsNone(common.day("31.02.2026"))

    def test_empty_is_not_wrong_and_invented_is(self):
        self.assertEqual(common.judge("number", "A-17", None), "empty")
        self.assertEqual(common.judge("number", None, None), "right")
        self.assertEqual(common.judge("number", None, "4711"), "wrong")
        self.assertEqual(common.judge("supplier", "Rewe", "REWE Markt GmbH"), "right")
        self.assertEqual(common.judge("supplier", "Rewe", "Edeka"), "wrong")

    def test_net_and_tax_do_when_gross_is_not_printed(self):
        c = common.clean({"taxes": [{"rate": 19, "net": 47.25, "tax": 8.98, "gross": None}, {"rate": 7, "net": 1}]})
        self.assertEqual(c["taxes"], [(1900, 5623)])

    def test_more_than_one_right_answer(self):
        truth = {"number": "0123456", "also": {"number": ["3456"]}}
        self.assertEqual(common.judge_all("number", truth, {"number": "3456"}), "right")
        self.assertEqual(common.judge_all("number", truth, {"number": "99"}), "wrong")
        self.assertEqual(common.judge_all("number", truth, {"number": None}), "empty")

    def test_checking_drafts(self):
        draft = json.loads(json.dumps(common.clean(TRUTH))) | {"condition": "good", "draft": True}
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp)
            for n in "abc":
                (folder / f"{n}.jpg").touch()
            (folder / "truth.json").write_text(json.dumps({f"{n}.jpg": draft for n in "abc"}))
            answers = ["", "n", "Rewe", "", "3.12.2026", "5", "", "", "", "q"]
            with mock.patch("builtins.input", side_effect=answers), mock.patch("builtins.print"), \
                 mock.patch.object(label, "show"), mock.patch("sys.argv", ["label.py", tmp, "--check"]):
                label.main()
            truth = common.load_truth(folder)
        self.assertEqual([t.get("draft") for t in truth.values()], [None, None, True])
        self.assertEqual((truth["a.jpg"]["total"], truth["b.jpg"]["supplier"], truth["b.jpg"]["total"]), (1230, "Rewe", 500))

    def test_a_run_against_a_stand_in(self):
        server = HTTPServer(("127.0.0.1", 0), Provider)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        self.addCleanup(server.shutdown)
        base = f"http://127.0.0.1:{server.server_port}"
        chat = {"kind": "chat", "model": "m", "key": "K", "currency": "CHF", "per_million_in": 1, "per_million_out": 10}
        models = {"ocr": {"kind": "mistral_ocr", "url": base + "/ocr", "model": "o", "key": "K", "currency": "USD", "per_1000_pages": 5},
                  "chat": chat | {"url": base + "/{P}/chat"}, "blind": chat | {"url": base + "/blind"}}
        with tempfile.TemporaryDirectory() as tmp, mock.patch.dict(os.environ, {"K": "secret", "P": "42"}):
            folder = Path(tmp)
            image = Image.new("RGB", (900, 3000), "white")
            ImageDraw.Draw(image).text((40, 40), "Baeckerei Sommer 12,30", fill="black")
            exif = Image.Exif()
            exif[0x0112], exif[0x010F] = 6, "PhoneMaker"
            image.save(folder / "a.jpg", exif=exif)
            image.save(folder / "b.pdf")
            truth = {n: common.clean(TRUTH) | {"condition": c} for n, c in [("a.jpg", "good"), ("b.pdf", "faded")]}
            truth = json.loads(json.dumps(truth))
            with mock.patch.object(compare, "RESULTS", folder):
                answers = {n: compare.read_all(n, m, folder, truth, 2) for n, m in models.items()}
                asked = len(Provider.seen)
                compare.read_all("ocr", models["ocr"], folder, truth, 2)
                self.assertEqual(len(Provider.seen), asked, "answers are kept")
            text = compare.report(list(models), models, truth, answers)
        self.assertIn("| ocr | 2 of 2 |", text)
        self.assertIn("100 % (good 1/1, faded 1/1) | 0 |", text)
        self.assertIn("0.50 USD", text)
        self.assertIn("0 % (good 0/1, faded 0/1) | 2 |", text)
        self.assertIn("0.20 CHF", text)
        self.assertIn("| blind | 0 of 2 |", text)
        self.assertEqual(sum(p == "/blind" for p, _, _ in Provider.seen), 1, "stops after the first refusal")
        self.assertIn("/42/chat", [p for p, _, _ in Provider.seen])
        sent = Provider.seen[0][2]["document"]["image_url"].split(",")[1]
        jpeg = base64.b64decode(sent)
        self.assertNotIn(b"PhoneMaker", jpeg)
        self.assertEqual(Image.open(io.BytesIO(jpeg)).size, (2000, 600), "upright and smaller")


if __name__ == "__main__":
    unittest.main()
