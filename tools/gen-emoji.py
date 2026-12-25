#!/usr/bin/python3
"""Generates crates/characters-data/src/tables.rs from Unicode's emoji-test.txt and CLDR's English annotations.

usage: python3 -I tools/gen-emoji.py DATA_DIR [FONT]

DATA_DIR holds emoji-test.txt, annotations-en.xml and annotationsDerived-en.xml:
  https://unicode.org/Public/emoji/latest/emoji-test.txt
  https://raw.githubusercontent.com/unicode-org/cldr/main/common/annotations/en.xml
  https://raw.githubusercontent.com/unicode-org/cldr/main/common/annotationsDerived/en.xml

FONT (default: the file fontconfig picks for "Noto Color Emoji") is the font the popup draws with. Every
entry is shaped with it (crates/emoji-coverage); an emoji the font cannot draw as one glyph is left out, and so
is a skin tone flag when any of its five variants cannot be drawn.
The output has one string blob and fixed-size records of offsets, so the tables hold no pointers: they
need no relocation at load and stay clean, shared file pages.
"""
import re
import subprocess
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

TONES = {0x1F3FB: 1, 0x1F3FC: 2, 0x1F3FD: 3, 0x1F3FE: 4, 0x1F3FF: 5}
GROUPS = [
    "Smileys & Emotion",
    "People & Body",
    "Animals & Nature",
    "Food & Drink",
    "Travel & Places",
    "Activities",
    "Objects",
    "Symbols",
    "Flags",
]
FE0F = "\ufe0f"


def strip_vs(s):
    return s.replace(FE0F, "")


def apply_tone(base, tone):
    """The tone variant of `base`: the modifier right after the first character, which drops a variation selector."""
    mod = chr(0x1F3FA + tone)
    rest = base[1:]
    if rest.startswith(FE0F):
        rest = rest[1:]
    return base[0] + mod + rest


def load_keywords(data):
    kws = {}
    for name in ("annotations-en.xml", "annotationsDerived-en.xml"):
        root = ET.parse(data / name).getroot()
        for a in root.iter("annotation"):
            if a.get("type") == "tts" or not a.text:
                continue
            key = strip_vs(a.get("cp"))
            words = [w.strip() for w in a.text.split("|") if w.strip()]
            kws.setdefault(key, words)
    return kws


def default_font():
    out = subprocess.run(["fc-match", "-f", "%{file}", "Noto Color Emoji"], capture_output=True, text=True, check=True)
    return out.stdout


def drawn(font, texts):
    """Which of `texts` the font draws, as a list of booleans, from the emoji-coverage tool."""
    root = Path(__file__).resolve().parent.parent
    run = subprocess.run(
        ["cargo", "run", "--release", "-q", "-p", "emoji-coverage", "--", font],
        input="\n".join(texts) + "\n", capture_output=True, text=True, cwd=root,
    )
    if run.returncode != 0:
        sys.exit(f"emoji-coverage failed: {run.stderr}")
    answers = run.stdout.split()
    if len(answers) != len(texts):
        sys.exit("emoji-coverage answered a different number of lines")
    return [a == "1" for a in answers]


