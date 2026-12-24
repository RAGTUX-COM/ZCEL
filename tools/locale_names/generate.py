"""Writes crates/zcel_core/src/format/locale_names.rs from what Excel
showed for each language Windows knows (the `names` and `calendar-names` families
of tools/oracle/windows/format-cases/, as make-format-cases.ps1 left
them in crates/zcel_core/src/format/oracle/):

    python3 tools/locale_names/generate.py > crates/zcel_core/src/format/locale_names.rs

The names of months and days and the marks of morning and afternoon are
read off `[$-LCID]mmmm|mmm|mmmmm|dddd|ddd|AM/PM|A/P` over a day of each
month and each day of a week; languages that show alike share one set.
The ids of language names (`[$-de-DE]`) are those Excel kept for them.
The Hijri and Um al-Qura calendars have names of their own in each
language, read off `[$-6LCID]` and `[$-17LCID]` the same way.
"""

import pathlib
import sys

ROOT = pathlib.Path(__file__).resolve().parents[2]
ORACLE = ROOT / "crates" / "zcel_core" / "src" / "format" / "oracle"


def load(family):
    """The codes of a family: (block, code, kept, [(value, text)])."""
    out, block = [], None
    for line in (ORACLE / f"{family}.txt").read_text(encoding="utf-8").split("\n"):
        parts = line.split("\t")
        if line.startswith("=== "):
            block = line[4:]
        elif parts[0] == "N":
            out.append((block, parts[1], parts[2], []))
        elif parts[0] == "R":
            out[-1][3].append((float(parts[1]), parts[2]))
    return out


def weekday(serial):
    return (int(serial) - 1) % 7


def hijri_month(serial):
    """The month of the Hijri calendar a serial falls in, by Excel's rule."""
    days = int(serial) + 466580
    rest = days % 10631
    year = days // 10631 * 30 + 1
    while True:
        length = 355 if (year * 11 + 15) % 30 < 11 else 354
        if rest < length:
            break
        rest -= length
        year += 1
    month = 0
    for k in range(11):
        length = 30 if k % 2 == 0 else 29
        if rest < length:
            break
        rest -= length
        month += 1
    return month


def names_of(rows, month_of):
    """The names a code's rows show, or None when a month or a day of
    the week is missing among them."""
    months, short, letters = [None] * 12, [None] * 12, [None] * 12
    days, days_short, marks = [None] * 7, [None] * 7, [None, None]
    for serial, text in rows:
        fields = text.split("|")
        if len(fields) != 7:
            return None
        m, d = month_of(serial), weekday(serial)
        months[m], short[m], letters[m] = fields[0], fields[1], fields[2]
        days[d], days_short[d] = fields[3], fields[4]
        marks[int(serial % 1 >= 0.5)] = fields[5]
    parts = (tuple(months), tuple(short), tuple(letters), tuple(days), tuple(days_short), tuple(marks))
    if any(name is None for part in parts for name in part):
        return None
    return parts


def gregorian_month(serial):
    # The days asked about are the 1st and later of each month of 2023.
    starts = [44927, 44958, 44986, 45017, 45047, 45078, 45108, 45139, 45170, 45200, 45231, 45261]
    return max(k for k in range(12) if starts[k] <= int(serial))


def quote(text):
    return '"' + text.replace("\\", "\\\\").replace('"', '\\"') + '"'


def array(names):
    return "[" + ", ".join(quote(n) for n in names) + "]"


def emit(parts, indent):
    months, short, letters, days, days_short, marks = parts
    pad = " " * indent
    return (
        f"{pad}Names {{\n"
        f"{pad}    months: {array(months)},\n"
        f"{pad}    months_short: {array(short)},\n"
        f"{pad}    month_letters: {array(letters)},\n"
        f"{pad}    days: {array(days)},\n"
        f"{pad}    days_short: {array(days_short)},\n"
        f"{pad}    am_pm: {array(marks)},\n"
        f"{pad}}}"
    )


