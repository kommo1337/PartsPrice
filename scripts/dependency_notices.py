import hashlib
import json
from pathlib import Path
import re
import subprocess

ROOT = Path(__file__).resolve().parents[1]
BEGIN = "===== BEGIN CARGO RUNTIME DEPENDENCY NOTICES ====="
END = "===== END CARGO RUNTIME DEPENDENCY NOTICES ====="


def generate():
    metadata = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--locked", "--format-version", "1"],
        cwd=ROOT, text=True, encoding="utf-8",
    ))
    packages = {package["id"]: package for package in metadata["packages"]}
    nodes = {node["id"]: node for node in metadata["resolve"]["nodes"]}
    runtime = set()

    def visit(package_id):
        if package_id in runtime:
            return
        runtime.add(package_id)
        for dependency in nodes[package_id]["deps"]:
            if any(kind["kind"] is None for kind in dependency["dep_kinds"]):
                visit(dependency["pkg"])

    visit(metadata["resolve"]["root"])
    parts = [BEGIN,
             "The following packages and bundled SQLite are statically linked into PartsPrice.exe.",
             "Build-only Cargo packages are reviewed in DEPENDENCY_INVENTORY.md and are not distributed in the PE.",
             f"Pinned runtime packages: {len(runtime) - 1}.", ""]
    seen_texts = set()
    for package_id in sorted(runtime):
        package = packages[package_id]
        if package["source"] is None:
            continue
        directory = Path(package["manifest_path"]).parent
        authors = package.get("authors") or ["See package copyright notices"]
        parts.extend([
            f"Package: {package['name']} {package['version']}",
            f"Source: {package['source']}",
            f"License expression: {package.get('license') or 'See bundled notices'}",
            f"Authors: {', '.join(authors)}",
            f"Crate manifest: {package['name']}-{package['version']}/Cargo.toml", "",
        ])
        files = sorted(path for path in directory.iterdir()
                       if path.is_file() and re.match(r"^(?:LICENSE|COPYING|COPYRIGHT)(?:[._-]|$)", path.name, re.I))
        for path in files:
            text = path.read_text(encoding="utf-8").strip()
            digest = hashlib.sha256(text.encode("utf-8")).hexdigest()
            if digest in seen_texts:
                continue
            seen_texts.add(digest)
            parts.extend([f"Notice source: {package['name']}/{path.name}", text, ""])
        if package["name"] == "libsqlite3-sys":
            sqlite_source = directory / "sqlite3/sqlite3.c"
            lines = sqlite_source.read_text(encoding="utf-8").splitlines()
            version = re.search(r"version ([0-9.]+)", "\n".join(lines[:8])).group(1)
            sqlite_notice = "\n".join([
                f"Bundled SQLite version: {version}",
                "Source: libsqlite3-sys/sqlite3/sqlite3.c",
                "SQLite authors disclaim copyright to the SQLite source code; it is in the public domain.",
                "Original source notices:",
                *lines[0:24],
                *lines[31:42],
            ])
            parts.extend([sqlite_notice, ""])
    parts.append(END)
    return "\n".join(parts) + "\n"


def main():
    section = generate()
    output = ROOT / "resources/DEPENDENCY_NOTICES.txt"
    output.write_text(section, encoding="utf-8", newline="\n")
    notices_path = ROOT / "resources/NOTICES.txt"
    notices = notices_path.read_text(encoding="utf-8")
    pattern = re.compile(re.escape(BEGIN) + r".*?" + re.escape(END) + r"\n?", re.S)
    if pattern.search(notices):
        notices = pattern.sub(section, notices)
    else:
        notices = notices.rstrip() + "\n\n" + section
    notices_path.write_text(notices, encoding="utf-8", newline="\n")
    print(f"Wrote {output} ({output.stat().st_size} bytes)")
    print(f"Updated {notices_path} ({notices_path.stat().st_size} bytes)")


if __name__ == "__main__":
    main()
