"""Takes out of workbooks what an office program stamps about the person
running it and their computer, and changes nothing else:

- the creator, the last editor, the company and the manager, who refreshed
  a pivot table, the authors of comments and the Microsoft account ids of
  threaded comments' people;
- the folder a file was saved in, and every other path under a user's
  folder;
- the printer's name in printer settings, and all of LibreOffice's.

    python tools/oracle/windows/scrub.py                # every workbook in the repository
    python tools/oracle/windows/scrub.py file.xlsx ...

The names to look for in all other text are read when it runs, from the
account and from Office's settings; --name adds one. A package keeps its
parts in their order, compressed as they were. In a binary part a name or
path gives way to as many letters, so that no length in it changes. A
workbook encrypted with a password cannot be looked into: it is named, and
has to be made again from a clean one.

crates/zcel_io/tests/fixtures_are_clean.rs fails on what this misses.
"""

import argparse
import io
import os
import re
import struct
import sys
import zipfile
import zlib

WORKBOOKS = (".xlsx", ".xlsm", ".xltx", ".xltm", ".xlam", ".xlsb", ".xls", ".xlt", ".ods")
PLACE = "Excel User"
# Names that are nobody's; the test allows the same.
NOBODY = {"", PLACE, "zcel", "openpyxl"}
PRINTER = "Printer"

parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
parser.add_argument("--name", action="append", default=[], help="a further name to take out")
parser.add_argument("files", nargs="*")
args = parser.parse_args()


def own_names():
    """The account's names on this computer, the longest first."""
    names = {*args.name, os.environ.get("USERNAME", ""), os.environ.get("USER", "")}
    try:
        import winreg

        key = r"Software\Microsoft\Office\Common\UserInfo"
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, key) as info:
            name = winreg.QueryValueEx(info, "UserName")[0]
            # One word may be anybody's text; where files name people it
            # goes whatever it is.
            if " " in name:
                names.add(name)
    except (ImportError, OSError):
        pass
    return sorted((n for n in names if len(n) > 2 and n not in NOBODY), key=len, reverse=True)


NAMES = own_names()
# A user's folder, and the one-word form some programs make of its path.
FOLDER = r"(?:[A-Za-z]:)?(?:[\\/]Users[\\/]|/home/)[^\\/\"'<>|\0]+(?=[\\/])"
DASHED = r"-Users-[^-\\/\"'<>|\0]+(?=-)"
HOME = re.compile(rf"{FOLDER}|{DASHED}", re.I)


def person(name):
    return name if name in NOBODY or name.startswith("tc={") else PLACE


def scrub_text(text, part):
    def element(tag, make):
        nonlocal text
        text = re.sub(rf"(<{tag}(?: [^>]*)?>)([^<]*)(?=</{tag}>)", lambda m: m[1] + make(m[2]), text)

    def attribute(name, make):
        nonlocal text
        text = re.sub(rf'( {name}=")([^"]*)(?=")', lambda m: m[1] + make(m[2]), text)

    if part.startswith("docProps/"):
        for tag in ("dc:creator", "cp:lastModifiedBy"):
            element(tag, person)
        for tag in ("Company", "Manager"):
            element(tag, lambda _: "")
    if part == "meta.xml":
        for tag in ("dc:creator", "meta:initial-creator", "meta:printed-by"):
            element(tag, person)
    if part in ("content.xml", "styles.xml"):
        # The authors of notes and of tracked changes.
        element("dc:creator", person)
    if part == "settings.xml":
        text = re.sub(
            r'(<config:config-item config:name="Printer(?:Name|Setup)"[^>/]*>)[^<]*', r"\1", text
        )
    if "comments" in part.lower():
        element("author", person)
    if "/pivotCache/" in part:
        attribute("refreshedBy", person)
    if "/revisions/" in part:
        attribute("userName", person)
    if "/persons/" in part:
        attribute("displayName", person)
        attribute("userId", lambda _: "excel.user")
        attribute("providerId", lambda _: "None")
    text = re.sub(r'(<x15ac:absPath url=")[^"]*', lambda m: m[1] + "C:\\oracle\\", text)
    if part.endswith(".rels"):
        # A linked file keeps its name, and how far up its path goes.
        def target(m):
            if not HOME.search(m[2]):
                return m[0]
            up = re.match(r"(?:file:///)?(?:[A-Za-z]:)?(?:\.\.[\\/])*[\\/]?", m[2])[0]
            slash = "\\" if "\\" in m[2] else "/"
            return m[1] + up + "oracle" + slash + re.split(r"[\\/]", m[2])[-1]

        text = re.sub(r'( Target=")([^"]*)', target, text)
    text = HOME.sub(lambda m: "C:\\oracle" if "\\" in m[0] else "/oracle", text)
    for name in NAMES:
        text = re.sub(rf"\b{re.escape(name)}\b", PLACE, text, flags=re.I)
    return text


