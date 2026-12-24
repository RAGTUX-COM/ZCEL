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
language), its names are taken over LibreOffice's, since Excel is the
oracle, and fill in functions LibreOffice leaves in English; a translated
heading that keeps the English name takes it over LibreOffice's
translation. A heading that gives another function's name is taken for a
slip. OVERRIDES still has the last word. A LibreOffice name Excel could
not have (lower-case letters, or `_` outside Turkish) is left out. Czech
has no LibreOffice names, so its table is Microsoft's alone. Japanese,
Chinese and Korean are not listed: Excel keeps the English names there,
as LibreOffice and Microsoft's reference in those languages do.

    python3 tools/formula_names/generate.py <dir> \
        > crates/zcel_core/src/formula/locale_names.rs

where <dir> holds one folder per language (`de`, `fr`, `es`, `it`, `nl`,
`pt`, `pt-BR`, `sv`, `da`, `nb`, `fi`, `pl`, `ru`, `cs`, `hu`, `tr`), each
with that language's `formula/messages.po` saved as `messages.po` and
`scaddins/messages.po` saved as `scaddins.po`. Only functions zcel knows
(the list in crates/zcel_core/src/formula/catalog.rs) are written, and
only names that differ from the English one. Names that would make
translation ambiguous (two functions with one localised name, or a
localised name that is another function's English name, compared as
locale.rs looks them up: in upper case, Turkish's `İ` read as `I`) are
left out, and reported on stderr.

Every name the two sources disagree on, and every name left out, is
written to tools/formula_names/disagreements.tsv with the name taken.

locale_names.rs was last written on 2026-12-14 from the translations at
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
    ("tr", "TR"),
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
    "tr": "tr-tr",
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

# FORECAST.ETS and its companions, which have one article for all of
# them (https://support.microsoft.com/<lang>/office/
# forecasting-functions-reference-897a2fe9-6595-4680-a0b0-93e0308d5f6e),
# so microsoft.py finds none: the names its headings gave on 2026-12-23,
# for the function itself and after it for CONFINT, SEASONALITY and STAT.
# LibreOffice's functions of these names are others. Czech has the
# English names.
FORECAST_ETS = {
    "de": "PROGNOSE.ETS KONFINT SAISONALITÄT STAT",
    "fr": "PREVISION.ETS CONFINT CARACTERESAISONNIER STAT",
    "es": "PRONOSTICO.ETS CONFINT ESTACIONALIDAD ESTADISTICA",
    "it": "PREVISIONE.ETS INTCONF STAGIONALITÀ STAT",
    "nl": "VOORSPELLEN.ETS CONFINT SEASONALITY STAT",
    "pt": "PREVISÃO.ETS CONFINT SAZONALIDADE ESTATÍSTICA",
    "pt-BR": "PREVISÃO.ETS CONFINT SAZONALIDADE STAT",
    "sv": "PROGNOS.ETS KONFINT SÄSONGSBEROENDE STAT",
    "da": "PROGNOSE.ETS CONFINT SÆSONUDSVING STAT",
    "nb": "PROGNOSE.ETS CONFINT SESONGAVHENGIGHET STAT",
    "fi": "ENNUSTE.ETS CONFINT KAUSIVAIHTELU STAT",
    "pl": "REGLINX.ETS CONFINT SEZONOWOŚĆ STATYSTYKA",
    "ru": "ПРЕДСКАЗ.ETS ДОВИНТЕРВАЛ СЕЗОННОСТЬ СТАТ",
    "hu": "ELŐREJELZÉS.ESIM KONFINT SZEZONALITÁS STAT",
    "tr": "TAHMİN.ETS GVNARAL MEVSİMSELLİK İSTAT",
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


# Languages whose Excel names have `_` in them (Turkish BAĞ_DEĞ_SAY for
# COUNT, İÇ_VERİM_ORANI for IRR, as Microsoft's reference gives them).
# Elsewhere a LibreOffice name with `_` is its own (SAMMANFOGA_EXCEL).
UNDERSCORES = {"tr"}


def excel_could_name(lang, name):
    """Whether Excel could have `name` in `lang`: upper case, and no `_`
    where that language's names have none."""
    return name == name.upper() and ("_" not in name or lang in UNDERSCORES)


def fold(s):
    """A name as it is looked up: in upper case, with Turkish's dotted
    capital I taken for I (Excel takes `indis` for `İNDİS`)."""
    if s is None:
        return None
    return s.upper().replace("İ", "I").replace("\u0307", "")


# The error values whose spelling the sources give, as English writes them.
ERRORS = [
    "#NULL!", "#DIV/0!", "#VALUE!", "#REF!", "#NAME?", "#NUM!", "#N/A",
    "#GETTING_DATA", "#SPILL!", "#CALC!",
]
LOCALE_RS = os.path.join(HERE, "..", "..", "crates", "zcel_core", "src", "formula", "locale.rs")


def read_microsoft_errors(lang):
    """{English: local} for the error values in microsoft/<lang>.tsv."""
    path = os.path.join(HERE, "microsoft", MICROSOFT[lang] + ".tsv")
    if not os.path.exists(path):
        return {}
    rows = [line.rstrip("\n").split("\t") for line in open(path, encoding="utf-8")]
    return {r[0]: r[1] for r in rows if len(r) == 2 and r[0].startswith("#")}


def errors_in_locale_rs(ident):
    """{English: local} from the `<ident>_ERRORS` table locale.rs keeps by
    hand."""
    text = open(LOCALE_RS, encoding="utf-8").read()
    m = re.search(rf"const {ident}_ERRORS: Errors = &\[(.*?)\];", text, re.S)
    return dict(re.findall(r'\("([^"]+)", "([^"]+)"\)', m.group(1))) if m else {}


def error_rows(lang, ident, po):
    """Rows for disagreements.tsv on error values: where LibreOffice and
    Microsoft spell one differently, or locale.rs has neither's."""
    microsoft = read_microsoft_errors(lang)
    kept = errors_in_locale_rs(ident)
    rows = []
    for error in ERRORS:
        libre = po.get(error, "")
        libre = "" if libre == error else libre
        ms = microsoft.get(error, "")
        taken = kept.get(error, error)
        if ms and taken != ms:
            print(f"{lang}: locale.rs has {error} as {taken}, Microsoft as {ms}", file=sys.stderr)
        if libre and ms and libre != ms:
            rows.append((lang, error, libre, ms, taken, "Microsoft's taken"))
        elif taken not in (libre or error, ms or error):
            rows.append((lang, error, libre, ms, taken, "neither source's, by hand"))
    return rows


def rust_str(s):
    return '"' + s.replace("\\", "\\\\").replace('"', '\\"') + '"'


def main():
    sys.stdout.reconfigure(encoding="utf-8", newline="\n")
    sys.stderr.reconfigure(encoding="utf-8")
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
    record = []
    for n, (lang, ident) in enumerate(LANGUAGES):
        rows = []
        po = read_po(os.path.join(root, lang, "messages.po"))
        po.update(
            read_po(
                os.path.join(root, lang, "scaddins.po"),
                lambda ctxt: ctxt.startswith("ANALYSIS_FUNCNAME_"),
            )
        )
        record += error_rows(lang, ident, po)
        libre = {k: v for k, v in po.items() if k in known}
        for name, local in sorted(libre.items()):
            if not excel_could_name(lang, local):
                rows.append((lang, name, local, "", name, "LibreOffice's is not a name Excel could have"))
        po = {k: v for k, v in libre.items() if excel_could_name(lang, v)}
        microsoft = read_microsoft(lang)
        for name, local in sorted(microsoft.items()):
            if name not in known:
                continue
            # A heading naming the function as another one's heading does,
            # or as LibreOffice names another one that Microsoft gives no
            # name of its own (or this one's LibreOffice name: the two
            # headings swapped), is taken for a slip in the heading.
            def slip(other):
                if other == name or local == name:
                    return False
                if fold(local) == fold(microsoft.get(other)):
                    return True
                theirs = microsoft.get(other)
                return fold(local) == fold(po.get(other)) and (
                    theirs is None or fold(theirs) == fold(po.get(name))
                )

            clash = [other for other in known if slip(other)]
            if clash:
                print(
                    f"{lang}: not taking Microsoft's {name} -> {local}"
                    f" (also {', '.join(sorted(clash))})",
                    file=sys.stderr,
                )
                rows.append(
                    (lang, name, libre.get(name, ""), local, po.get(name, name),
                     f"Microsoft's heading gives the name of {', '.join(sorted(clash))}")
                )
                continue
            if libre.get(name, name) != local:
                why = "Microsoft's taken"
                if libre.get(name, name) == name:
                    why = "LibreOffice keeps the English name"
                if local == name:
                    why = "Microsoft's heading keeps the English name"
                rows.append((lang, name, libre.get(name, ""), local, local, why))
            po[name] = local
        if lang in FORECAST_ETS:
            base, *parts = FORECAST_ETS[lang].split()
            po["FORECAST.ETS"] = base
            for end, part in zip(["CONFINT", "SEASONALITY", "STAT"], parts):
                po[f"FORECAST.ETS.{end}"] = f"{base}.{part}"
        for name, local in OVERRIDES.get(lang, {}).items():
            if po.get(name) != local:
                rows.append((lang, name, libre.get(name, ""), microsoft.get(name, ""), local, "Excel's name, by hand"))
            po[name] = local
        pairs = {}
        for name in functions:
            local = po.get(name)
            if local is None or local == name:
                continue
            if not re.fullmatch(r"[\w.]+", local) or local[0].isdigit():
                print(f"{lang}: skipping {name} -> {local!r} (not a name)", file=sys.stderr)
                rows.append((lang, name, libre.get(name, ""), microsoft.get(name, ""), name, "not a name"))
                continue
            pairs[name] = local
        # Drop names that would make translation ambiguous: two functions
        # with one name, or a name that is another function's English one
        # (in either, case and the Turkish dotted I aside).
        while True:
            seen = {}
            bad = set()
            for name, local in pairs.items():
                key = fold(local)
                if key in seen:
                    bad.update({name, seen[key]})
                seen[key] = name
                if key in known and key != name and pairs.get(key, key) == key:
                    # Another function's English name, which keeps that name here.
                    bad.add(name)
            if not bad:
                break
            for name in sorted(bad):
                print(f"{lang}: dropping {name} -> {pairs[name]} (ambiguous)", file=sys.stderr)
                rows.append(
                    (lang, name, libre.get(name, ""), microsoft.get(name, ""), name,
                     f"{pairs[name]} would be ambiguous, so the English name is kept")
                )
                del pairs[name]
        record += [(row[0], row[1], row[2], row[3], pairs.get(row[1], row[1]), row[5]) for row in rows]
        print(f"/// {lang}: {len(pairs)} of {len(functions)} functions have a localised name.")
        print(f"pub(super) const {ident}: &[(&str, &str)] = &[")
        for name in sorted(pairs):
            print(f"    ({rust_str(name)}, {rust_str(pairs[name])}),")
        print("];")
        if n + 1 < len(LANGUAGES):
            print()
    write_record(record)


def coverage(lang):
    """How much of Microsoft's function reference in `lang` was read, from
    the header microsoft.py wrote in its <lang>.tsv."""
    path = os.path.join(HERE, "microsoft", MICROSOFT[lang] + ".tsv")
    head = open(path, encoding="utf-8").read() if os.path.exists(path) else ""
    if not head:
        return "not checked against Microsoft's reference; LibreOffice's names alone"
    if "--errors" in head:
        return (
            "function names not checked against Microsoft's reference (LibreOffice's,"
            " with OVERRIDES); its error values were read"
        )
    m = re.search(r"Incomplete: (\d+) of (\d+) articles", head)
    if m:
        missing, total = int(m.group(1)), int(m.group(2))
        return (
            f"{total - missing} of {total} of Microsoft's articles read; the names of"
            " the rest are LibreOffice's alone, not checked against Microsoft's reference"
        )
    if lang == "cs":
        return "all of Microsoft's articles read; Czech names are Microsoft's alone"
    return "all of Microsoft's articles read"


def write_record(record):
    """Writes disagreements.tsv: each function whose name the sources
    disagree on in a language, and which name was taken."""
    path = os.path.join(HERE, "disagreements.tsv")
    with open(path, "w", encoding="utf-8", newline="\n") as f:
        f.write("# Where LibreOffice's translation and Microsoft's function reference\n")
        f.write("# disagree on a function's name, or a name was left out, and which name\n")
        f.write("# locale_names.rs has; written by tools/formula_names/generate.py.\n")
        f.write("# An empty column: that source gives no name. Microsoft's is taken over\n")
        f.write("# LibreOffice's, since Excel is the oracle, except where it is a slip.\n")
        f.write("#\n")
        f.write("# How far each language's names were checked against Microsoft's reference:\n")
        for lang, _ in LANGUAGES:
            f.write(f"#   {lang}: {coverage(lang)}\n")
        f.write("language\tfunction\tLibreOffice\tMicrosoft\ttaken\twhy\n")
        for row in sorted(record, key=lambda r: (r[0], r[1], r[5])):
            f.write("\t".join(row) + "\n")


if __name__ == "__main__":
    main()
