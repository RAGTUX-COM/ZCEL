"""Writes the number format cases Excel is asked about.

    python tools/oracle/windows/make-format-corpus.py

The cases go to tools/oracle/windows/format-cases/<family>.txt, which
make-format-cases.ps1 has Excel show. They are grids: values under format
codes that differ in one tag at a time, so that what a tag does is read
off the results. `lcids.tsv` beside them lists the language ids Windows
knows with their names (from .NET's cultures); the `names` family asks
for the month and day names of each, and `calendar-names` for those of
the calendars that have their own.
"""

import pathlib

HERE = pathlib.Path(__file__).parent / "format-cases"

NUMBERS = """0 1 2 3 4 5 6 7 8 9 10 11 12 15 19 20 21 30 99 100 101 110 111 120
200 999 1000 1001 1010 1011 1100 1101 1110 2000 2003 2030 2300 2345 9999 10000
10001 10010 10100 11000 20030 100000 100001 101000 110000 200300 1000000
1000100 1001000 1010000 2003000 10000000 10000100 100000000 100001000
100010001 1000000000 1000000001 1234567890 10000000000 100000000000
1000000000000 1000000000001 1002003004005 10000000000000 123456789012345
999999999999999 1e15 1e16 1.2345e20 1e22 1e30 1e100 1.5e300 0.5 1.5 0.1 0.01
0.001 1e-5 1.234e-10 123.456 1234.5678 123456789.12345679 0.1234567890123456
99999999999.5 -1 -12 -1234.5 -0.5 -1e16 1e200 1e240 1e250 1e251 1e252 1e253
1e254 1e255 1e256 1e260 1e-20 1e-100 1e-300""".split()

# Fewer of them, for the codes whose digits are written one by one.
SOME = """0 1 9 10 12 100 1001 2345 100000 100010001 1234567890 123456789012345
1e16 1.2345e20 1e-5 0.5 1.5 0.001 123.456 1234.5678 99999999999.5 -1 -1234.5
-0.5""".split()

FEW = "0 2345 1.5".split()

# Days around the starts of the Japanese eras, the first days Excel
# knows, the day that never was, the last day, and times of day.
DATES = """0 1 2 31 32 59 60 61 366 367 4593 4594 4595 4596 9855 9856 9857
32515 32516 32517 36526 43585 43586 43587 43831 44926.999 45000.5625
45291.75 45292.000011574 45350.5 45658.25 46023.041666667 54789.999988426
73050 109575 401769 2958465 0.25 0.75""".split()

# A day of each month of 2023, every day of a week among them, mornings
# and afternoons.
NAME_DATES = [44927 + 31 * k + (k % 7) + (0.25 if k % 2 else 0.75) for k in range(12)] + [
    45000 + k + 0.5 for k in range(7)
]

CJK = ["411", "804", "404", "412"]


def block(out, name, values):
    out.append(f"=== {name}")
    out.append("V\t" + "\t".join(str(v) for v in values))


def write(family, comment, out):
    text = "".join(f"# {line}\n" for line in comment) + "\n".join(out) + "\n"
    (HERE / f"{family}.txt").write_text(text, encoding="utf-8", newline="\n")
    print(family, sum(1 for line in out if line.startswith("N\t")), "codes")


