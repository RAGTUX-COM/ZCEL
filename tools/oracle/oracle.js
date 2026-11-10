#!/usr/bin/env osascript -l JavaScript
// Drives Microsoft Excel for Mac as zcel's compatibility oracle.
//
//   oracle.js open FILE             does Excel open FILE without repair?
//   oracle.js dump FILE [OUT.json]  every cell's value, text and formula
//   oracle.js resave FILE [OUT]     save FILE through Excel, in place or to OUT
//   oracle.js enter FILE OUT E...   have Excel enter formulas, then save as OUT:
//                                   each entry is `Sheet!A1=formula`,
//                                   `Name=formula` for a defined name, or
//                                   `fmt:Sheet!A1=0.00` for a number format
//   oracle.js pages FILE [OUT.pdf]  each sheet's page setup and page breaks as
//                                   Excel paginates them, and with OUT.pdf
//                                   the active sheet saved as a PDF
//   oracle.js quit                  quit Excel, saving nothing
//
// Run it through the `oracle` wrapper beside it, which adds a timeout and
// absolute paths. Files are opened with `open -a`, since Excel's own open
// command puts up a file dialog for paths outside its sandbox. A modal
// dialog (a repair prompt, a macro warning) is found through System Events
// and dismissed, and reported.
//
// JXA notes, learned the hard way: read ranges through the specifier form
// (`ws.usedRange.value2()`, not `ws.usedRange().value2()`); `address` of a
// range is null, so addresses are computed from `firstRowIndex` and
// `firstColumnIndex`; `value2` of a range holding error cells comes back
// collapsed, so such ranges are read row by row and cell by cell;
// `stringValue` is what the cell displays, which is how errors are read.

ObjC.import("stdlib");

var SETTLE_SECONDS = 30;

function run(argv) {
  var command = argv[0];
  var args = argv.slice(1);
  switch (command) {
    case "open":
      return JSON.stringify(openReport(args[0]), null, 1);
    case "dump":
      return dump(args[0], args[1]);
    case "resave":
      return JSON.stringify(resave(args[0], args[1]), null, 1);
    case "convert":
      return JSON.stringify(convert(args[0], args[1]), null, 1);
    case "enter":
      return JSON.stringify(enter(args[0], args[1], args.slice(2)), null, 1);
    case "pages":
      return JSON.stringify(pages(args[0], args[1]), null, 1);
    case "quit":
      quitExcel();
      return "quit";
    default:
      fail("usage: oracle.js open|dump|resave FILE [OUT] | quit");
  }
}

function fail(message) {
  var text = $.NSString.alloc.initWithUTF8String("oracle.js: " + message + "\n");
  var data = text.dataUsingEncoding($.NSUTF8StringEncoding);
  $.NSFileHandle.fileHandleWithStandardError.writeData(data);
  $.exit(2);
}

