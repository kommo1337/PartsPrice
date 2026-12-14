from pathlib import Path
import argparse
import ctypes
import hashlib
import json
import re
import sqlite3
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parents[1]


class MemoryCounters(ctypes.Structure):
    _fields_ = [("cb", ctypes.c_uint32), ("PageFaultCount", ctypes.c_uint32)] + [(name, ctypes.c_size_t) for name in [
        "PeakWorkingSetSize", "WorkingSetSize", "QuotaPeakPagedPoolUsage", "QuotaPagedPoolUsage",
        "QuotaPeakNonPagedPoolUsage", "QuotaNonPagedPoolUsage", "PagefileUsage", "PeakPagefileUsage", "PrivateUsage",
    ]]


def run(command, timeout=60):
    started = time.perf_counter()
    process = subprocess.Popen(command, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    peak = 0
    while process.poll() is None:
        counters = MemoryCounters()
        counters.cb = ctypes.sizeof(counters)
        if ctypes.windll.psapi.GetProcessMemoryInfo(int(process._handle), ctypes.byref(counters), counters.cb):
            peak = max(peak, counters.PrivateUsage)
        time.sleep(0.005)
    stdout, stderr = process.communicate()
    return {
        "command": [str(value) for value in command], "exit_code": process.returncode,
        "stdout": stdout.decode("utf-8", errors="replace"), "stderr": stderr.decode("utf-8", errors="replace"),
        "elapsed_ms": round((time.perf_counter() - started) * 1000, 3), "peak_private_bytes": peak,
    }


def require(condition, message):
    if not condition:
        raise AssertionError(message)


def normalized(text):
    return "".join(text.split())


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--exe", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--tool-dir", type=Path, default=ROOT / "artifacts/pdf-tools")
    args = parser.parse_args()
    sys.path.insert(0, str(args.tool_dir))
    from pypdf import PdfReader
    import fitz
    from PIL import Image, ImageDraw

    exe = args.exe.resolve()
    output = args.output.resolve()
    require(exe.is_file(), f"Missing release exe: {exe}")
    require(not output.exists(), f"Refusing to overwrite evidence directory: {output}")
    output.mkdir(parents=True)
    font_bytes = (ROOT / "resources/NotoSans-PartsPrice.ttf").read_bytes()
    report = {"status": "PASS", "exe": str(exe), "exe_sha256": hashlib.sha256(exe.read_bytes()).hexdigest().upper(), "fixtures": [], "runs": [], "second_windows_pc": "NOT_RUN: no second PC supplied"}
    for pages in [3, 10]:
        own = output / f"own-{pages}"
        pdf = output / f"proposal-{pages}.pdf"
        result = run([exe, "--r0-t05", own, pdf, str(pages)])
        report["runs"].append(result)
        require(result["exit_code"] == 0, f"PDF generation failed: {result}")
        receipt = json.loads(result["stdout"].strip().splitlines()[-1])
        require(receipt["pages"] == pages, f"Expected {pages} pages, got {receipt['pages']}")
        require(receipt["registered"] is True, "PDF was not registered")
        require(receipt["generation_us"] <= 2_000_000, "PDF generation exceeded 2 seconds")
        require(result["peak_private_bytes"] <= 96 * 1024 * 1024, "PDF private bytes exceeded 96 MiB")
        digest = hashlib.sha256(pdf.read_bytes()).hexdigest().upper()
        require(digest == receipt["sha256"], "Receipt hash differs from PDF")
        reader = PdfReader(pdf, strict=True)
        require(len(reader.pages) == pages, "pypdf page count differs")
        text = "\n".join(page.extract_text() for page in reader.pages)
        compact = normalized(text)
        for required in ["ПредложениеR0-T05-PROTOTYPE", "Фильтрмасляный", "Oilfilter", "TOYOTA-17801-25020-ОЧЕНЬ-ДЛИННЫЙ-ИСХОДНЫЙ-НОМЕР", "Итогоповыбраннымвариантам", "Наличиеиценунеобходимоподтвердитьпередзаказом", "Запр.2", "Заказ2шт.", "Факт.2шт."]:
            require(normalized(required) in compact, f"Missing extracted PDF content: {required}")
        for forbidden in ["закуп", "марж", "нацен", "margin", "purchase", "m_bp", "fixed_kop"]:
            require(forbidden not in text.casefold(), f"Forbidden client field in PDF: {forbidden}")
        for index, page in enumerate(reader.pages, 1):
            page_text = normalized(page.extract_text())
            require(f"Страница{index}из{pages}" in page_text, f"Missing page number {index}/{pages}")
            require("Наименование/срок" in page_text, f"Missing repeated table header on page {index}")
            font = page["/Resources"]["/Font"]["/F1"].get_object()
            cmap = font["/ToUnicode"].get_object().get_data().decode("ascii")
            counts = [int(value) for value in re.findall(r"(\d+) beginbfchar", cmap)]
            require(counts and max(counts) <= 100, "Invalid ToUnicode bfchar blocks")
            descendant = font["/DescendantFonts"][0].get_object()
            descriptor = descendant["/FontDescriptor"].get_object()
            embedded = descriptor["/FontFile2"].get_object().get_data()
            require(embedded == font_bytes, "Embedded font differs from Noto subset resource")
        extracted = output / f"proposal-{pages}-xpdf.txt"
        xpdf = subprocess.run(["pdftotext", "-enc", "UTF-8", "-layout", str(pdf), str(extracted)], capture_output=True, timeout=15)
        require(xpdf.returncode == 0, f"pdftotext failed: {xpdf.stderr!r}")
        xpdf_text = extracted.read_text(encoding="utf-8")
        require("Фильтр масляный" in xpdf_text and "TOYOTA" in xpdf_text, "Xpdf Unicode extraction failed")
        document = fitz.open(pdf)
        require(len(document) == pages, "PyMuPDF page count differs")
        collisions = []
        render_dir = output / "renders"
        render_dir.mkdir(exist_ok=True)
        thumbnails = []
        for index, page in enumerate(document, 1):
            page_text = page.get_text()
            require("Фильтр масляный" in text, "PyMuPDF could not extract document Unicode")
            spans = []
            for block in page.get_text("dict")["blocks"]:
                if block.get("type") != 0:
                    continue
                for line in block["lines"]:
                    for span in line["spans"]:
                        box = span["bbox"]
                        require(box[0] >= -0.1 and box[1] >= -0.1 and box[2] <= page.rect.width + 0.1 and box[3] <= page.rect.height + 0.1, f"Text outside page: {span}")
                        if span["text"].strip():
                            spans.append((fitz.Rect(box), span["text"]))
            for left in range(len(spans)):
                for right in range(left + 1, len(spans)):
                    intersection = spans[left][0] & spans[right][0]
                    if not intersection.is_empty and intersection.width > 1 and intersection.height > 1:
                        collisions.append({"page": index, "left": spans[left][1], "right": spans[right][1], "box": list(intersection)})
            pixmap = page.get_pixmap(matrix=fitz.Matrix(1.5, 1.5), alpha=False)
            rendered = render_dir / f"proposal-{pages}-page-{index:02}.png"
            pixmap.save(rendered)
            image = Image.open(rendered).convert("RGB")
            image.thumbnail((298, 421))
            thumbnails.append(image.copy())
        require(not collisions, f"Text overlaps detected: {collisions[:10]}")
        columns = 5
        rows = (len(thumbnails) + columns - 1) // columns
        sheet = Image.new("RGB", (columns * 308, rows * 441), "white")
        draw = ImageDraw.Draw(sheet)
        for index, image in enumerate(thumbnails):
            x, y = (index % columns) * 308, (index // columns) * 441
            sheet.paste(image, (x, y + 16))
            draw.text((x + 4, y + 2), f"{pages}-page PDF: {index + 1}", fill="black")
        sheet.save(render_dir / f"contact-{pages}.png")
        before = pdf.read_bytes()
        connection = sqlite3.connect(own / "partsprice.db")
        exports_before = connection.execute("SELECT count(*) FROM export_records").fetchone()[0]
        connection.close()
        collision = run([exe, "--r0-t05", own, pdf, str(pages)])
        report["runs"].append(collision)
        require(collision["exit_code"] != 0 and "PDF_PUBLISH" in collision["stderr"], "Existing PDF was not protected from replacement")
        require(pdf.read_bytes() == before, "Existing PDF bytes changed after collision")
        connection = sqlite3.connect(own / "partsprice.db")
        exports_after = connection.execute("SELECT count(*) FROM export_records").fetchone()[0]
        connection.close()
        require(exports_before == exports_after, "Collision created a duplicate export record")
        require(not list(output.glob("*.tmp")), "Temporary PDF survived publication failure")
        report["fixtures"].append({"pages": pages, "path": str(pdf), "sha256": digest, "size_bytes": pdf.stat().st_size, "generation_us": receipt["generation_us"], "peak_private_bytes": result["peak_private_bytes"], "font_embedded": True, "unicode_copy_pypdf_xpdf_pymupdf": True, "text_overlap": False, "atomic_collision_preserved": True, "render_contact": str(render_dir / f"contact-{pages}.png")})
    report_path = output / "pdf-report.json"
    report_path.write_text(json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8")
    print(json.dumps({"status": "PASS", "report": str(report_path), "fixtures": report["fixtures"]}, ensure_ascii=False))


if __name__ == "__main__":
    main()