def main():
    sets, languages, tags = [], [], []
    for block, code, kept, rows in load("names"):
        tag = code[3 : code.index("]")]
        if block == "names":
            parts = names_of(rows, gregorian_month)
            if parts is None:
                sys.exit(f"names missing for {code}")
            if parts not in sets:
                sets.append(parts)
            languages.append((int(tag, 16), sets.index(parts)))
        elif "-" in tag or tag.isalpha():
            kept_tag = kept[3 : kept.index("]")] if kept.startswith("[$-") else ""
            try:
                lcid = int(kept_tag, 16)
            except ValueError:
                continue
            # Excel made up an id for a name it did not know.
            if lcid > 0xFFFF or tag in ("xx-XX", "x-none"):
                continue
            tags.append((tag.lower(), lcid))
    # The Hijri and the Um al-Qura calendar's names in each language.
    # The marks of morning and afternoon are the language's in every
    # calendar and are left out of these sets.
    hijri_sets, hijri, um_al_qura = [], [], []
    for block, code, kept, rows in load("calendar-names"):
        tag = code[3 : code.index("]")]
        if block != "hijri":
            continue
        parts = names_of(rows, hijri_month)
        if parts is None:
            sys.exit(f"names missing for {code}")
        parts = parts[:5] + (("AM", "PM"),)
        if parts not in hijri_sets:
            hijri_sets.append(parts)
        calendar, lcid = int(tag[:-4], 16), int(tag[-4:], 16)
        (hijri if calendar == 6 else um_al_qura).append((lcid, hijri_sets.index(parts)))
    hijri.sort()
    um_al_qura.sort()
    languages.sort()
    tags = sorted(set(tags))
    out = [
        "//! Month and day names and the marks of morning and afternoon in",
        "//! each language Windows knows, as Excel 365 shows them, and the",
        "//! names of language tags. Written by `tools/locale_names/generate.py`",
        "//! from Excel's answers; do not edit by hand.",
        "",
        "use super::Names;",
        "",
        "/// The names of a language, by its id (`0x407`), or of its",
        "/// language without the country where the id is not known.",
        "pub(super) fn of_language(lcid: u32) -> Option<&'static Names> {",
        "    let find = |lcid: u32| {",
        "        let lcid = u16::try_from(lcid).ok()?;",
        "        let at = LANGUAGES.binary_search_by_key(&lcid, |(id, _)| *id).ok()?;",
        "        SETS.get(usize::from(LANGUAGES[at].1))",
        "    };",
        "    find(lcid).or_else(|| find((lcid & 0x3FF) | 0x400))",
        "}",
        "",
        "/// The id Excel keeps for a language tag's name (`de-DE`), which is",
        "/// compared without regard to case.",
        "pub(super) fn id_of_name(name: &str) -> Option<u32> {",
        "    let name = name.to_ascii_lowercase();",
        "    let at = TAGS.binary_search_by_key(&name.as_str(), |(tag, _)| tag).ok()?;",
        "    Some(u32::from(TAGS[at].1))",
        "}",
        "",
        "/// The names of the Hijri calendar (`[$-6…]`) in a language, by its",
        "/// id; 0 is no language. A language Excel does not know has them in",
        "/// Latin letters, as English has.",
        "pub(super) fn hijri(lcid: u32) -> &'static Names {",
        "    in_calendar(&HIJRI, lcid)",
        "}",
        "",
        "/// The names of the Um al-Qura calendar (`[$-17…]`) in a language.",
        "pub(super) fn um_al_qura(lcid: u32) -> &'static Names {",
        "    in_calendar(&UM_AL_QURA, lcid)",
        "}",
        "",
        "fn in_calendar(languages: &[(u16, u8)], lcid: u32) -> &'static Names {",
        "    let find = |lcid: u32| {",
        "        let lcid = u16::try_from(lcid).ok()?;",
        "        let at = languages.binary_search_by_key(&lcid, |(id, _)| *id).ok()?;",
        "        HIJRI_SETS.get(usize::from(languages[at].1))",
        "    };",
        "    find(lcid)",
        "        .or_else(|| find((lcid & 0x3FF) | 0x400))",
        "        .or_else(|| find(0x409))",
        "        .unwrap_or(&HIJRI_SETS[0])",
        "}",
        "",
        "/// Each language's set of names, by its id, in order.",
        "#[rustfmt::skip]",
        f"static LANGUAGES: [(u16, u16); {len(languages)}] = [",
    ]
    for k in range(0, len(languages), 8):
        row = ", ".join(f"(0x{lcid:04X}, {index})" for lcid, index in languages[k : k + 8])
        out.append(f"    {row},")
    for name, table in (("HIJRI", hijri), ("UM_AL_QURA", um_al_qura)):
        out += ["];", "", f"/// Each language's set of names in the calendar, by its id, in order.",
                "#[rustfmt::skip]", f"static {name}: [(u16, u8); {len(table)}] = ["]
        for k in range(0, len(table), 8):
            row = ", ".join(f"(0x{lcid:04X}, {index})" for lcid, index in table[k : k + 8])
            out.append(f"    {row},")
    out += ["];", "", "/// The sets of names of the Hijri and Um al-Qura calendars.",
            "#[rustfmt::skip]", f"static HIJRI_SETS: [Names; {len(hijri_sets)}] = ["]
    for parts in hijri_sets:
        out.append(emit(parts, 4) + ",")
    out += ["];", "", "/// The names of language tags and their ids, in order.", "#[rustfmt::skip]",
            f"static TAGS: [(&str, u16); {len(tags)}] = ["]
    for k in range(0, len(tags), 5):
        row = ", ".join(f"({quote(tag)}, 0x{lcid:04X})" for tag, lcid in tags[k : k + 5])
        out.append(f"    {row},")
    out += ["];", "", "/// The sets of names, each shared by the languages that show alike.",
            "#[rustfmt::skip]", f"static SETS: [Names; {len(sets)}] = ["]
    for parts in sets:
        out.append(emit(parts, 4) + ",")
    out.append("];")
    sys.stdout.reconfigure(encoding="utf-8", newline="\n")
    print("\n".join(out))


main()