function quote(s) {
  return "'" + String(s).replace(/'/g, "'\\''") + "'";
}

function basename(path) {
  return path.split("/").pop();
}

function excel() {
  return Application("Microsoft Excel");
}

// ---- Opening ----------------------------------------------------------------

/// Opens `path` in Excel and waits for its workbook, or for a dialog.
/// Returns { opened, dialog, buttons, texts } where `dialog` is the text
/// of any modal Excel put up (which is dismissed).
function openFile(path) {
  var name = basename(path);
  var xl = excel();
  var shell = Application.currentApplication();
  shell.includeStandardAdditions = true;
  // A workbook of the same name already open would be mistaken for ours.
  closeNamed(name);
  shell.doShellScript("open -a 'Microsoft Excel' " + quote(path));
  var deadline = Date.now() + SETTLE_SECONDS * 1000;
  var result = { opened: false, dialog: null, buttons: [], texts: [] };
  while (Date.now() < deadline) {
    var dialog = modalDialog();
    if (dialog) {
      result.dialog = dialog.title;
      result.buttons = dialog.buttons;
      result.texts = dialog.texts;
      dismiss(dialog);
      // A macro warning leaves the file opening; a repair prompt refused
      // leaves it closed. Give the workbook a moment either way.
      delay(1.5);
      result.opened = workbookOpen(name);
      return result;
    }
    if (workbookOpen(name)) {
      // The window may exist before its cells are readable.
      delay(0.5);
      result.opened = true;
      return result;
    }
    delay(0.3);
  }
  return result;
}

function workbookOpen(name) {
  try {
    return excel().workbooks.byName(name).exists();
  } catch (e) {
    return false;
  }
}

function closeNamed(name) {
  try {
    if (workbookOpen(name)) {
      excel().workbooks.byName(name).close({ saving: "no" });
    }
  } catch (e) {}
}

/// The modal dialog or sheet Excel is showing, if any.
function modalDialog() {
  var se = Application("System Events");
  var procs = se.processes.whose({ name: "Microsoft Excel" })();
  if (procs.length === 0) return null;
  var windows;
  try {
    windows = procs[0].windows();
  } catch (e) {
    return null;
  }
  for (var i = 0; i < windows.length; i++) {
    var w = windows[i];
    var info = inspect(w);
    if (info) return info;
  }
  return null;
}

/// A window's dialog content, or null for an ordinary document window.
function inspect(w) {
  var subrole = "";
  try {
    subrole = w.subrole();
  } catch (e) {}
  var sheets = [];
  try {
    sheets = w.sheets();
  } catch (e) {}
  var target = null;
  if (sheets.length > 0) {
    target = sheets[0];
  } else if (subrole === "AXDialog" || subrole === "AXSystemDialog") {
    target = w;
  }
  if (!target) return null;
  var buttons = [];
  var texts = [];
  try {
    buttons = target.buttons().map(function (b) {
      return b.name();
    });
  } catch (e) {}
  try {
    texts = target.staticTexts().map(function (t) {
      return t.name() || t.value();
    });
  } catch (e) {}
  var title = "";
  try {
    title = w.name() || "";
  } catch (e) {}
  return { element: target, title: title || texts[0] || "dialog", buttons: buttons, texts: texts };
}

/// Closes a dialog without agreeing to anything: a repair is declined, a
/// macro warning disables macros, anything else is cancelled.
function dismiss(dialog) {
  var prefer = ["Disable Macros", "No", "Cancel", "Don't Open", "OK"];
  var element = dialog.element;
  for (var i = 0; i < prefer.length; i++) {
    if (dialog.buttons.indexOf(prefer[i]) >= 0) {
      try {
        element.buttons.byName(prefer[i]).click();
        return;
      } catch (e) {}
    }
  }
  try {
    Application("System Events").keyCode(53); // Escape
  } catch (e) {}
}

/// Whether Excel opens `path` as it is: no repair prompt, no dialog.
function openReport(path) {
  var r = openFile(path);
  var report = {
    file: path,
    excel: excel().version(),
    opened: r.opened,
    repaired: false,
    dialog: r.dialog,
    texts: r.texts,
    buttons: r.buttons,
    ok: false,
  };
  if (r.dialog) {
    var all = (r.texts || []).join(" ") + " " + r.dialog;
    report.repaired = /repair|recover|problem|unreadable|corrupt/i.test(all);
  }
  report.ok = r.opened && !r.dialog;
  closeNamed(basename(path));
  return report;
}

// ---- Dumping ----------------------------------------------------------------

/// Every sheet's cells after a full recalculation, as JSON. With `out`
/// the JSON is written there and the summary returned instead.
function dump(path, out) {
  var r = openFile(path);
  if (!r.opened) {
    fail("Excel did not open " + path + (r.dialog ? ": " + r.dialog + " " + r.texts.join(" ") : ""));
  }
  var xl = excel();
  var wb = xl.workbooks.byName(basename(path));
  xl.calculateFull();
  var doc = {
    file: path,
    excel: xl.version(),
    date1904: wb.date1904(),
    dialog: r.dialog,
    sheets: [],
  };
  var sheets = wb.worksheets();
  for (var i = 0; i < sheets.length; i++) {
    doc.sheets.push(dumpSheet(sheets[i]));
  }
  wb.close({ saving: "no" });
  var json = JSON.stringify(doc, null, 1);
  if (out) {
    writeFile(out, json);
    var cells = doc.sheets.reduce(function (n, s) {
      return n + s.cells.length;
    }, 0);
    return "wrote " + out + ": " + doc.sheets.length + " sheets, " + cells + " cells";
  }
  return json;
}

function dumpSheet(ws) {
  var sheet = { name: ws.name(), visible: ws.visible(), cells: [] };
  var used = ws.usedRange;
  var rows, cols, row0, col0;
  try {
    rows = used.rows.length;
    cols = used.columns.length;
    row0 = used.firstRowIndex();
    col0 = used.firstColumnIndex();
  } catch (e) {
    return sheet;
  }
  if (!rows || !cols) return sheet;
  var spec = cellName(row0, col0) + ":" + cellName(row0 + rows - 1, col0 + cols - 1);
  var range = ws.ranges[spec];
  var texts = grid(range.stringValue(), rows, cols);
  var formulas = grid(range.formula(), rows, cols);
  // The dynamic-array form of each formula, with `@` where Excel applies
  // implicit intersection; not every Excel has it.
  var formulas2 = null;
  try {
    formulas2 = grid(range.formula2(), rows, cols);
  } catch (e) {}
  var values = grid(range.value2(), rows, cols);
  // A range with error cells reads back collapsed; read it in pieces.
  if (!values) {
    values = [];
    for (var r = 0; r < rows; r++) {
      var rowSpec = cellName(row0 + r, col0) + ":" + cellName(row0 + r, col0 + cols - 1);
      var rowValues = grid(ws.ranges[rowSpec].value2(), 1, cols);
      if (!rowValues) {
        rowValues = [[]];
        for (var c = 0; c < cols; c++) {
          rowValues[0].push(scalar(ws.ranges[cellName(row0 + r, col0 + c)].value2()));
        }
      }
      values.push(rowValues[0]);
    }
  }
  for (var r2 = 0; r2 < rows; r2++) {
    for (var c2 = 0; c2 < cols; c2++) {
      var text = texts[r2][c2];
      var formula = formulas[r2][c2];
      var value = values[r2][c2];
      var isFormula = typeof formula === "string" && formula.charAt(0) === "=";
      if (text === "" && value === "" && !isFormula) continue;
      var cell = { a: cellName(row0 + r2, col0 + c2), v: value, t: text };
      if (isFormula) {
        cell.f = formula;
        var formula2 = formulas2 ? formulas2[r2][c2] : null;
        if (typeof formula2 === "string" && formula2 !== formula) cell.f2 = formula2;
        var at = ws.ranges[cell.a];
        try {
          if (at.hasArray()) {
            var arr = at.currentArray;
            var ar0 = arr.firstRowIndex();
            var ac0 = arr.firstColumnIndex();
            cell.array =
              cellName(ar0, ac0) + ":" + cellName(ar0 + arr.rows.length - 1, ac0 + arr.columns.length - 1);
          }
        } catch (e) {}
      }
      // An error cell's value2 reads as null or "", and its text as the
      // error; a text cell holding "#N/A" has that as its value too.
      if ((value === null || value === "") && /^#[A-Z0-9_\/]+[!?]?$/.test(text) && value !== text) {
        cell.v = null;
        cell.e = text;
      }
      sheet.cells.push(cell);
    }
  }
  return sheet;
}

/// `data` as a rows-by-cols grid, or null if it did not come back whole.
function grid(data, rows, cols) {
  if (rows === 1 && cols === 1) {
    return [[scalar(data)]];
  }
  if (!Array.isArray(data) || data.length !== rows) return null;
  // One row (or one column) comes back as a flat list.
  if (rows === 1) return Array.isArray(data[0]) ? (data[0].length === cols ? [data[0]] : null) : data.length === cols ? [data] : null;
  if (cols === 1) {
    return data.map(function (v) {
      return Array.isArray(v) ? v : [v];
    });
  }
  for (var r = 0; r < rows; r++) {
    if (!Array.isArray(data[r]) || data[r].length !== cols) return null;
  }
  return data;
}

function scalar(v) {
  return Array.isArray(v) ? v[0] : v;
}

/// `B3` for the 1-based row 3, column 2.
function cellName(row, col) {
  var name = "";
  var c = col;
  while (c > 0) {
    var rem = (c - 1) % 26;
    name = String.fromCharCode(65 + rem) + name;
    c = Math.floor((c - 1) / 26);
  }
  return name + row;
}

function writeFile(path, text) {
  var str = $.NSString.alloc.initWithUTF8String(text);
  var ok = str.writeToFileAtomicallyEncodingError(path, true, $.NSUTF8StringEncoding, null);
  if (!ok) fail("could not write " + path);
}

// ---- Saving -----------------------------------------------------------------

/// Saves `path` through Excel: in place, or as `out` (copied there first,
/// so Excel has the file in hand). The file's format follows its name.
function resave(path, out) {
  var shell = Application.currentApplication();
  shell.includeStandardAdditions = true;
  var target = out || path;
  if (out) {
    shell.doShellScript("cp " + quote(path) + " " + quote(out));
  }
  var r = openFile(target);
  if (!r.opened) {
    fail("Excel did not open " + target + (r.dialog ? ": " + r.dialog + " " + r.texts.join(" ") : ""));
  }
  var xl = excel();
  var wb = xl.workbooks.byName(basename(target));
  xl.calculateFull();
  // An unchanged workbook is not written; mark it changed.
  wb.saved = false;
  wb.save();
  var dialog = modalDialog();
  var dialogText = null;
  if (dialog) {
    dialogText = dialog.title + " " + dialog.texts.join(" ");
    dismiss(dialog);
  }
  wb.close({ saving: "no" });
  return { file: target, excel: xl.version(), saved: !dialog, dialog: dialogText, openDialog: r.dialog };
}

/// Opens `path` and saves it as `out`, in the format its extension names
/// (xls, xlsb or ods): files zcel reads but does not write.
function convert(path, out) {
  var kind = out.split(".").pop().toLowerCase();
  var formats = {
    xls: "Excel98to2004 file format",
    xlsb: "Excel binary file format",
    ods: "open document spreadsheet file format",
  };
  var format = formats[kind];
  if (!format) {
    fail("unknown format " + kind + "; use xls, xlsb or ods");
  }
  var r = openFile(path);
  if (!r.opened) {
    fail("Excel did not open " + path);
  }
  var xl = excel();
  var wb = xl.workbooks.byName(basename(path));
  var error = null;
  try {
    wb.saveWorkbookAs({ filename: out, fileFormat: format, overwrite: true });
  } catch (e) {
    error = String(e);
  }
  var dialog = modalDialog();
  if (dialog) {
    dismiss(dialog);
  }
  // Saving as renames the open workbook.
  try {
    xl.workbooks.byName(basename(out)).close({ saving: "no" });
  } catch (e) {
    try {
      wb.close({ saving: "no" });
    } catch (e2) {}
  }
  return { file: out, saved: !error && !dialog, error: error, dialog: dialog ? dialog.texts.join(" ") : null };
}

/// Opens `path`, has Excel itself enter the formulas of `entries`
/// (`Sheet!A1=formula` for a cell, `Name=formula` for a defined name) so
/// they are stored the way Excel stores what is typed, and saves as `out`.
/// Entries Excel rejects are reported, not fatal.
function enter(path, out, entries) {
  var shell = Application.currentApplication();
  shell.includeStandardAdditions = true;
  shell.doShellScript("cp " + quote(path) + " " + quote(out));
  var r = openFile(out);
  if (!r.opened) {
    fail("Excel did not open " + out + (r.dialog ? ": " + r.dialog + " " + r.texts.join(" ") : ""));
  }
  var xl = excel();
  var wb = xl.workbooks.byName(basename(out));
  var rejected = [];
  entries.forEach(function (entry) {
    var eq = entry.indexOf("=");
    var target = entry.slice(0, eq);
    var formula = entry.slice(eq + 1);
    // `fmt:Sheet!A1=0.00` sets a number format instead of a formula.
    var isFormat = target.indexOf("fmt:") === 0;
    if (isFormat) {
      target = target.slice(4);
    } else if (formula.charAt(0) !== "=") {
      formula = "=" + formula;
    }
    try {
      var bang = target.indexOf("!");
      if (bang >= 0) {
        var ws = wb.worksheets.byName(target.slice(0, bang));
        var range = ws.ranges.byName(target.slice(bang + 1));
        if (isFormat) {
          range.numberFormat = formula;
        } else {
          range.formula2 = formula;
        }
      } else {
        xl.make({ new: "named item", at: wb, withProperties: { name: target, references: formula } });
      }
    } catch (e) {
      rejected.push({ entry: entry, error: String(e) });
    }
    var dialog = modalDialog();
    if (dialog) {
      rejected.push({ entry: entry, dialog: dialog.title + " " + dialog.texts.join(" ") });
      dismiss(dialog);
    }
  });
  xl.calculateFull();
  wb.saved = false;
  wb.save();
  var dialog = modalDialog();
  var dialogText = null;
  if (dialog) {
    dialogText = dialog.title + " " + dialog.texts.join(" ");
    dismiss(dialog);
  }
  wb.close({ saving: "no" });
  return { file: out, saved: !dialog, dialog: dialogText, rejected: rejected };
}

// ---- Printing ---------------------------------------------------------------

/// Each sheet's page setup and the page breaks Excel puts in it (manual
/// and automatic), with the rows and columns that start new pages; with
/// `pdf`, the active sheet saved as a PDF there.
function pages(path, pdf) {
  var r = openFile(path);
  if (!r.opened) {
    fail("Excel did not open " + path + (r.dialog ? ": " + r.dialog + " " + r.texts.join(" ") : ""));
  }
  var xl = excel();
  var wb = xl.workbooks.byName(basename(path));
  var out = { file: path, excel: xl.version(), sheets: [] };
  var sheets = wb.worksheets();
  for (var i = 0; i < sheets.length; i++) {
    var ws = sheets[i];
    var sheet = { name: ws.name(), setup: {}, rowBreaks: [], colBreaks: [] };
    try {
      var ps = ws.pageSetupObject;
      var keys = [
        "printArea", "printTitleRows", "printTitleColumns", "zoom", "fitToPagesWide",
        "fitToPagesTall", "paperSize", "pageOrientation", "leftMargin", "rightMargin",
        "topMargin", "bottomMargin", "headerMargin", "footerMargin", "centerHeader",
        "printGridlines", "printHeadings", "order",
      ];
      keys.forEach(function (k) {
        try {
          sheet.setup[k] = ps[k]();
        } catch (e) {}
      });
    } catch (e) {
      sheet.setupError = String(e);
    }
    // Row and column breaks: the first row (column) of each new page.
    try {
      var hb = ws.horizontalPageBreaks();
      for (var h = 0; h < hb.length; h++) {
        var loc = hb[h].location;
        sheet.rowBreaks.push({ row: loc.firstRowIndex(), type: String(hb[h].type()) });
      }
    } catch (e) {
      sheet.rowError = String(e);
    }
    try {
      var vb = ws.verticalPageBreaks();
      for (var v = 0; v < vb.length; v++) {
        var vloc = vb[v].location;
        sheet.colBreaks.push({ col: vloc.firstColumnIndex(), type: String(vb[v].type()) });
      }
    } catch (e) {
      sheet.colError = String(e);
    }
    out.sheets.push(sheet);
  }
  if (pdf) {
    try {
      wb.saveWorkbookAs({ filename: pdf, fileFormat: "PDF file format", overwrite: true });
      out.pdf = pdf;
    } catch (e) {
      out.pdfError = String(e);
    }
    var dialog = modalDialog();
    if (dialog) {
      out.pdfDialog = dialog.title + " " + dialog.texts.join(" ");
      dismiss(dialog);
    }
  }
  try {
    wb.close({ saving: "no" });
  } catch (e) {
    try {
      xl.activeWorkbook.close({ saving: "no" });
    } catch (e2) {}
  }
  return out;
}

function quitExcel() {
  try {
    excel().quit({ saving: "no" });
  } catch (e) {}
}