def dbnum():
    out = []
    block(out, "numbers", NUMBERS)
    bodies = [
        "0", "0.00", "#,##0", "#,##0.00", "0%", "0.0E+00", "##0.0E+0",
        "# ?/?", "# ??/100", "000000", '"x1"0"y2"', "0.0#;[Red]-0.0#",
        'General"個"', '"第"General', "@", "000-0000", "0.0,",
    ]
    for n in "123":
        for lang in CJK:
            out.append(f"N\t[DBNum{n}][$-{lang}]General")
    for code in [
        "[DBNum1]General", "[DBNum2]0", "[DBNum3]0.0", "[DBNum4]General",
        "[DBNum4][$-412]General", "[DBNum4][$-412]0", "[DBNum4][$-411]0",
        "[DBNum5][$-411]0", "[DBNum0][$-411]0", "[dbnum1][$-411]General",
        "[$-411][DBNum1]General", "[$-411][DBNum2]0.0", "[DBNum1][DBNum2][$-411]0",
        "[DBNum1][$-411]0;[DBNum2][$-411]0", "[DBNum1][$-411]0;0;[DBNum3][$-411]0",
        "[DBNum1][$-411]General;General", "[Red][DBNum1][$-411]General",
        "[Red][>100][DBNum1][$-411]0;[DBNum2][$-411]General",
        "[DBNum1][$-2000411]0", "[DBNum1][$-2000411]General", "[DBNum2][$-1E000000]General",
        "[DBNum1][$-1000411]General", "[DBNum1][$-D000411]General", "[DBNum1][$-ja-JP]General",
        "[DBNum1][$-zh-CN]0", "[DBNum1][$¥-411]General", '[DBNum1][$-411]"1"General',
    ]:
        out.append(f"N\t{code}")
    block(out, "digit by digit", SOME)
    for n in "123":
        for lang in CJK:
            for body in bodies:
                out.append(f"N\t[DBNum{n}][$-{lang}]{body}")
    block(out, "languages", FEW)
    for line in (HERE / "lcids.tsv").read_text(encoding="utf-8").splitlines():
        lcid = line.split("\t")[0]
        for n in "123":
            out.append(f"N\t[DBNum{n}][$-{lcid}]General")
        out.append(f"N\t[DBNum1][$-{lcid}]0")
    block(out, "dates", DATES[::2])
    bodies = [
        'yyyy"年"m"月"d"日"', "yy/mm/dd", "h:mm:ss", "hh:mm:ss AM/PM", "[h]:mm:ss",
        "[mm]:ss", "[ss]", "mm:ss.00", "mmm mmmm ddd dddd mmmmm", 'ggge"年"', "g gg ee e",
        "bbbb bb", "m/d/yyyy h:mm", 'yyyy-mm-dd"T"hh', "d", "dd", "m", "mm", "yy", "s",
    ]
    for n in "123":
        for lang in CJK:
            for body in bodies:
                out.append(f"N\t[DBNum{n}][$-{lang}]{body}")
    out.append('N\t[DBNum1]yyyy"年"m"月"d"日"')
    out.append("N\t[DBNum4][$-412]yyyy/m/d")
    out.append("N\t[DBNum1][$-30411]yyyy/m/d")
    out.append("N\t[DBNum1][$-70411]yyyy/m/d")
    write("dbnum", [
        "[DBNum1] to [DBNum4] with the East Asian languages, over numbers",
        "and dates, then with every language Windows knows.",
    ], out)


def numerals():
    out = []
    block(out, "numbers", ["0", "1234567890", "-1234.5", "0.5", "1e16", "1.25e-7"])
    kinds = list(range(0, 0x31)) + [0x7F, 0x80, 0xFF]
    for kind in kinds:
        for body in ["0.0", "#,##0.00", "General", "0.0E+00", "# ?/?", '"a1"0', "0%"]:
            out.append(f"N\t[$-{kind << 24:X}]{body}" if kind else f"N\t[$-0]{body}")
        for body in ["General", "0.0"]:
            out.append(f"N\t[$-{(kind << 24) + 0x409:X}]{body}")
    for code in ["[$€-2000000]0.0", "[$-2000401]0.0", "[$-401]0.0", "[$-D00041E]0.0", "[$-D07041E]0.0",
                 "[$-1B000411]General", "[$-2000000]0;[$-D000000]0", "[$-2000000][Red]0"]:
        out.append(f"N\t{code}")
    block(out, "dates", ["1", "60", "45000.5625", "45292.000011574", "2958465"])
    for kind in kinds:
        for body in ["m/d/yyyy h:mm:ss AM/PM", "mmmm d, yyyy ddd", "[h]:mm:ss.0", "yy mmm"]:
            out.append(f"N\t[$-{kind << 24:X}]{body}" if kind else f"N\t[$-0]{body}")
    for code in ["[$-D07041E]d mmmm yyyy", "[$-2060401]d mmmm yyyy", "[$-2000401]d/m/yyyy",
                 "[$-1B030411]ggge.m.d", "[$-D000000]bbbb", "[$-3000429]yyyy/mm/dd"]:
        out.append(f"N\t{code}")
    write("numerals", [
        "The kind of digits a language tag asks for in its highest byte,",
        "[$-NNCCLLLL], over numbers and dates.",
    ], out)


def calendars():
    out = []
    block(out, "dates", DATES)
    parts = "yyyy|yy|m|mm|d|dd|e|ee|g|gg|ggg|bb|bbbb"
    names = "mmm|mmmm|mmmmm|ddd|dddd|AM/PM|A/P|h"
    langs = ["0", "409", "411", "41E", "401", "412", "404", "804", "407", "40D", "429"]
    for code in [parts, names, "g", "gg", "ggg", "gggg", "e", "ee", "eee", "eeee", "b", "bb",
                 "bbb", "bbbb", "aaa", "aaaa", "r", "rr", "ge", "yyyy e", "B1yyyy-mm-dd",
                 "B2yyyy-mm-dd", "B1" + parts, "B2" + parts, "B1" + names, "B2" + names,
                 "b2yyyy", "B3yyyy", "yyyy B2", "[$-409]B2" + parts, "[$-401]B2" + parts,
                 "[$-411]B2" + parts, "[$-401]B2" + names, "B2[$-401]" + parts,
                 "B2[$-2000000]" + parts, "[$-2000000]B2" + parts, "[$-0]B2yyyy", "[$-0]bbbb",
                 "[$-2000000]bbbb", "[$-10000]bbbb", "[$-D000000]B2yyyy-mm-dd"]:
        out.append(f"N\t{code}")
    block(out, "calendars", DATES[1::2])
    for cal in range(0, 0x19):
        for lang in langs:
            if cal == 0 and lang == "0":
                continue
            tag = f"{(cal << 16) + int(lang, 16):X}"
            out.append(f"N\t[$-{tag}]{parts}")
            out.append(f"N\t[$-{tag}]{names}")
    for lang in ["409", "411"]:
        for cal in [0x19, 0x1A, 0x20, 0x7F, 0xFF]:
            out.append(f"N\t[$-{(cal << 16) + int(lang, 16):X}]{parts}")
    write("calendars", [
        "Eras, years of other calendars and the calendar a language tag asks",
        "for in its third byte, [$-NNCCLLLL], with a few languages each.",
    ], out)


