# Security

zcel opens files from anywhere, so a workbook that makes it crash, hang,
use memory without bound, or run or fetch anything when opened is a
security problem, as is anything that lets a file reach outside itself.
So is anything that puts the password of an encrypted workbook, or what
such a workbook holds, on disk where it can be read without the password,
apart from the CSV, TSV and PDF files zcel warns about.

## Reporting a problem

Please report it privately, through GitHub's private vulnerability
reporting: <https://github.com/RAGTUX-COM/ZCEL/security/advisories/new>.
Do not open a public issue for it. A file that shows the problem helps
most; say if it may be shared.

You will get an answer as soon as it has been looked at, and a fix is
released before the problem is described in public. The release notes
(CHANGELOG.md) credit the reporter unless they would rather not be named.

## Supported versions

zcel is a pre-1.0 prototype. Fixes go into the next release only; there
are no maintained older versions.
