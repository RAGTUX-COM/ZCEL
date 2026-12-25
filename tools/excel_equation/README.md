# What Excel's Equation tab holds

The scripts here read the Equation tab of Excel for Windows: its
controls, the entries of the Equation gallery, of every Structures
gallery and of every set of the Symbols gallery, by name and in order,
and what each entry puts into an equation. zcel's galleries
(`crates/zcel_core/src/math/gallery.txt`) are made from what they
write. Nothing of Excel's pictures is read: zcel draws each entry
itself.

Excel is started as a process of its own (`tools/oracle/windows/own-excel.ps1`)
and shown only on a desktop of its own, which `rundesk.ps1` makes: a
dropdown of the ribbon is put on a monitor wherever its window is, so
moving the window off the screen is not enough. The guard beside each
Excel (see `tools/oracle/README.md`) lets windows be on that desktop alone,
and ends the Excel if one reaches the desktop people use. No key is sent; the
ribbon is worked through UI Automation and the object model. Nothing is
written into the repository: set `ZCEL_EQUATION_OUT` to a scratch
folder.

    $env:ZCEL_EQUATION_OUT = '<a scratch folder>'
    pwsh tools/excel_equation/rundesk.ps1 -Script <full path of collect-structures.ps1> `
        -Log <scratch>\structures.log -Seconds 2700 -ScriptArgs '-Tag structures -Seconds 2640'
    pwsh tools/excel_equation/rundesk.ps1 -Script <full path of collect-symbols.ps1> `
        -Log <scratch>\symbols.log -Seconds 2700 -ScriptArgs '-Tag symbols -Seconds 2640'
    pwsh tools/excel_equation/postprocess.ps1
    python tools/excel_equation/galleries.py <scratch> <scratch>\galleries.tsv

`wordart.ps1` works another gallery the same way, WordArt's, and the Text
Effects menu: it makes the three fixtures `wordart-gallery.xlsx`,
`wordart-applied.xlsx` and `wordart-cleared.xlsx`.

and then, for `gallery.txt` (each equation as zcel reads the OMML Excel
saved, on one line):

    ZCEL_EQUATION_LINES=<scratch>/galleries.tsv \
    ZCEL_EQUATION_OUT=crates/zcel_core/src/math/gallery.txt \
    cargo test -p zcel_io --lib the_galleries_are_written -- --ignored

Each run takes about half an hour: Office answers every Expand and
Invoke of UI Automation after two seconds or so.

Read on 2026-12-25 from Excel 16.0, English (United States). The
scripts were run from a scratch folder; the output folder was made a
setting when they were brought here, and they were not run again after
that.
