"""Reproduce the bundled OFL font from the pinned Google Fonts source.

Run with fonttools 4.61.1; the source font is supplied explicitly, never taken
from a game. No game-specific subsetting is performed.
"""
import argparse
import hashlib
from pathlib import Path
from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont

SOURCE_URL = "https://raw.githubusercontent.com/google/fonts/1179807583d55291a13604e30b6affd988d08bb4/ofl/notosanssc/NotoSansSC%5Bwght%5D.ttf"
SOURCE_SHA256 = "a3041811a78c361b1de50f953c805e0244951c21c5bd412f7232ef0d899af0da"

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source", type=Path, required=True)
    args = parser.parse_args()
    if hashlib.sha256(args.source.read_bytes()).hexdigest() != SOURCE_SHA256:
        raise SystemExit("Source SHA-256 differs from the pinned Google Fonts font")
    font = TTFont(args.source, recalcTimestamp=False)
    assert "glyf" in font and "CFF " not in font
    instantiateVariableFont(font, {"wght": 400}, inplace=True)
    for record in font["name"].names:
        names = {1: "Noto Sans SC", 2: "Regular", 4: "Noto Sans SC Regular", 6: "NotoSansSC-Regular"}
        if record.nameID in names:
            record.string = names[record.nameID].encode(record.getEncoding())
    output = Path(__file__).resolve().parent.parent / "android/app/src/main/assets/fonts/NotoSansSC-Regular.ttf"
    output.parent.mkdir(parents=True, exist_ok=True)
    font.save(output)
    print(f"{output.name}: {output.stat().st_size} bytes; sha256={hashlib.sha256(output.read_bytes()).hexdigest()}")

if __name__ == "__main__":
    main()
