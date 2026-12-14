from pathlib import Path
import hashlib

from fontTools import subset
from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "resources/NotoSans-variable.ttf"
OUTPUT = ROOT / "resources/NotoSans-PartsPrice.ttf"

font = TTFont(SOURCE, recalcTimestamp=False)
instantiateVariableFont(font, {"wght": 400, "wdth": 100}, inplace=True)
options = subset.Options()
options.recalc_timestamp = False
options.hinting = False
options.glyph_names = False
options.layout_features = []
options.name_IDs = [0, 1, 2, 3, 4, 5, 6, 13, 14]
options.name_languages = [0x409]
options.notdef_glyph = True
options.notdef_outline = True
options.recommended_glyphs = True
subsetter = subset.Subsetter(options=options)
subsetter.populate(unicodes=list(range(0x20, 0x7F)) + list(range(0xA0, 0x100)) + list(range(0x400, 0x500)) + [0x2013, 0x2014, 0x2018, 0x2019, 0x201C, 0x201D, 0x2026, 0x2039, 0x203A, 0x20AC, 0x2116, 0x2212, 0x2264, 0x2265])
subsetter.subset(font)
font.save(OUTPUT)
data = OUTPUT.read_bytes()
print(f"Font subset: {len(data)} bytes; SHA-256 {hashlib.sha256(data).hexdigest().upper()}")