def main():
    data = Path(sys.argv[1])
    font = sys.argv[2] if len(sys.argv) > 2 else default_font()
    max_version = 99.0
    kws = load_keywords(data)
    group = None
    base = []  # (text, name, group index, version)
    toned = {}  # base text -> set of tones seen
    line_re = re.compile(r"^([0-9A-F ]+?)\s*;\s*(\S+)\s*# \S+ E([0-9.]+) (.*)$")
    for line in (data / "emoji-test.txt").read_text(encoding="utf-8").splitlines():
        if line.startswith("# group:"):
            group = line.split(":", 1)[1].strip()
            continue
        m = line_re.match(line)
        if not m or m.group(2) != "fully-qualified":
            continue
        if group == "Component" or group not in GROUPS:
            continue
        cps = [int(x, 16) for x in m.group(1).split()]
        version = float(m.group(3))
        if version > max_version:
            continue
        text = "".join(map(chr, cps))
        name = m.group(4)
        tone_marks = [c for c in cps if c in TONES]
        if len(tone_marks) == 1 and cps[0] not in TONES:
            # A single-person variant: remember which base it belongs to.
            tone = TONES[tone_marks[0]]
            i = next(n for n, c in enumerate(cps) if c in TONES)
            toned.setdefault(("v", text), (tone, cps, i))
            continue
        if tone_marks:
            continue  # two-person sequences with tones: a later milestone
        base.append((text, name, GROUPS.index(group), version))

    ok = drawn(font, [t for t, *_ in base])
    left_out = [b for b, d in zip(base, ok) if not d]
    base = [b for b, d in zip(base, ok) if d]
    print(f"{len(left_out)} emoji left out, the font cannot draw them: " + " ".join(b[0] for b in left_out[:40]))
    by_text = {t: i for i, (t, *_rest) in enumerate(base)}
    tone_flag = set()
    variants = {}
    for (_, text), (tone, cps, i) in toned.items():
        plain_cps = cps[:i] + cps[i + 1 :]
        plain = "".join(map(chr, plain_cps))
        # The base may carry FE0F right after its first character, which the variant lacks.
        candidates = [plain, plain[0] + FE0F + plain[1:]]
        hit = next((c for c in candidates if c in by_text), None)
        if hit is None:
            continue
        if apply_tone(hit, tone) != text:
            sys.exit(f"tone rule does not rebuild {text!r} from {hit!r}")
        tone_flag.add(hit)
        variants.setdefault(hit, []).append(text)
    # A tone is offered only when the font draws all five variants.
    names = sorted(variants)
    fine = drawn(font, [t for n in names for t in variants[n]])
    pos = 0
    for n in names:
        count = len(variants[n])
        if not all(fine[pos : pos + count]):
            tone_flag.discard(n)
        pos += count

    blob = []
    size = 0
    records = []
    for text, name, g, _v in base:
        k = kws.get(strip_vs(text), [])
        kw = "|".join(w for w in k if w != name)
        parts = (text, name, kw)
        enc = [p.encode() for p in parts]
        if any(len(e) > 255 for e in enc[:2]) or len(enc[2]) > 65535:
            sys.exit(f"field too long for {text!r}")
        flags = 1 if text in tone_flag else 0
        records.append((size, len(enc[0]), len(enc[1]), len(enc[2]), g, flags))
        for p in parts:
            blob.append(p)
            size += len(p.encode())
    out = []
    out.append("// Generated by tools/gen-emoji.py. Do not edit.\n")
    out.append(f"// {len(records)} entries, all drawn by {Path(font).name}.\n\n")
    out.append("pub static GROUP_NAMES: [&str; %d] = [\n" % len(GROUPS))
    for g in GROUPS:
        out.append(f"    {g!r},\n".replace("'", '"'))
    out.append("];\n\n")
    text_blob = "".join(blob)
    assert '"#' not in text_blob
    out.append(f'pub static BLOB: &str = r#"{text_blob}"#;\n\n')
    out.append(f"pub static RECORDS: [Record; {len(records)}] = [\n")
    for r in records:
        out.append("    Record { off: %d, text_len: %d, name_len: %d, kw_len: %d, group: %d, flags: %d },\n" % r)
    out.append("];\n")
    out.append("\nuse crate::Record;\n")
    target = Path("crates/characters-data/src/tables.rs")
    target.write_text("".join(out), encoding="utf-8")
    subprocess.run(["rustfmt", "--edition", "2024", str(target)], check=True)
    print(f"{len(records)} emoji, {len(tone_flag)} with tones, blob {len(text_blob.encode())} bytes")
    print("now run tools/gen-aliases.py: the shortcodes point at places in this table")


main()
