from pathlib import Path
import argparse
import hashlib
import json
import re
import sqlite3
import subprocess
import sys


ROOT = Path(__file__).resolve().parents[1]
SECRET = b"PP-SYNTHETIC-SECRET-9F27C541"
NAME = b"PERSONAL_NAME_MARKER_71"
CONTACT = b"PERSONAL_CONTACT_MARKER_71"


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest().upper()


def compact(text):
    return "".join(text.split())


def require(condition, message):
    if not condition:
        raise AssertionError(message)


def contains(path, marker):
    return path.exists() and marker in path.read_bytes()


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--data", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--tool-dir", type=Path, default=ROOT / "artifacts/pdf-tools")
    args = parser.parse_args()
    data, output = args.data.resolve(), args.output.resolve()
    require(not output.exists(), f"Refusing to overwrite evidence: {output}")
    output.mkdir(parents=True)
    sys.path.insert(0, str(args.tool_dir))
    from pypdf import PdfReader
    import fitz
    from PIL import Image, ImageDraw

    database = data / "partsprice.db"
    connection = sqlite3.connect(f"file:{database.as_posix()}?mode=ro", uri=True)
    require(connection.execute("PRAGMA user_version").fetchone()[0] == 5, "Database schema is not 5")
    require(connection.execute("PRAGMA quick_check").fetchone()[0] == "ok", "quick_check failed")
    require(not connection.execute("PRAGMA foreign_key_check").fetchall(), "foreign_key_check failed")
    require(connection.execute("SELECT count(*) FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%'").fetchone()[0] == 26, "Table count differs")
    require(connection.execute("SELECT count(*) FROM recent_requests").fetchone()[0] == 20, "Recent limit differs")
    require(connection.execute("SELECT count(*) FROM proposals WHERE proposal_number='HIST-000'").fetchone()[0] == 0, "Deleted history remains")
    require(connection.execute("SELECT count(*) FROM proposals WHERE (client_name IS NOT NULL OR client_contact IS NOT NULL) AND id IN (SELECT proposal_id FROM proposal_events WHERE event_type='CONTACT_ANONYMIZED')").fetchone()[0] == 0, "Anonymized proposal contacts remain")
    require(connection.execute("SELECT count(*) FROM proposal_versions WHERE contact_name IS NOT NULL OR contact_value IS NOT NULL").fetchone()[0] == 0, "Version contacts remain")
    require(connection.execute("SELECT count(*) FROM proposal_events WHERE event_type='CONTACT_ANONYMIZED'").fetchone()[0] == 1, "Anonymization event differs")
    exports = connection.execute("SELECT version_id, path, hex(sha256) FROM export_records ORDER BY path").fetchall()
    require(len(exports) == 3, "Expected v1 PDF/text and v2 PDF export records")
    export_checks = []
    for version, name, recorded in exports:
        path = Path(name)
        require(path.is_file(), f"Export is absent: {path}")
        require(digest(path) == recorded, f"Export hash differs: {path}")
        export_checks.append({"version_id": version.hex().upper(), "path": str(path), "sha256": recorded, "size_bytes": path.stat().st_size})
    plan_queries = {
        "date": ("SELECT p.id FROM proposals p WHERE p.created_utc>=1 AND p.created_utc<200 ORDER BY p.created_utc DESC,p.id DESC LIMIT 100", "proposal_history_date_id"),
        "client": ("SELECT p.id FROM proposals p WHERE p.client_name='History Client' ORDER BY p.created_utc DESC,p.id DESC LIMIT 100", "proposal_history_client_id"),
        "state": ("SELECT p.id FROM proposals p WHERE p.state='ISSUED' ORDER BY p.created_utc DESC,p.id DESC LIMIT 100", "proposal_history_state_id"),
        "number": ("SELECT p.id FROM proposals p JOIN (SELECT p2.id AS id FROM proposal_groups g JOIN proposals p2 ON p2.active_version_id=g.version_id WHERE g.normalized='clienta' GROUP BY p2.id) nf ON nf.id=p.id", "proposal_history_number"),
        "supplier": ("SELECT p.id FROM proposals p JOIN (SELECT v2.proposal_id AS id FROM proposal_lines l JOIN proposal_groups g ON g.id=l.group_id JOIN proposal_versions v2 ON v2.id=g.version_id WHERE l.supplier='AUTO Supplier' GROUP BY v2.proposal_id) sf ON sf.id=p.id", "proposal_history_supplier"),
    }
    query_plans = {}
    for kind, (query, index) in plan_queries.items():
        plan = [row[3] for row in connection.execute("EXPLAIN QUERY PLAN " + query)]
        require(any(index in detail for detail in plan), f"{kind} filter does not use {index}: {plan}")
        query_plans[kind] = plan
    connection.close()

    scan_paths = [database, Path(str(database) + "-wal"), data / "exports/diagnostic.txt"]
    scan_paths += list((data / "backups").glob("partsprice-backup-*.db"))
    scan_paths += [data / "logs/errors.log", data / "logs/errors.prev.log"]
    for path in scan_paths:
        for marker in (SECRET, NAME, CONTACT):
            require(not contains(path, marker), f"Plaintext marker {marker!r} found in {path}")
    backups = list((data / "backups").glob("partsprice-backup-*.db"))
    require(len(backups) == 5, "Backup rotation differs from five")
    for path in backups:
        connection = sqlite3.connect(f"file:{path.as_posix()}?mode=ro&immutable=1", uri=True)
        require(connection.execute("PRAGMA user_version").fetchone()[0] == 5, "Backup schema differs")
        require(connection.execute("PRAGMA quick_check").fetchone()[0] == "ok", f"Backup quick_check failed: {path}")
        require(not connection.execute("PRAGMA foreign_key_check").fetchall(), f"Backup FK check failed: {path}")
        connection.close()

    text_path = data / "exports/client-v1.txt"
    safe_text = text_path.read_text(encoding="utf-8")
    for required in ("CLIENT-A", "CLIENT-B", "CLIENT-C", "400.00 RUB", "Выбрано 2 из 3", "не является полной стоимостью"):
        require(required in safe_text, f"Client text lacks {required}")
    for forbidden in ("SERVICE-OFFER-ID-HIDDEN", "INTERNAL-RULE-HIDDEN", "example.invalid", "purchase_kop", "margin_bp", SECRET.decode(), "```", "<html"):
        require(forbidden not in safe_text, f"Client text contains forbidden field {forbidden}")

    reports = []
    collisions = []
    thumbnails = []
    render_dir = output / "renders"
    render_dir.mkdir()
    for filename, minimum_pages in (("client-v1.pdf", 1), ("client-v2.pdf", 1), ("layout-long.pdf", 3)):
        path = data / "exports" / filename
        reader = PdfReader(path, strict=True)
        pages = len(reader.pages)
        require(pages >= minimum_pages, f"Unexpected page count for {filename}: {pages}")
        extracted = "\n".join(page.extract_text() for page in reader.pages)
        normalized = compact(extracted)
        for required in ("Предложение", "CLIENT-A", "Oilfilter", "Итогоповыбраннымвариантам", "Наличиеиценунеобходимоподтвердитьпередзаказом"):
            require(compact(required) in normalized, f"{filename}: missing {required}")
        if filename == "client-v1.pdf":
            for required in ("CLIENT-B", "CLIENT-C", "400.00", "Выбрано2из3", "неявляетсяполнойстоимостью"):
                require(compact(required) in normalized, f"client PDF lacks {required}")
        for forbidden in ("SERVICE-OFFER-ID-HIDDEN", "INTERNAL-RULE-HIDDEN", "example.invalid", "purchase_kop", "margin_bp", SECRET.decode()):
            require(forbidden not in extracted, f"{filename}: forbidden {forbidden}")
        for index, page in enumerate(reader.pages, 1):
            page_text = compact(page.extract_text())
            require(f"Страница{index}из{pages}" in page_text, f"{filename}: page number missing")
            require("Наименование/срок" in page_text, f"{filename}: repeated table header missing")
            font = page["/Resources"]["/Font"]["/F1"].get_object()
            cmap = font["/ToUnicode"].get_object().get_data().decode("ascii")
            counts = [int(value) for value in re.findall(r"(\d+) beginbfchar", cmap)]
            require(counts and max(counts) <= 100, "Invalid ToUnicode blocks")
            descendant = font["/DescendantFonts"][0].get_object()
            descriptor = descendant["/FontDescriptor"].get_object()
            require(descriptor["/FontFile2"].get_object().get_data() == (ROOT / "resources/NotoSans-PartsPrice.ttf").read_bytes(), "Embedded font differs")
        xpdf_path = output / f"{filename}.xpdf.txt"
        result = subprocess.run(["pdftotext", "-enc", "UTF-8", "-layout", str(path), str(xpdf_path)], capture_output=True, timeout=30)
        require(result.returncode == 0, f"Xpdf failed for {filename}: {result.stderr!r}")
        require("Oil filter" in xpdf_path.read_text(encoding="utf-8"), "Xpdf Unicode extraction failed")
        document = fitz.open(path)
        for index, page in enumerate(document, 1):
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
                        collisions.append({"file": filename, "page": index, "left": spans[left][1], "right": spans[right][1]})
            if filename == "layout-long.pdf":
                pixmap = page.get_pixmap(matrix=fitz.Matrix(1.2, 1.2), alpha=False)
                rendered = render_dir / f"page-{index:02}.png"
                pixmap.save(rendered)
                image = Image.open(rendered).convert("RGB")
                image.thumbnail((298, 421))
                thumbnails.append(image.copy())
        reports.append({"path": str(path), "pages": pages, "sha256": digest(path), "unicode_pypdf_xpdf_pymupdf": True, "embedded_font": True})
    require(not collisions, f"Text collisions: {collisions[:10]}")
    columns = 5
    rows = (len(thumbnails) + columns - 1) // columns
    sheet = Image.new("RGB", (columns * 308, rows * 441), "white")
    draw = ImageDraw.Draw(sheet)
    for index, image in enumerate(thumbnails):
        x, y = (index % columns) * 308, (index // columns) * 441
        sheet.paste(image, (x, y + 16))
        draw.text((x + 4, y + 2), f"Client layout page {index + 1}", fill="black")
    contact_sheet = render_dir / "contact.png"
    sheet.save(contact_sheet)
    report = {
        "status": "PASS", "schema": 5, "tables": 26, "quick_check": "ok", "foreign_key_check": [],
        "exports": export_checks, "pdfs": reports, "text_collisions": collisions,
        "history_query_plans": query_plans,
        "contact_sheet": str(contact_sheet), "backup_count": len(backups),
        "plaintext_markers_absent": True, "contacts_cleared": True,
        "second_windows_pc": "NOT_RUN", "second_user": "NOT_RUN", "benchmark": "NOT_RUN",
    }
    path = output / "client-export-report.json"
    path.write_text(json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8")
    print(json.dumps({"status": "PASS", "report": str(path)}, ensure_ascii=False))


if __name__ == "__main__":
    main()
