"""Writes crates/zcel_core/src/formula/locale_names.rs: the localised names of
worksheet functions, for entering formulas in another language.

The names come from LibreOffice's translations of its function list
(`formula/messages.po`, entries with the context
`RID_STRLIST_FUNCTION_NAMES`) and of its Analysis add-in
(`scaddins/messages.po`, contexts `ANALYSIS_FUNCNAME_*`, which take
precedence), published under the Mozilla Public License 2.0 at
https://github.com/LibreOffice/translations. LibreOffice chose its
localised names to match Excel's, so they are the names users of those
languages type; OVERRIDES puts Excel's name back where LibreOffice's
differs (checked against Microsoft's function reference in that language).

Where tools/formula_names/microsoft/<lang>.tsv exists (written by
microsoft.py from the headings of Microsoft's function reference in that
language), its names are taken over LibreOffice's, and fill in functions
LibreOffice leaves in English; OVERRIDES still has the last word. A
LibreOffice name Excel could not have (lower-case letters, `_`) is left
out. Czech has no LibreOffice names, so its table is Microsoft's alone.
Japanese, Chinese and Korean are not listed: Excel keeps the English
names there, as LibreOffice and Microsoft's reference in those languages
do.

    python3 tools/formula_names/generate.py <dir> \
        > crates/zcel_core/src/formula/locale_names.rs

where <dir> holds one folder per language (`de`, `fr`, `es`, `it`, `nl`,
`pt`, `pt-BR`, `sv`, `da`, `nb`, `fi`, `pl`, `ru`, `cs`, `hu`), each with that language's `formula/messages.po` saved as
`messages.po` and `scaddins/messages.po` saved as `scaddins.po`. Only functions
zcel knows (the list in crates/zcel_core/src/formula/catalog.rs) are
written, and only names that differ from the English one. Names that
would make translation ambiguous (two functions with one localised name,
or a localised name that is another function's English name) are left
out, and reported on stderr.

locale_names.rs was last written on 2026-11-15 from the translations at
commit 9c82ddccb523e20fda8d5a855260f97d535bdeb3.
"""

import os
import re
import sys

LANGUAGES = [
    ("de", "DE"),
    ("fr", "FR"),
    ("es", "ES"),
    ("it", "IT"),
    ("nl", "NL"),
    ("pt", "PT"),
    ("pt-BR", "PT_BR"),
    ("sv", "SV"),
    ("da", "DA"),
    ("nb", "NB"),
    ("fi", "FI"),
    ("pl", "PL"),
    ("ru", "RU"),
    ("cs", "CS"),
    ("hu", "HU"),
]

# The language of Microsoft's reference for each of LANGUAGES.
MICROSOFT = {
    "de": "de-de",
    "fr": "fr-fr",
    "es": "es-es",
    "it": "it-it",
    "nl": "nl-nl",
    "pt": "pt-pt",
    "pt-BR": "pt-br",
    "sv": "sv-se",
    "da": "da-dk",
    "nb": "nb-no",
    "fi": "fi-fi",
    "pl": "pl-pl",
    "ru": "ru-ru",
    "cs": "cs-cz",
    "hu": "hu-hu",
}

# Excel's names where LibreOffice's translation differs.
OVERRIDES = {
    "de": {
        "DATEVALUE": "DATWERT",
        "FILTER": "FILTER",
        "NUMBERVALUE": "ZAHLENWERT",
        "OFFSET": "BEREICH.VERSCHIEBEN",
        "SEQUENCE": "SEQUENZ",
        "SHEET": "BLATT",
        "SHEETS": "BLÄTTER",
        "SWITCH": "ERSTERWERT",
        "TEXTJOIN": "TEXTVERKETTEN",
        "UNIQUE": "EINDEUTIG",
    },
    "fr": {
        "HSTACK": "ASSEMB.H",
        "IFNA": "SI.NON.DISP",
        "MAXIFS": "MAX.SI.ENS",
        "MINIFS": "MIN.SI.ENS",
        "SORT": "TRIER",
        "VSTACK": "ASSEMB.V",
    },
}

HERE = os.path.dirname(os.path.abspath(__file__))
CATALOG = os.path.join(HERE, "..", "..", "crates", "zcel_core", "src", "formula", "catalog.rs")


def zcel_functions():
    text = open(CATALOG, encoding="utf-8").read()
    body = text.split("const FUNCTIONS: &[FunctionInfo] = &[", 1)[1].split("\n];", 1)[0]
    return re.findall(r'f\(\s*"([^"]+)"', body)


def unquote(s):
    return s.encode("utf-8").decode("unicode_escape").encode("latin-1").decode("utf-8")


