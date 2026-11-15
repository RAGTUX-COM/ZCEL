"""Writes tools/formula_names/microsoft/<lang>.tsv: the names Microsoft's
function reference gives Excel's functions and error values in a language,
the second source generate.py takes beside LibreOffice's names.

Each function has an article at
https://support.microsoft.com/<lang>/excel/functions/<slug>, whose heading
is the function's name in that language ("SUMMA", "Funktionen SAMMAN",
"HVIS, funktionen"); each error value has one at
https://support.microsoft.com/<lang>/excel/how-to-correct-a-<x>-error,
whose heading quotes the error as that language writes it. The slugs and
English names come from the English alphabetical list of functions.

    python3 tools/formula_names/microsoft.py [--offline] <cache> sv-se da-dk ...

Pages are fetched one at a time, a few seconds apart, and kept in <cache>
so a run can be resumed. Once the site refuses a request (403 or 429) no
more are made: only pages already in <cache> are read, and the file says
how many articles were not. `--offline` reads <cache> alone. Headings
that are not one plain upper-case name (two names, a name with a space,
an English heading where the article was not translated) are left out;
only names that differ from the English one are written.
"""

import html
import os
import re
import sys
import time
import urllib.error
import urllib.request

HERE = os.path.dirname(os.path.abspath(__file__))
EDITING = os.path.join(HERE, "..", "..", "crates", "zcel_core", "src", "formula", "editing.rs")
INDEX = (
    "https://support.microsoft.com/en-us/office/"
    "excel-functions-alphabetical-b3944572-255d-4efb-bb96-c6d90033e188"
)
ERRORS = {
    "#NULL!": "null",
    "#DIV/0!": "div-0",
    "#VALUE!": "value",
    "#REF!": "ref",
    "#NAME?": "name",
    "#NUM!": "num",
    "#N/A": "n-a",
}
DELAY = 3.0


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
    time.sleep(DELAY)
    try:
        req = urllib.request.Request(url, headers={"User-Agent": "zcel-formula-names"})
        text = urllib.request.urlopen(req, timeout=30).read().decode("utf-8", "replace")
    except urllib.error.HTTPError as e:
        if e.code in (403, 429):
            print(f"{url}: HTTP {e.code}, fetching no more", file=sys.stderr)
            OFFLINE = True
            raise Missing(url)
        if e.code != 404:
            raise
        text = ""
    open(path, "w", encoding="utf-8").write(text)
    return text or None


def heading(page):
    m = re.search(r"<h1[^>]*>([^<]*)", page or "")
    return html.unescape(m.group(1)).strip() if m else None


def zcel_functions():
    text = open(EDITING, encoding="utf-8").read()
    body = text.split("const FUNCTION_NAMES: &[&str] = &[", 1)[1].split("];", 1)[0]
    return set(re.findall(r'"([^"]+)"', body))


def name_in(title, english):
    """The function name a heading gives when it differs from `english`:
    the one upper-case word in it, beside the word for "function"."""
    words = [w.strip(",") for w in re.split(r"[\s()\-–]+", title)]
    names = [w for w in words if w and w == w.upper() and any(c.isalpha() for c in w)]
    if len(names) != 1 or not re.fullmatch(r"[^\W\d_][\w.]*", names[0]) or "_" in names[0]:
        return None
    return None if names[0] == english else names[0]


def error_in(title, error):
    """The error value a heading quotes when it differs from `error`."""
    found = {m.upper() for m in re.findall(r"#[^\s\"'“”«»–-]+", title)}
    if len(found) != 1:
        return None
    (local,) = found
    return None if local == error else local


def main():
    global OFFLINE
    sys.stdout.reconfigure(encoding="utf-8")
    args = sys.argv[1:]
    if "--offline" in args:
        args.remove("--offline")
        OFFLINE = True
    cache, langs = args[0], args[1:]
    os.makedirs(cache, exist_ok=True)
    known = zcel_functions()
    slugs = {}
    for slug, name in re.findall(r'<a href="functions/([^"]+)"[^>]*>([^<]*)</a>', fetch(INDEX, cache)):
        names = [n for n in re.split(r"[,\s]+", html.unescape(name)) if n in known]
        if len(names) == 1:
            slugs.setdefault(slug, names[0])
    out_dir = os.path.join(HERE, "microsoft")
    os.makedirs(out_dir, exist_ok=True)
    for lang in langs:
        rows, missing = [], 0
        pages = [
            (english, f"https://support.microsoft.com/{lang}/excel/functions/{slug}", name_in)
            for slug, english in slugs.items()
        ] + [
            (error, f"https://support.microsoft.com/{lang}/excel/how-to-correct-a-{slug}-error", error_in)
            for error, slug in ERRORS.items()
        ]
        for english, url, read in sorted(pages):
            try:
                title = heading(fetch(url, cache))
            except Missing:
                missing += 1
                continue
            local = title and read(title, english)
            if local:
                rows.append((english, local))
        path = os.path.join(out_dir, f"{lang}.tsv")
        with open(path, "w", encoding="utf-8", newline="\n") as f:
            f.write(f"# Names in Microsoft's {lang} Excel function reference that differ from\n")
            f.write("# the English ones, written by tools/formula_names/microsoft.py.\n")
            if missing:
                f.write(f"# Incomplete: {missing} of {len(pages)} articles were not read (the site\n")
                f.write("# refused further requests), so their names are not here.\n")
            for english, local in rows:
                f.write(f"{english}\t{local}\n")
        print(f"{lang}: {len(rows)} names, {missing} articles not read", file=sys.stderr)


if __name__ == "__main__":
    main()
