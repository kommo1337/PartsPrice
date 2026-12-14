from html.parser import HTMLParser
from dependency_notices import generate as generate_cargo_notices
from pathlib import Path
import re
import subprocess

ROOT = Path(__file__).resolve().parents[1]


class NoticeText(HTMLParser):
    block_tags = {
        "br", "details", "div", "h1", "h2", "h3", "li", "p", "pre", "summary",
    }

    def __init__(self):
        super().__init__(convert_charrefs=True)
        self.parts = []

    def handle_starttag(self, tag, attrs):
        if tag in self.block_tags:
            self.parts.append("\n")

    def handle_endtag(self, tag):
        if tag in self.block_tags:
            self.parts.append("\n")

    def handle_data(self, data):
        self.parts.append(data)


sysroot = Path(subprocess.check_output(
    ["rustc", "--print", "sysroot"], text=True, encoding="utf-8"
).strip())
rust_version = subprocess.check_output(
    ["rustc", "--version"], text=True, encoding="utf-8"
).strip()
source = sysroot / "share/doc/rust/COPYRIGHT-library.html"
if not source.is_file():
    raise SystemExit(f"Rust standard-library copyright file not found: {source}")

parser = NoticeText()
parser.feed(source.read_text(encoding="utf-8"))
text = "".join(parser.parts).replace("\r\n", "\n").replace("\r", "\n")
text = "\n".join(line.rstrip() for line in text.splitlines())
text = re.sub(r"\n{3,}", "\n\n", text).strip()

header = f"""PartsPrice 0.0.0 — R0 third-party notices

The Rust standard library, selected Cargo runtime dependencies, and bundled SQLite are statically linked.
The notices below are reproduced from the pinned toolchain's COPYRIGHT-library.html.
Supplemental full license texts follow the generated Rust notices.
Cargo runtime dependency notices follow the supplemental texts.

Toolchain: {rust_version}
Source document: share/doc/rust/COPYRIGHT-library.html
Upstream project: https://www.rust-lang.org/

"""

supplements = []
for license_name in ["Noto-Sans-OFL", "Unicode-3.0", "BSD-2-Clause", "MPL-2.0"]:
    supplement_path = ROOT / f"resources/licenses/{license_name}.txt"
    supplement = supplement_path.read_text(encoding="utf-8").strip()
    supplements.append(
        f"Supplemental full license text: {license_name}\n"
        f"Source: resources/licenses/{license_name}.txt\n\n{supplement}"
    )

output = ROOT / "resources/NOTICES.txt"
cargo_notices = generate_cargo_notices()
(ROOT / "resources/DEPENDENCY_NOTICES.txt").write_text(cargo_notices, encoding="utf-8", newline="\n")
notices = header + text + "\n\n" + "\n\n".join(supplements) + "\n\n" + cargo_notices
output.write_text(notices, encoding="utf-8", newline="\n")
print(f"Wrote {output} ({output.stat().st_size} bytes)")
