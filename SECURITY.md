# Security

zcel opens files from anywhere, so a workbook that makes it crash, hang,
use memory without bound, or run or fetch anything when opened is a
security problem, as is anything that lets a file reach outside itself.
So is anything that puts the password of an encrypted workbook, or what
such a workbook holds, on disk where it can be read without the password,
apart from the CSV, TSV and PDF files zcel warns about.

A workbook can name files in other places: the sources of its links. zcel
looks for none of them until the person asks for the links to be updated,
or for one to be opened. On Windows, opening a path such as
`\\name\share\book.xlsx` signs the person in to the computer it names,
which learns who they are and can try to guess their password from what it
is sent. So a path on another computer, an address of the web's file
system (WebDAV) among them, is not touched, not even to see whether the
file exists, before the person has answered a question that gives that
computer's name. The answer holds for that computer, in that window, until
another workbook is opened in it. Devices, pipes and `http` addresses are
never opened. A network drive with a letter of its own counts as this
computer: the person connected it. Anything that gets a workbook to reach
another computer without that question is a security problem.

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