def scrub_binary(data):
    """Names and paths in ASCII and UTF-16 become as many letters x."""
    if not data:
        return data
    for encoding, patterns in (
        ("latin-1", [HOME.pattern]),
        # As text at both alignments, where each character is two bytes.
        ("utf-16-le", [HOME.pattern]),
    ):
        patterns = patterns + [rf"(?<!\w){re.escape(name)}(?!\w)" for name in NAMES]
        for start in range(1 if encoding == "latin-1" else 2):
            size = 1 if encoding == "latin-1" else 2
            end = start + (len(data) - start) // size * size
            if size == 1:
                text = data.decode("latin-1")
            else:
                units = struct.unpack(f"<{(end - start) // 2}H", data[start:end])
                text = "".join(map(chr, units))
            changed = text
            for pattern in patterns:
                changed = re.sub(pattern, lambda m: "x" * len(m[0]), changed, flags=re.I)
            if changed == text:
                continue
            if size == 1:
                data = changed.encode("latin-1")
            else:
                units = struct.pack(f"<{len(changed)}H", *map(ord, changed))
                data = data[:start] + units + data[end:]
    return data


def scrub_printer(data):
    """A Windows printer's settings begin with its name, 32 characters."""
    if len(data) < 220 or data[1] != 0:
        return data
    return PRINTER.encode("utf-16-le").ljust(64, b"\0") + data[64:]


def scrub_xls(data):
    """The two places an .xls names people in, and then all the rest."""
    data = bytearray(data)
    # The WRITEACCESS record: who had the workbook open, padded by spaces.
    for m in re.finditer(rb"\x5c\x00\x70\x00(..)[\x00\x01]", bytes(data), re.S):
        size = struct.unpack("<H", m[1])[0]
        if size <= 109:
            data[m.start() + 4 : m.start() + 116] = struct.pack("<HB", len(PLACE), 0) + (
                PLACE.encode().ljust(109)
            )
    # The same of Excel 5.0/95, whose length is one byte and has no byte
    # after it for the letters' width: the first of them is there.
    for m in re.finditer(rb"\x5c\x00\x70\x00([\x00-\x6f])[\x20-\xff]", bytes(data), re.S):
        name = bytes(data[m.start() + 5 : m.start() + 5 + m[1][0]])
        if name.strip() and name.strip().decode("latin-1") not in NOBODY:
            data[m.start() + 4 : m.start() + 116] = bytes([len(PLACE)]) + PLACE.encode().ljust(111)
    # The summary's author (4) and last author (8).
    summary = bytes.fromhex("e0859ff2f94f6810ab9108002b27b3d9")
    for m in re.finditer(re.escape(summary), bytes(data)):
        section = m.start() - 28 + struct.unpack_from("<I", data, m.end())[0]
        count = struct.unpack_from("<I", data, section + 4)[0]
        for i in range(min(count, 64)):
            kind, offset = struct.unpack_from("<II", data, section + 8 + 8 * i)
            if kind not in (4, 8):
                continue
            at = section + offset
            tag, size = struct.unpack_from("<II", data, at)
            name = bytes(data[at + 8 : at + 8 + size]).rstrip(b"\0").decode("latin-1")
            if tag == 0x1E and name not in NOBODY:
                clean = PLACE.encode()[: size - 1].ljust(size, b"\0")
                data[at + 8 : at + 8 + size] = clean
    return scrub_binary(bytes(data))