def read_po(path, wanted=lambda ctxt: ctxt == "RID_STRLIST_FUNCTION_NAMES"):
    """{msgid: msgstr} for the entries whose context is `wanted`, fuzzy
    entries skipped."""
    out = {}
    entry = {}
    key = None
    fuzzy = False

    def flush():
        nonlocal entry, fuzzy
        if (
            wanted(entry.get("msgctxt", ""))
            and entry.get("msgstr")
            and not fuzzy
        ):
            out[entry["msgid"]] = entry["msgstr"]
        entry = {}
        fuzzy = False

    for line in open(path, encoding="utf-8"):
        line = line.rstrip("\n")
        if not line.strip():
            flush()
            key = None
            continue
        if line.startswith("#,") and "fuzzy" in line:
            fuzzy = True
            continue
        if line.startswith("#"):
            continue
        m = re.match(r'^(msgctxt|msgid|msgstr) "(.*)"$', line)
        if m:
            key = m.group(1)
            entry[key] = unquote(m.group(2))
            continue
        m = re.match(r'^"(.*)"$', line)
        if m and key:
            entry[key] += unquote(m.group(1))
    flush()
    return out


def read_microsoft(lang):
    """{English: local} from microsoft/<lang>.tsv, or {} without one."""
    path = os.path.join(HERE, "microsoft", MICROSOFT[lang] + ".tsv")
    if not os.path.exists(path):
        return {}
    out = {}
    for line in open(path, encoding="utf-8"):
        line = line.rstrip("\n")
        if line and not line.startswith("#"):
            english, local = line.split("\t")
            if not english.startswith("#"):
                out[english] = local
    return out


def rust_str(s):
    return '"' + s.replace("\\", "\\\\").replace('"', '\\"') + '"'


def main():
    sys.stdout.reconfigure(encoding="utf-8", newline="\n")
    root = sys.argv[1]
    functions = zcel_functions()
    known = set(functions)
    print("//! Localised worksheet function names, written by")
    print("//! `tools/formula_names/generate.py`; do not edit by hand.")
    print("//!")
    print("//! The names are taken from LibreOffice's translations of its function")
    print("//! lists (`source/<lang>/formula/messages.po` and `scaddins/messages.po` in")
    print("//! <https://github.com/LibreOffice/translations>), which are")
    print("//! distributed under the Mozilla Public License 2.0")
    print("//! (<https://mozilla.org/MPL/2.0/>). This file, as a work derived from")
    print("//! them, is covered by the MPL 2.0 as well.")
    print("//!")
    print("//! Names in Microsoft's function reference for a language are taken over")
    print("//! LibreOffice's where the two differ (`tools/formula_names/microsoft/`),")
    print("//! and a few are corrected to Excel's by hand. Czech names come from")
    print("//! Microsoft's reference alone.")
    print("//!")
    print("//! Each table pairs an English (invariant) name with the localised one,")
    print("//! sorted by the English name; functions missing from a table keep")
    print("//! their English name in that language.")
    print()
    for n, (lang, ident) in enumerate(LANGUAGES):
        po = read_po(os.path.join(root, lang, "messages.po"))
        po.update(
            read_po(
                os.path.join(root, lang, "scaddins.po"),
                lambda ctxt: ctxt.startswith("ANALYSIS_FUNCNAME_"),
            )
        )
        po = {
            k: v
            for k, v in po.items()
            if v == v.upper() and "_" not in v
        }
        microsoft = read_microsoft(lang)
        for name, local in microsoft.items():
            # A heading naming the function as another one is named, by
            # either source, is taken for a slip in the heading.
            clash = [
                other
                for other in known
                if other != name
                and local in (po.get(other), microsoft.get(other))
            ]
            if clash:
                print(
                    f"{lang}: not taking Microsoft's {name} -> {local}"
                    f" (also {', '.join(sorted(clash))})",
                    file=sys.stderr,
                )
                continue
            po[name] = local
        po.update(OVERRIDES.get(lang, {}))
        pairs = {}
        for name in functions:
            local = po.get(name)
            if local is None or local == name:
                continue
            if not re.fullmatch(r"[\w.]+", local) or local[0].isdigit():
                print(f"{lang}: skipping {name} -> {local!r} (not a name)", file=sys.stderr)
                continue
            pairs[name] = local
        # Drop names that would make translation ambiguous.
        while True:
            seen = {}
            bad = set()
            for name, local in pairs.items():
                if local in seen:
                    bad.update({name, seen[local]})
                seen[local] = name
                if local in known and local != name and pairs.get(local, local) == local:
                    # Another function's English name, which keeps that name here.
                    bad.add(name)
            if not bad:
                break
            for name in sorted(bad):
                print(f"{lang}: dropping {name} -> {pairs[name]} (ambiguous)", file=sys.stderr)
                del pairs[name]
        print(f"/// {lang}: {len(pairs)} of {len(functions)} functions have a localised name.")
        print(f"pub(super) const {ident}: &[(&str, &str)] = &[")
        for name in sorted(pairs):
            print(f"    ({rust_str(name)}, {rust_str(pairs[name])}),")
        print("];")
        if n + 1 < len(LANGUAGES):
            print()


if __name__ == "__main__":
    main()