def hijri():
    out = []
    days = [1 + 7411 * k for k in range(400)] + list(range(44880, 45280)) + list(range(1, 130))
    days += list(range(109000, 109200))
    block(out, "days", [d for d in days if d <= 2958465])
    for code in ["B2yyyy-mm-dd", "[$-60409]yyyy-mm-dd", "[$-170409]yyyy-mm-dd", "[$-60401]e-m-d"]:
        out.append(f"N\t{code}")
    block(out, "names", [45000 + 29.5 * k for k in range(13)] + [45400 + k + 0.25 for k in range(7)])
    names = "mmmm|mmm|mmmmm|dddd|ddd|AM/PM|A/P"
    for tag in ["60409", "60401", "60000", "60411", "170409", "170401", "70409", "40409", "30411",
                "60429", "60420", "60463", "60480", "60859", "60492", "60465", "6040D", "6041F",
                "60421", "6043E", "170429", "60801", "60C01"]:
        out.append(f"N\t[$-{tag}]{names}")
    out.append(f"N\tB2{names}")
    out.append(f"N\tB2[$-409]{names}")
    out.append(f"N\tB2[$-401]{names}")
    block(out, "other calendars", [1 + 9973 * k for k in range(290)] + list(range(45250, 45320)))
    for code in ["[$-30409]yyyy-mm-dd", "[$-50409]yyyy-mm-dd", "[$-70409]yyyy-mm-dd",
                 "[$-411]ggge-m-d", "bbbb-mm-dd"]:
        out.append(f"N\t{code}")
    write("hijri", [
        "The Hijri calendar day by day, and the years of the Japanese, Korean",
        "and Thai calendars over the whole range of dates.",
    ], out)


def names():
    out = []
    block(out, "names", NAME_DATES)
    body = "mmmm|mmm|mmmmm|dddd|ddd|AM/PM|A/P"
    lines = (HERE / "lcids.tsv").read_text(encoding="utf-8").splitlines()
    for line in lines:
        out.append(f"N\t[$-{line.split(chr(9))[0]}]{body}")
    block(out, "tags by name", [45000.5625])
    for line in lines:
        out.append(f"N\t[$-{line.split(chr(9))[1]}]mmmm")
    for tag in ["3409", "9999", "FFFF", "7F", "10409", "x-none", "en-us", "EN", "xx-XX"]:
        out.append(f"N\t[$-{tag}]mmmm")
    write("names", [
        "Month and day names and the morning and afternoon marks of every",
        "language Windows knows, and the ids Excel keeps for their names.",
    ], out)


def calendar_names():
    out = []
    lcids = [line.split(chr(9))[0] for line in (HERE / "lcids.tsv").read_text(encoding="utf-8").splitlines()]
    body = "mmmm|mmm|mmmmm|dddd|ddd|AM/PM|A/P"
    # A day of each month of the Hijri year 1444 to 1445, each day of
    # the week among them, mornings and afternoons in turn.
    days = []
    for k in range(12):
        day = int(45000 + 29.5 * k)
        day -= (day - 1 - k) % 7
        days.append(day + (0.25 if k % 2 == 0 else 0.75))
    block(out, "hijri", days)
    for calendar in ["6", "17"]:
        for lcid in ["0"] + lcids:
            out.append(f"N\t[$-{calendar}{int(lcid, 16):04X}]{body}")
    block(out, "others", [45000.5625, 45206.25])
    for calendar in ["3", "4", "5", "7"]:
        for lcid in lcids:
            out.append(f"N\t[$-{calendar}{int(lcid, 16):04X}]{body}")
    write("calendar-names", [
        "The month and day names of the calendars that have their own, in",
        "every language Windows knows.",
    ], out)


dbnum()
calendar_names()
numerals()
calendars()
hijri()
names()