def scrub_package(data):
    """The package with the parts that change written anew. All else is
    copied byte for byte: the other parts as they are compressed, and the
    list of parts at the end but for where each is and how large."""
    with zipfile.ZipFile(io.BytesIO(data)) as src:
        infos = src.infolist()
        new = {}
        for info in infos:
            was = src.read(info)
            now = scrub_part(was, info.filename)
            if now != was:
                new[info.header_offset] = now
        end = src.start_dir
    if not new:
        return data
    starts = sorted(info.header_offset for info in infos)
    out = bytearray(data[: starts[0]])
    moved = {}
    for start, stop in zip(starts, starts[1:] + [end]):
        at = len(out)
        if start not in new:
            moved[start] = (at, None)
            out += data[start:stop]
            continue
        now = new[start]
        flags, method = struct.unpack_from("<HH", data, start + 6)
        body = now
        if method == zipfile.ZIP_DEFLATED:
            pack = zlib.compressobj(6, zlib.DEFLATED, -15)
            body = pack.compress(now) + pack.flush()
        elif method != zipfile.ZIP_STORED:
            raise SystemExit(f"compression method {method} is not known here")
        sizes = struct.pack("<III", zlib.crc32(now), len(body), len(now))
        # The sizes stand before the part, not after it (bit 3).
        flags = struct.pack("<H", flags & ~8)
        moved[start] = (at, (flags, sizes))
        name, extra = struct.unpack_from("<HH", data, start + 26)
        header = bytearray(data[start : start + 30 + name + extra])
        header[6:8] = flags
        header[14:26] = sizes
        out += header + body
    tail = bytearray(data[end:])
    at = 0
    while tail[at : at + 4] == b"PK\1\2":
        start = struct.unpack_from("<I", tail, at + 42)[0]
        place, change = moved[start]
        if change:
            tail[at + 8 : at + 10], tail[at + 16 : at + 28] = change
        struct.pack_into("<I", tail, at + 42, place)
        at += 46 + sum(struct.unpack_from("<HHH", tail, at + 28))
    if tail[at : at + 4] != b"PK\5\6":
        raise SystemExit("a kind of zip file not known here")
    struct.pack_into("<I", tail, at + 16, len(out))
    return bytes(out + tail)


def scrub_part(data, part):
    if data[:4] == b"PK\3\4":
        return scrub_package(data)
    if part.endswith((".xml", ".rels", ".vml")):
        wide = data[:2] in (b"\xff\xfe", b"\xfe\xff")
        text = data.decode("utf-16" if wide else "utf-8")
        clean = scrub_text(text, part)
        if clean == text:
            return data
        return clean.encode("utf-16" if wide else "utf-8")
    if "printerSettings" in part:
        data = scrub_printer(data)
    if part.endswith((".png", ".jpg", ".jpeg", ".gif")):
        return data
    return scrub_binary(data)


def workbooks():
    root = os.path.join(os.path.dirname(__file__), "..", "..", "..")
    for folder, inside, files in os.walk(os.path.normpath(root)):
        inside[:] = [d for d in inside if d not in ("target", "_local", ".git")]
        yield from (os.path.join(folder, f) for f in files if f.lower().endswith(WORKBOOKS))


failed = False
for path in args.files or workbooks():
    with open(path, "rb") as file:
        data = file.read()
    if data[:4] == b"PK\3\4":
        clean = scrub_package(data)
    elif "EncryptedPackage".encode("utf-16-le") in data:
        print("encrypted, not looked into:", path)
        failed = failed or bool(args.files)
        continue
    else:
        clean = scrub_xls(data)
    if clean != data:
        with open(path + ".tmp", "wb") as file:
            file.write(clean)
        os.replace(path + ".tmp", path)
        print("scrubbed", path)
sys.exit(failed)
