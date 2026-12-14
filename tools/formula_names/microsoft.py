"""Writes tools/formula_names/microsoft/<lang>.tsv: the names Microsoft's
function reference gives Excel's functions and error values in a language,
the second source generate.py takes beside LibreOffice's names.

Each function has an article at
https://support.microsoft.com/<lang>/excel/functions/<slug>, whose heading
is the function's name in that language ("SUMMA", "Funktionen SAMMAN",
"HVIS, funktionen"). The slugs and English names come from the English
alphabetical list of functions.

Error values come from the table in ERROR.TYPE's article, which lists
#NULL! to #GETTING_DATA as that language writes them, and, for #SPILL!
and #CALC!, from the heading of the article at
https://support.microsoft.com/<lang>/excel/how-to-correct-a-<x>-error
when its text uses the same value. Where ERROR.TYPE's table leaves a
value in English and the article on that error (#N/A and the others have
one too) gives it in the language, the article's is taken: some tables
were only part translated (Czech). They are written as `#N/A<tab>#NV`
rows; generate.py does not read them, and locale.rs has them by hand.

    python3 tools/formula_names/microsoft.py [--offline] [--errors | --arrays] <cache> sv-se da-dk ...

Pages are fetched one at a time, a few seconds apart, and kept in <cache>
so a run can be resumed. When the site refuses a request (403 or 429)
the script waits, a minute and then longer, and asks again; once it has
waited five times in vain no more are made: only pages already in
<cache> are read, and the file says how many articles were not.
`--offline` reads <cache> alone. `--errors` reads only the error value
articles and replaces only the error values in an existing <lang>.tsv,
keeping its function names. `--arrays` writes microsoft/arrays.tsv
instead: the array constants of a few articles in each language beside
the English ones, for the array separators.

Headings that are not one plain upper-case name (two names, a name with
a space, an English heading where the article was not translated) are
left out. A translated heading that gives the English name
("SUM-funktionen") is written as `SUM<tab>SUM`: that language keeps the
English name, and generate.py takes it over a LibreOffice translation.
"""

import html
import os
import re
import sys
import time
import urllib.error
import urllib.request

HERE = os.path.dirname(os.path.abspath(__file__))
CATALOG = os.path.join(HERE, "..", "..", "crates", "zcel_core", "src", "formula", "catalog.rs")
INDEX = (
    "https://support.microsoft.com/en-us/office/"
    "excel-functions-alphabetical-b3944572-255d-4efb-bb96-c6d90033e188"
)
# The articles on correcting each error value, by the value's slug.
ERRORS = {
    "#NULL!": "null",
    "#DIV/0!": "div-0",
    "#VALUE!": "value",
    "#REF!": "ref",
    "#NAME?": "name",
    "#NUM!": "num",
    "#N/A": "n-a",
    "#SPILL!": "spill",
    "#CALC!": "calc",
}
# ERROR.TYPE's numbers for the error values, from 1.
ERROR_TYPE = ["#NULL!", "#DIV/0!", "#VALUE!", "#REF!", "#NAME?", "#NUM!", "#N/A", "#GETTING_DATA"]
ERROR_TYPE_SLUG = "error-type-function"
# Every error value as English writes it: a heading quoting one of these
# beside the local one ("#ODKAZ! #BUSY!") quotes the local one.
ENGLISH_ERRORS = set(ERRORS) | set(ERROR_TYPE) | {
    "#BLOCKED!", "#BUSY!", "#CONNECT!", "#EXTERNAL!", "#FIELD!", "#UNKNOWN!",
}
DELAY = 3.0
# Seconds to wait before asking again after a refusal.
BACKOFF = [60, 120, 300, 600, 900]


class Missing(Exception):
    """A page neither in the cache nor fetched."""


# Set once the site refuses a request, or by --offline.
OFFLINE = False


def fetch(url, cache):
    """The page at `url`, from `cache` if it was fetched before; `None`
    for a page that does not exist."""
    global OFFLINE
    key = re.sub(r"[^\w.-]", "_", url.split("//", 1)[1])
    path = os.path.join(cache, key)
    if os.path.exists(path):
        text = open(path, encoding="utf-8").read()
        return text or None
    if OFFLINE:
        raise Missing(url)
    # The site refuses requests for a while after a burst: wait longer
    # each time, and give up after the last wait.
    for wait in [DELAY, *BACKOFF]:
        time.sleep(wait)
        try:
            req = urllib.request.Request(url, headers={"User-Agent": "zcel-formula-names"})
            text = urllib.request.urlopen(req, timeout=30).read().decode("utf-8", "replace")
            break
        except urllib.error.HTTPError as e:
            if e.code in (403, 429):
                print(f"{url}: HTTP {e.code}", file=sys.stderr)
                continue
            if e.code != 404:
                raise
            text = ""
            break
    else:
        print(f"{url}: still refused, fetching no more", file=sys.stderr)
        OFFLINE = True
        raise Missing(url)
    open(path, "w", encoding="utf-8").write(text)
    return text or None


