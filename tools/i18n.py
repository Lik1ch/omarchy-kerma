#!/usr/bin/env python3
"""Keeps the translation catalogs in step with the code.

  tools/i18n.py keys            write tools/i18n-keys.json, every English string
  tools/i18n.py check           report missing or broken strings per language
  tools/i18n.py desktop         write pkgbuild/kerma.desktop with every language
  tools/i18n.py qrc             list every catalog in src/resources.qrc
  tools/i18n.py import <code> <file>  one translation per line, in key order

Strings come from qsTr("…") in QML and T("…") / Tr("…") in C++, plus the
English kept in tables and translated when shown (EXTRA below).
"""
import glob, json, os, re, sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
I18N = os.path.join(ROOT, "src", "i18n")

EXTRA = [
    # bindings.cpp: groups of Omarchy's own bindings
    "Apps", "Clipboard", "Dictation", "Input method", "Sound, brightness and media",
    "Windows and workspaces", "Menus and utilities", "JIS keyboard",
    # keys.cpp: named keys
    "Space", "Volume up", "Volume down", "Mute", "Microphone", "Play", "Pause", "Next", "Previous",
    "Brightness up", "Brightness down", "Calculator", "Left mouse button", "Right mouse button",
    "Middle mouse button", "Wheel down", "Wheel up",
    # security.cpp: fingers, password complaints, enrollment steps
    "Right index finger", "Right middle finger", "Right thumb", "Right ring finger", "Right little finger",
    "Left index finger", "Left middle finger", "Left thumb", "Left ring finger", "Left little finger",
    "The password is too short.", "The password is a palindrome.",
    "The new password is too similar to the old one.", "The password is based on a dictionary word.",
    "The password is too simple.", "The password has too few different characters.",
    "Good! Touch the sensor again", "Could not read it, try again", "Too fast, try again",
    "Center your finger on the sensor", "Lift your finger and touch again", "Fingerprint enrolled",
    "Could not enroll the fingerprint", "The sensor's memory is full", "This finger is already enrolled",
    # system.cpp: power profiles
    "Power saver", "Balanced", "Performance",
    # bindings.cpp: common personal bindings Omarchy has no catalog entry for
    "Universal copy", "Universal paste", "Universal cut", "Select all",
    # pkgbuild/kerma.desktop
    "Settings (Kerma)", "Key bindings, displays, window layouts, appearance, keyboard, sound, security and system",
]

PATTERN = re.compile(r'\b(?:qsTr|T|Tr)\("((?:[^"\\]|\\.)*)"')


def keys():
    found = []
    files = sorted(glob.glob(os.path.join(ROOT, "src", "*.qml")) + glob.glob(os.path.join(ROOT, "src", "qml", "*.qml"))
                   + glob.glob(os.path.join(ROOT, "src", "*.cpp")))
    for path in files:
        for m in PATTERN.finditer(open(path, encoding="utf-8").read()):
            found.append(m.group(1).encode().decode("unicode_escape").encode("latin-1").decode("utf-8"))
    out = []
    for k in found + EXTRA:
        if k not in out:
            out.append(k)
    return sorted(out)


def placeholders(text):
    return sorted(re.findall(r"%\d", text))


def check():
    wanted = keys()
    bad = 0
    for path in sorted(glob.glob(os.path.join(I18N, "*.json"))):
        code = os.path.basename(path)[:-5]
        if code == "en":
            continue
        catalog = json.load(open(path, encoding="utf-8"))
        missing = [k for k in wanted if not catalog.get(k)]
        broken = [k for k in wanted if catalog.get(k) and placeholders(k) != placeholders(catalog[k])]
        extra = [k for k in catalog if k not in wanted]
        if missing or broken or extra:
            bad += 1
            print(f"{code}: {len(missing)} missing, {len(broken)} with wrong %N, {len(extra)} unused")
            for k in broken[:5]:
                print("   wrong %N:", k, "→", catalog[k])
    print(f"{len(wanted)} strings")
    return bad


def desktop():
    name, comment = "Settings (Kerma)", "Key bindings, displays, window layouts, appearance, keyboard, sound, security and system"
    lines = ["[Desktop Entry]", "Type=Application", "Name=" + name]
    catalogs = {os.path.basename(p)[:-5]: json.load(open(p, encoding="utf-8"))
                for p in sorted(glob.glob(os.path.join(I18N, "*.json")))}
    for code, c in catalogs.items():
        if c.get(name):
            lines.append(f"Name[{code.replace('-', '_')}]={c[name]}")
    lines.append("Comment=" + comment)
    for code, c in catalogs.items():
        if c.get(comment):
            lines.append(f"Comment[{code.replace('-', '_')}]={c[comment]}")
    lines += [
        "Keywords=kerma;керма;settings;keybindings;shortcuts;monitor;display;layout;security;fingerprint;налаштування;клавіші;монітор;",
        "Exec=kerma %U", "Icon=kerma", "Terminal=false", "Categories=Settings;Qt;", "StartupWMClass=kerma",
    ]
    open(os.path.join(ROOT, "pkgbuild", "kerma.desktop"), "w", encoding="utf-8").write("\n".join(lines) + "\n")


def import_lines(code, path):
    """Builds src/i18n/<code>.json from a file with one translation per line,
    in the order of tools/i18n-keys.json (a line break inside a string is
    written as \\n)."""
    wanted = json.load(open(os.path.join(ROOT, "tools", "i18n-keys.json"), encoding="utf-8"))
    lines = [l.rstrip("\n") for l in open(path, encoding="utf-8") if l.strip() != ""]
    if len(lines) != len(wanted):
        print(f"{code}: {len(lines)} lines for {len(wanted)} strings")
        return 1
    catalog, bad = {}, 0
    for key, text in zip(wanted, lines):
        text = text.strip().replace("\\n", "\n")
        if placeholders(key) != placeholders(text):
            print(f"{code}: wrong %N in {key!r} → {text!r}")
            bad += 1
        catalog[key] = text
    json.dump(dict(sorted(catalog.items())), open(os.path.join(I18N, code + ".json"), "w", encoding="utf-8"),
              ensure_ascii=False, indent=2)
    return 1 if bad else 0


def qrc():
    """Lists every catalog in src/resources.qrc."""
    path = os.path.join(ROOT, "src", "resources.qrc")
    lines = [l for l in open(path, encoding="utf-8").read().split("\n") if "<file>i18n/" not in l]
    at = lines.index("    </qresource>")
    for p in sorted(glob.glob(os.path.join(I18N, "*.json"))):
        lines.insert(at, f"        <file>i18n/{os.path.basename(p)}</file>")
        at += 1
    open(path, "w", encoding="utf-8").write("\n".join(lines))


if __name__ == "__main__":
    command = sys.argv[1] if len(sys.argv) > 1 else "check"
    if command == "keys":
        json.dump(keys(), open(os.path.join(ROOT, "tools", "i18n-keys.json"), "w", encoding="utf-8"), ensure_ascii=False, indent=0)
        print(len(keys()))
    elif command == "check":
        sys.exit(1 if check() else 0)
    elif command == "desktop":
        desktop()
    elif command == "qrc":
        qrc()
    elif command == "import":
        sys.exit(import_lines(sys.argv[2], sys.argv[3]))
