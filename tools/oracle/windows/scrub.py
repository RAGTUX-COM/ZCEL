"""Replaces what Excel stamps about the person running it in each .xlsx
given: the account's display name, its Microsoft account id, and the
folder the file was saved in. Everything else is left byte for byte.

    python tools/oracle/windows/scrub.py --name "Their Name" --user-id abc123 *.xlsx
"""

import argparse
import os
import re
import zipfile

parser = argparse.ArgumentParser()
parser.add_argument("--name", required=True, help="display name Excel stamped")
parser.add_argument("--user-id", help="Microsoft account id in persons/person.xml")
parser.add_argument("files", nargs="+")
args = parser.parse_args()


def scrub(text: str) -> str:
    text = text.replace(args.name, "Excel User")
    if args.user_id:
        text = text.replace(f'userId="{args.user_id}"', 'userId="excel.user"')
    text = re.sub(r'providerId="(?:Windows Live|AD|PeoplePicker)"', 'providerId="None"', text)
    return re.sub(
        r'<x15ac:absPath url="[^"]*"', lambda _: '<x15ac:absPath url="C:\\oracle\\"', text
    )


for path in args.files:
    tmp = path + ".tmp"
    with zipfile.ZipFile(path) as src, zipfile.ZipFile(tmp, "w", zipfile.ZIP_DEFLATED) as dst:
        for info in src.infolist():
            data = src.read(info.filename)
            if info.filename.endswith((".xml", ".rels", ".vml")):
                data = scrub(data.decode("utf-8")).encode("utf-8")
            dst.writestr(info, data)
    os.replace(tmp, path)
    print("scrubbed", path)