def heading(page):
    m = re.search(r"<h1[^>]*>([^<]*)", page or "")
    return html.unescape(m.group(1)).strip() if m else None


def text_of(html_text):
    return html.unescape(re.sub(r"<[^>]+>", " ", html_text or ""))


def zcel_functions():
    text = open(CATALOG, encoding="utf-8").read()
    body = text.split("const FUNCTIONS: &[FunctionInfo] = &[", 1)[1].split("\n];", 1)[0]
    return set(re.findall(r'\bf\(\s*"([^"]+)"', body))


def name_in(page, english):
    """The function name an article's heading gives: the one upper-case
    word in it, beside the word for "function". `english` itself only when
    the heading is translated ("SUM-funktionen", not "SUM function"), so
    that the language keeps the English name; `None` when it is not."""
    title = heading(page)
    if not title:
        return None
    words = [w.strip(",") for w in re.split(r"[\s()\-–]+", title)]
    names = [w for w in words if w and w == w.upper() and any(c.isalpha() for c in w)]
    # Turkish names may have `_` in them (BAĞ_DEĞ_SAY for COUNT).
    if len(names) != 1 or not re.fullmatch(r"[^\W\d_][\w.]*", names[0]):
        return None
    if names[0] != english:
        return names[0]
    others = [w.lower() for w in words if w and w != english]
    return english if others and others != ["function"] else None


def error_in(page, error):
    """The error value an article's heading quotes when it differs from
    `error`: one that ends as `error` does and that the article's text
    uses too (some headings are only part translated, "#CALC
    korjaaminen!", "#DIV/0-fel!")."""
    title = heading(page)
    if not title:
        return None
    found = {m.upper() for m in re.findall(r"#[^\s\"'“”«»–-]+", title)} - ENGLISH_ERRORS
    if len(found) != 1:
        return None
    (local,) = found
    ending = lambda s: s[-1] if s[-1] in "!?" else ""
    if ending(local) != ending(error):
        return None
    words = {w.upper() for w in re.findall(r"#[^\s\"'“”«»–-]+", text_of(page))}
    return local if local in words else None


def error_table(page):
    """{English: local} from the table in ERROR.TYPE's article, which
    lists the error values beside their numbers."""
    out = {}
    for row in re.findall(r"<tr[^>]*>(.*?)</tr>", page or "", re.S):
        cells = [text_of(c).strip() for c in re.findall(r"<td[^>]*>(.*?)</td>", row, re.S)]
        if len(cells) != 2 or not cells[0].startswith("#") or not cells[1].isdigit():
            continue
        n, local = int(cells[1]), cells[0].upper()
        if 1 <= n <= len(ERROR_TYPE) and " " not in local and local != ERROR_TYPE[n - 1]:
            out[ERROR_TYPE[n - 1]] = local
    return out


def errors_of(lang, cache):
    """The error values that differ from the English ones, and how many
    of their articles were not read."""
    base = f"https://support.microsoft.com/{lang}/excel"
    missing = 0
    try:
        table = error_table(fetch(f"{base}/functions/{ERROR_TYPE_SLUG}", cache))
    except Missing:
        table, missing = {}, 1
    out = dict(table)
    for error, slug in sorted(ERRORS.items()):
        if error in table:
            continue
        try:
            local = error_in(fetch(f"{base}/how-to-correct-a-{slug}-error", cache), error)
        except Missing:
            missing += 1
            continue
        if local:
            out[error] = local
    return out, missing


