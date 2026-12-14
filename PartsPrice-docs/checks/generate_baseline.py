from pathlib import Path
import hashlib

ROOT = Path(__file__).resolve().parents[1]
REPORT = ROOT / "checks/BASELINE_1.0.md"
files = sorted(
    path for path in ROOT.rglob("*")
    if path.is_file()
    and path != REPORT
    and "__pycache__" not in path.parts
    and path.suffix != ".pyc"
)
lines = [
    "# `docs-baseline-1.0` — отчёт базовой версии",
    "",
    "**Состояние:** ACCEPTED; пользователь принял документационную базовую версию.",
    "",
    "Перечень включает все обычные файлы `PartsPrice-docs`, включая архивный источник и инструменты документации. Сам этот отчёт исключён из хэширования, чтобы избежать самоссылки. Повторный запуск `python checks/generate_baseline.py` из каталога `PartsPrice-docs` должен воспроизвести тот же перечень и SHA-256 при неизменных файлах.",
    "",
    f"**Хэшировано файлов:** {len(files)}",
    "",
    "| Файл | SHA-256 |",
    "|---|---|",
]
for path in files:
    relative = path.relative_to(ROOT).as_posix()
    digest = hashlib.sha256(path.read_bytes()).hexdigest()
    lines.append(f"| `{relative}` | `{digest}` |")
lines += [
    "",
    "## Проверка базовой версии",
    "",
    "1. `python checks/check_docs.py` — структурные, источниковые и hash-проверки.",
    "2. `python checks/generate_traceability.py` — перестроить производную карту после изменения норм/планов.",
    "3. `python checks/generate_baseline.py` — воспроизвести этот отчёт.",
    "4. Ручное ревью и пять сценариев зафиксированы в `docs/MIGRATION_REPORT.md`.",
    "",
    "Версия `docs-baseline-1.0` является действующим основанием для реализации, тестирования и приёмки. Последующие изменения управляются `docs/GOVERNANCE.md`; новая базовая версия фиксируется после полной проверки и пользовательского ревью.",
    "",
]
REPORT.write_text("\n".join(lines), encoding="utf-8")
print(f"Accepted baseline: {len(files)} files hashed into {REPORT.relative_to(ROOT)}")