def main():
    global OFFLINE
    sys.stdout.reconfigure(encoding="utf-8")
    args = sys.argv[1:]
    if "--offline" in args:
        args.remove("--offline")
        OFFLINE = True
    errors_only = "--errors" in args
    if errors_only:
        args.remove("--errors")
    arrays_only = "--arrays" in args
    if arrays_only:
        args.remove("--arrays")
    cache, langs = args[0], args[1:]
    os.makedirs(cache, exist_ok=True)
    if arrays_only:
        write_arrays(cache, langs)
        return
    known = zcel_functions()
    slugs = {}
    index = "" if errors_only else fetch(INDEX, cache)
    for slug, name in re.findall(r'<a href="functions/([^"]+)"[^>]*>([^<]*)</a>', index):
        names = [n for n in re.split(r"[,\s]+", html.unescape(name)) if n in known]
        if len(names) == 1:
            slugs.setdefault(slug, names[0])
    out_dir = os.path.join(HERE, "microsoft")
    os.makedirs(out_dir, exist_ok=True)
    for lang in langs:
        path = os.path.join(out_dir, f"{lang}.tsv")
        errors, missing = errors_of(lang, cache)
        if errors_only:
            keep_errors_of(path, errors, missing)
            print(f"{lang}: {len(errors)} error values, {missing} articles not read", file=sys.stderr)
            continue
        rows = []
        for slug, english in sorted(slugs.items(), key=lambda s: s[1]):
            try:
                local = name_in(fetch(f"https://support.microsoft.com/{lang}/excel/functions/{slug}", cache), english)
            except Missing:
                missing += 1
                continue
            if local:
                rows.append((english, local))
        total = len(slugs) + 1 + len(ERRORS)
        with open(path, "w", encoding="utf-8", newline="\n") as f:
            f.write(f"# Names in Microsoft's {lang} Excel function reference, where they differ\n")
            f.write("# from the English ones or a translated heading keeps the English one,\n")
            f.write("# written by tools/formula_names/microsoft.py.\n")
            if missing:
                f.write(f"# Incomplete: {missing} of {total} articles were not read (the site\n")
                f.write("# refused further requests), so their names are not here.\n")
            for english, local in sorted(errors.items()) + rows:
                f.write(f"{english}\t{local}\n")
        print(f"{lang}: {len(rows)} names, {len(errors)} error values, {missing} articles not read", file=sys.stderr)


# Articles whose examples have array constants of more than one item: the
# one on array constants, and functions whose examples take one.
ARRAY_ARTICLES = [
    "use-array-constants-in-array-formulas",
    "functions/fvschedule-function",
    "functions/columns-function",
    "functions/hlookup-function",
    "functions/lookup-function",
    "functions/mdeterm-function",
    "functions/minverse-function",
    "functions/mmult-function",
]


def array_constants(page):
    """The array constants in an article's text, in order: braces around
    numbers, text, booleans or error values."""
    text = re.sub(r"<(style|script)[^>]*>.*?</\1>", "", page or "", flags=re.S)
    text = html.unescape(re.sub(r"<[^>]+>", "", text))
    return [
        m
        for m in re.findall(r"\{[^{}\n=]{3,80}\}", text)
        if re.search(r"[\d\"]", m) and re.search(r"[,;.\\:]", m)
    ]


def write_arrays(cache, langs):
    """Writes microsoft/arrays.tsv: the array constants of ARRAY_ARTICLES
    in each language beside the English ones, where the article has as
    many as the English one, which shows the separators that language's
    examples use. Excel's own are a matter of judgement from these
    (locale.rs says which were taken)."""
    rows = []
    for article in ARRAY_ARTICLES:
        try:
            english = array_constants(fetch(f"https://support.microsoft.com/en-us/excel/{article}", cache))
        except Missing:
            continue
        for lang in langs:
            try:
                local = array_constants(fetch(f"https://support.microsoft.com/{lang}/excel/{article}", cache))
            except Missing:
                print(f"{lang}: {article} not read", file=sys.stderr)
                continue
            if len(local) != len(english):
                print(f"{lang}: {article} has {len(local)} arrays, English {len(english)}", file=sys.stderr)
                continue
            for en, lo in zip(english, local):
                if re.search(r"[,;]", en):
                    rows.append((lang, article.split("/")[-1], en, lo))
    path = os.path.join(HERE, "microsoft", "arrays.tsv")
    with open(path, "w", encoding="utf-8", newline="\n") as f:
        f.write("# Array constants in Microsoft's articles, in English and in each language,\n")
        f.write("# written by tools/formula_names/microsoft.py --arrays.\n")
        f.write("language\tarticle\tEnglish\tlocal\n")
        for row in sorted(set(rows), key=lambda r: (r[0], r[1], r[2])):
            f.write("\t".join(row) + "\n")


def keep_errors_of(path, errors, missing):
    """Rewrites the error values in `path` as `errors`, keeping the rest;
    with articles missing, an error value not read keeps its old row."""
    lines = open(path, encoding="utf-8").read().splitlines() if os.path.exists(path) else []
    old = dict(line.split("\t", 1) for line in lines if line.startswith("#") and "\t" in line)
    new = {**old, **errors} if missing else dict(errors)
    head = [line for line in lines if not line.startswith("#") or "\t" not in line]
    comments = [line for line in head if line.startswith("#")] or [
        f"# Error values in Microsoft's {os.path.basename(path)[:-4]} Excel reference that differ from",
        "# the English ones, written by tools/formula_names/microsoft.py --errors;",
        "# its function articles were not read.",
    ]
    names = [line for line in head if not line.startswith("#")]
    with open(path, "w", encoding="utf-8", newline="\n") as f:
        for line in comments + [f"{e}\t{l}" for e, l in sorted(new.items())] + names:
            f.write(line + "\n")


if __name__ == "__main__":
    main()
