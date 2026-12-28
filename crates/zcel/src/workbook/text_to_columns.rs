//! Data > Text to Columns: Excel's wizard of three steps over the column
//! selected. The grid splits the texts (`state/data_tools.rs`).

use gpui::{Context, Div, PromptLevel, SharedString, Window, actions, div, prelude::*, px};
use zcel_core::{
    CellRange, CellRef, ColumnType, DateFields, TextBuffer, TextNumbers, TextSplit, TextToColumns,
};

use super::data_tools::DataDialog;
use super::dialog_field::{column, error_line, framed, labelled, row};
use super::document::Notice;
use super::text_import::type_name;
use super::text_input::TextTarget;
use super::{Cancel, Confirm, Workbook, colors, dialog, widgets};
use crate::workbook::tokens::TokenStyle;

actions!(zcel, [TextToColumnsWizard]);

/// Excel's wizard is 528 wide inside its frame.
const WIDTH: f32 = 544.;
/// The Advanced settings' dialog.
const ADVANCED_W: f32 = 340.;
const PREVIEW_H: f32 = 130.;
/// A row of a preview, and a character of the fixed widths'.
const PREVIEW_ROW_H: f32 = 20.;
const CHAR_W: f32 = 9.;
/// Rows the previews show, and rows looked at to guess the kind.
const PREVIEW_ROWS: usize = 6;
const GUESS_ROWS: u32 = 1000;
/// Characters of a text the breaks can be put between, and columns the
/// previews show.
const MOST_CHARS: usize = 200;
const MOST_COLUMNS: usize = 60;

const DELIMITERS: [(char, &str); 4] = [
    ('\t', "&Tab"),
    (';', "Se&micolon"),
    (',', "&Comma"),
    (' ', "&Space"),
];
/// The thousands separators the Advanced settings offer.
const THOUSANDS: [(char, &str); 4] = zcel_io::delimited::THOUSANDS;
const QUALIFIERS: [Option<char>; 3] = [Some('"'), Some('\''), None];

/// The wizard's fields, through its three steps.
#[derive(Debug, Clone)]
pub(super) struct Wizard {
    source: CellRange,
    texts: Vec<String>,
    step: u8,
    /// Delimited, or of fixed widths; and what was guessed.
    delimited: bool,
    guessed: bool,
    ticked: [bool; 4],
    other: bool,
    other_text: TextBuffer,
    consecutive: bool,
    qualifier: usize,
    breaks: Vec<u32>,
    types: Vec<ColumnType>,
    /// The column the third step formats, and the order a date has there.
    selected: usize,
    date: DateFields,
    numbers: TextNumbers,
    /// The Advanced settings while their dialog is open.
    advanced: Option<TextNumbers>,
    destination: TextBuffer,
    error: Option<String>,
}

impl Wizard {
    fn new(source: CellRange, texts: Vec<String>) -> Self {
        let guess = TextSplit::guess(&texts);
        let delimited = matches!(guess, TextSplit::Delimited { .. });
        Self {
            source,
            step: 1,
            delimited,
            guessed: delimited,
            ticked: [true, false, false, false],
            other: false,
            other_text: TextBuffer::new(String::new()),
            consecutive: false,
            qualifier: 0,
            breaks: TextSplit::aligned(&texts),
            types: Vec::new(),
            selected: 0,
            date: DateFields::Mdy,
            numbers: TextNumbers::default(),
            advanced: None,
            destination: TextBuffer::new(format!(
                "${}${}",
                zcel_core::column_name(source.start.col),
                source.start.row + 1
            )),
            error: None,
            texts: texts.into_iter().take(PREVIEW_ROWS).collect(),
        }
    }

    /// Whether the dialog asks for cells: the destination.
    pub(super) fn takes_cells(&self) -> bool {
        self.step == 3 && self.advanced.is_none()
    }

    /// The field of the step shown.
    pub(super) fn buffer(&self) -> &TextBuffer {
        if self.step == 3 {
            &self.destination
        } else {
            &self.other_text
        }
    }

    pub(super) fn buffer_mut(&mut self) -> &mut TextBuffer {
        if self.step == 3 {
            &mut self.destination
        } else {
            &mut self.other_text
        }
    }

    fn split(&self) -> TextSplit {
        if !self.delimited {
            return TextSplit::Fixed(self.breaks.clone());
        }
        let mut delimiters: Vec<char> = DELIMITERS
            .iter()
            .zip(self.ticked)
            .filter_map(|((c, _), ticked)| ticked.then_some(*c))
            .collect();
        if self.other {
            delimiters.extend(self.other_text.text().chars().last());
        }
        TextSplit::Delimited {
            delimiters,
            consecutive: self.consecutive,
            qualifier: QUALIFIERS[self.qualifier],
        }
    }

    /// The pieces of the texts previewed, and how many columns they make.
    fn preview(&self) -> (Vec<Vec<String>>, usize) {
        let split = self.split();
        let rows: Vec<Vec<String>> = self.texts.iter().map(|t| split.pieces(t)).collect();
        let columns = rows.iter().map(Vec::len).max().unwrap_or(1);
        (rows, columns.min(MOST_COLUMNS))
    }

    fn type_of(&self, column: usize) -> ColumnType {
        self.types.get(column).copied().unwrap_or_default()
    }

    fn set_type(&mut self, kind: ColumnType) {
        if self.types.len() <= self.selected {
            self.types.resize(self.selected + 1, ColumnType::General);
        }
        self.types[self.selected] = kind;
    }

    fn toggle_break(&mut self, at: u32) {
        match self.breaks.binary_search(&at) {
            Ok(i) => {
                self.breaks.remove(i);
            }
            Err(i) => self.breaks.insert(i, at),
        }
    }

    fn options(&self) -> Result<TextToColumns, String> {
        let text = self.destination.text().replace('$', "");
        let first = text.split(':').next().unwrap_or_default().trim();
        let destination: CellRef = first
            .parse()
            .map_err(|_| "The destination reference is not valid.".to_owned())?;
        Ok(TextToColumns {
            split: self.split(),
            types: self.types.clone(),
            numbers: self.numbers,
            destination,
        })
    }
}

impl Workbook {
    pub(super) fn on_text_to_columns_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &TextToColumnsWizard, window, cx| {
            this.text_to_columns_command(window, cx);
        }))
    }

    fn text_to_columns_command(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_modal() || window.has_active_prompt() || !self.state.commit() {
            cx.notify();
            return;
        }
        match self.state.text_to_columns_source() {
            Ok(source) => {
                let texts = self.state.splitting_texts(source, GUESS_ROWS);
                let wizard = Box::new(Wizard::new(source, texts));
                self.open_data_dialog(DataDialog::TextToColumns(wizard), window, cx);
            }
            Err(e) => {
                self.notice = Some(Notice::error(e));
                cx.notify();
            }
        }
    }

    fn change_wizard(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Wizard)) {
        if let Some(DataDialog::TextToColumns(d)) = self.data_ui.dialog.as_mut() {
            d.error = None;
            change(d);
        }
        cx.notify();
    }

    /// Next, or Finish on the last step: what Enter does.
    fn confirm_wizard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match &self.data_ui.dialog {
            Some(DataDialog::TextToColumns(d)) if d.step < 3 => {
                self.change_wizard(cx, |d| {
                    d.step += 1;
                    d.selected = 0;
                });
            }
            _ => self.finish_wizard(window, cx),
        }
    }

    /// Finish: splits the column, after asking about the cells that would
    /// be written over.
    fn finish_wizard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.data_dialog_home(cx);
        let Some(DataDialog::TextToColumns(d)) = &self.data_ui.dialog else {
            return;
        };
        let source = d.source;
        let planned = d.options().and_then(|options| {
            let replaces = self.state.text_to_columns_replaces(source, &options)?;
            Ok((options, replaces))
        });
        let (options, replaces) = match planned {
            Ok(planned) => planned,
            Err(e) => {
                self.change_wizard(cx, |d| d.error = Some(e));
                return;
            }
        };
        self.close_data_dialog(window, cx);
        if !replaces {
            self.refusable(cx, |s| s.text_to_columns(source, &options));
            return;
        }
        let answer = window.prompt(
            PromptLevel::Warning,
            "There's already data here. Do you want to replace it?",
            None,
            &["OK", "Cancel"],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            if answer.await == Ok(0) {
                let _ = this.update_in(cx, |wb, _, cx| {
                    wb.refusable(cx, |s| s.text_to_columns(source, &options));
                });
            }
        })
        .detach();
    }

    pub(super) fn render_text_to_columns(
        &self,
        d: &Wizard,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        if let Some(numbers) = d.advanced {
            return self.render_text_numbers(numbers, window, cx);
        }
        let body = match d.step {
            1 => Self::wizard_kind(d, cx),
            2 if d.delimited => self.wizard_delimiters(d, window, cx),
            2 => Self::wizard_breaks(d, cx),
            _ => self.wizard_types(d, window, cx),
        };
        let cancel = dialog::button("Cancel", cx, Self::close_data_dialog);
        let back = if d.step == 1 {
            dialog::disabled_button("< &Back")
        } else {
            dialog::button("< &Back", cx, |this, _, cx| {
                this.change_wizard(cx, |d| d.step -= 1);
            })
        };
        // Enter goes on, or on the last step finishes.
        let (next, finish) = if d.step < 3 {
            (
                dialog::default_button("&Next >", cx, Self::confirm_wizard),
                dialog::button("&Finish", cx, Self::finish_wizard),
            )
        } else {
            (
                dialog::disabled_button("&Next >"),
                dialog::default_button("&Finish", cx, Self::finish_wizard),
            )
        };
        let panel = dialog::panel(
            format!("Convert Text to Columns Wizard - Step {} of 3", d.step),
            WIDTH,
            self.bar_height() + 24.,
            window,
            cx,
        )
        .child(body.mt_1())
        .children(error_line(d.error.as_deref()))
        .child(dialog::buttons([cancel, back, next, finish]))
        .on_action(cx.listener(|this, _: &Confirm, window, cx| {
            this.confirm_wizard(window, cx);
        }))
        .on_action(cx.listener(|this, _: &Cancel, window, cx| {
            this.close_data_dialog(window, cx);
        }));
        self.data_dialog_layer(panel, cx)
    }

    /// Step 1: delimited, or of fixed widths.
    fn wizard_kind(d: &Wizard, cx: &mut Context<Self>) -> Div {
        let guess = if d.guessed {
            "Delimited"
        } else {
            "Fixed Width"
        };
        let mut delimited = dialog::choice("&Delimited", d.delimited, cx, |this, _, cx| {
            this.change_wizard(cx, |d| d.delimited = true);
        });
        let mut fixed = dialog::choice("Fixed &width", !d.delimited, cx, |this, _, cx| {
            this.change_wizard(cx, |d| d.delimited = false);
        });
        dialog::join([&mut delimited, &mut fixed]);
        let meant = |choice, meaning: &'static str| {
            row()
                .child(div().w(px(110.)).flex_none().child(choice))
                .child(meaning)
        };
        let texts: Vec<Vec<String>> = d.texts.iter().map(|t| vec![t.clone()]).collect();
        column()
            .gap_2()
            .child(format!(
                "The Text Wizard has determined that your data is {guess}."
            ))
            .child(
                "If this is correct, choose Next, or choose the data type that best describes \
                 your data.",
            )
            .child(framed(
                "Original data type",
                column()
                    .child("Choose the file type that best describes your data:")
                    .child(meant(
                        delimited,
                        "- Characters such as commas or tabs separate each field.",
                    ))
                    .child(meant(
                        fixed,
                        "- Fields are aligned in columns with spaces between each field.",
                    )),
            ))
            .child("Preview of selected data:")
            .child(Self::wizard_preview(None, &texts, 1, cx))
    }

    /// Step 2 of delimited text.
    fn wizard_delimiters(&self, d: &Wizard, window: &Window, cx: &mut Context<Self>) -> Div {
        let ticks: Vec<_> = DELIMITERS
            .iter()
            .enumerate()
            .map(|(i, (_, label))| {
                dialog::checkbox(*label, d.ticked[i], cx, move |this, _, cx| {
                    this.change_wizard(cx, |d| d.ticked[i] = !d.ticked[i]);
                })
            })
            .collect();
        let other = dialog::checkbox("&Other:", d.other, cx, |this, _, cx| {
            this.change_wizard(cx, |d| d.other = !d.other);
        });
        let other_text = self
            .dialog_field(
                TextTarget::DataTool,
                "Other delimiter",
                d.other_text.text(),
                d.other,
                false,
                window,
                cx,
                |this, _, cx| this.change_wizard(cx, |d| d.other = true),
            )
            .w(px(40.));
        let delimiters = column()
            .items_start()
            .gap_0()
            .children(ticks)
            .child(row().gap_2().child(other).child(other_text));
        let consecutive = dialog::checkbox(
            "T&reat consecutive delimiters as one",
            d.consecutive,
            cx,
            |this, _, cx| this.change_wizard(cx, |d| d.consecutive = !d.consecutive),
        );
        let qualifier_label = dialog::label("Text &qualifier:");
        let qualifier = widgets::combo(
            "Text qualifier",
            &["\"", "'", "{none}"].map(SharedString::new_static),
            Some(d.qualifier),
            &[],
            112.,
            cx,
            |this, at, _, cx| this.change_wizard(cx, |d| d.qualifier = at),
        );
        let (rows, columns) = d.preview();
        column()
            .gap_2()
            .child(
                "This screen lets you set the delimiters your data contains. You can see how \
                 your text is affected in the preview below.",
            )
            .child(
                row().gap_4().child(framed("Delimiters", delimiters)).child(
                    column()
                        .items_start()
                        .gap_2()
                        .child(consecutive)
                        .child(row().gap_2().child(qualifier_label).child(qualifier)),
                ),
            )
            .child("Data preview")
            .child(Self::wizard_preview(None, &rows, columns, cx))
    }

    /// Step 2 of fixed widths: the texts by characters, with a line after
    /// each character a break follows. Every place between two characters
    /// is a cell the arrows reach; Space, or a click, puts a break there
    /// or takes it away.
    fn wizard_breaks(d: &Wizard, cx: &mut Context<Self>) -> Div {
        let rows: Vec<Vec<char>> = d.texts.iter().map(|t| t.chars().collect()).collect();
        let width = rows
            .iter()
            .map(Vec::len)
            .max()
            .unwrap_or(1)
            .clamp(1, MOST_CHARS);
        dialog::new_set();
        let cells: Vec<_> = (1..=width as u32)
            .map(|at| {
                let broken = d.breaks.binary_search(&at).is_ok();
                let text = column().gap_0().children(rows.iter().map(|row| {
                    let c = row.get(at as usize - 1).copied().unwrap_or(' ');
                    div()
                        .w(px(CHAR_W))
                        .h(px(PREVIEW_ROW_H))
                        .text_center()
                        .child(SharedString::from(c.to_string()))
                }));
                widgets::text_cell(
                    format!("Break after character {at}"),
                    broken,
                    width,
                    cx,
                    move |this, _, cx| this.change_wizard(cx, |d| d.toggle_break(at)),
                )
                .h(px(PREVIEW_H - 4.))
                .border_r_1()
                .border_color(if broken { colors::fg1() } else { colors::bg1() })
                .child(text)
            })
            .collect();
        column()
            .gap_2()
            .child("This screen lets you set field widths (column breaks).")
            .child(
                "To create a break line, click at the desired position. To delete a break line, \
                 click on it again.",
            )
            .child("Data preview")
            .child(
                div()
                    .id("column breaks")
                    .h(px(PREVIEW_H))
                    .w_full()
                    .overflow_x_scroll()
                    .border_1()
                    .border_color(colors::stroke1())
                    .radius_medium()
                    .child(div().flex().flex_none().children(cells)),
            )
    }

    /// Step 3: each column's type, and where the columns go.
    fn wizard_types(&self, d: &Wizard, window: &Window, cx: &mut Context<Self>) -> Div {
        let kind = d.type_of(d.selected);
        let set = |kind: ColumnType| {
            move |this: &mut Workbook, _: &mut Window, cx: &mut Context<Workbook>| {
                this.change_wizard(cx, |d| d.set_type(kind));
            }
        };
        let order = match kind {
            ColumnType::Date(order) => order,
            _ => d.date,
        };
        let is = |of: ColumnType| kind == of;
        let mut general = dialog::choice(
            "&General",
            is(ColumnType::General),
            cx,
            set(ColumnType::General),
        );
        let mut text = dialog::choice("&Text", is(ColumnType::Text), cx, set(ColumnType::Text));
        let dated = ColumnType::Date(order);
        let mut date = dialog::choice("&Date:", is(dated), cx, set(dated));
        let orders = DateFields::ALL.map(|o| SharedString::new_static(o.name()));
        let order = widgets::combo(
            "Date order",
            &orders,
            DateFields::ALL.iter().position(|o| *o == order),
            &[],
            96.,
            cx,
            |this, at, _, cx| {
                this.change_wizard(cx, |d| {
                    d.date = DateFields::ALL[at];
                    d.set_type(ColumnType::Date(d.date));
                });
            },
        );
        let mut skip = dialog::choice(
            "Do not &import column (skip)",
            is(ColumnType::Skip),
            cx,
            set(ColumnType::Skip),
        );
        dialog::join([&mut general, &mut text, &mut date, &mut skip]);
        let types = column()
            .items_start()
            .gap_0()
            .child(general)
            .child(text)
            .child(row().gap_2().child(date).child(order))
            .child(skip);
        let destination_label = dialog::label("D&estination:");
        let destination = self.dialog_field(
            TextTarget::DataTool,
            "Destination",
            d.destination.text(),
            true,
            false,
            window,
            cx,
            |_, _, _| {},
        );
        let (rows, columns) = d.preview();
        column()
            .gap_2()
            .child("This screen lets you select each column and set the Data Format.")
            .child(
                row()
                    .items_start()
                    .gap_4()
                    .child(framed("Column data format", types))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .mt_4()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap_2()
                            .child(div().w_full().whitespace_normal().child(
                                "'General' converts numeric values to numbers, date values to dates, \
                         and all remaining values to text.",
                            ))
                            .child(dialog::button("&Advanced...", cx, |this, _, cx| {
                                this.change_wizard(cx, |d| d.advanced = Some(d.numbers));
                            })),
                    ),
            )
            .child(row().gap_2().child(destination_label).child(destination))
            .child("Data preview")
            .child(Self::wizard_preview(Some(d), &rows, columns, cx))
    }

    /// Closes the Advanced settings, keeping them with `keep`.
    fn end_text_numbers(&mut self, keep: bool, cx: &mut Context<Self>) {
        self.change_wizard(cx, |d| {
            if let Some(numbers) = d.advanced.take()
                && keep
            {
                d.numbers = numbers;
            }
        });
    }

    /// Advanced Text Import Settings, in the wizard's place.
    fn render_text_numbers(
        &self,
        numbers: TextNumbers,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        const DECIMALS: [(char, &str); 2] = [('.', "Period"), (',', "Comma")];
        fn change(
            this: &mut Workbook,
            cx: &mut Context<Workbook>,
            f: impl FnOnce(&mut TextNumbers),
        ) {
            this.change_wizard(cx, |d| {
                if let Some(numbers) = &mut d.advanced {
                    f(numbers);
                }
            });
        }
        let names = |of: &[(char, &'static str)]| -> Vec<SharedString> {
            of.iter()
                .map(|(_, n)| SharedString::new_static(n))
                .collect()
        };
        let place = |of: &[(char, &str)], c: char| of.iter().position(|(d, _)| *d == c);
        let label_w = 150.;
        let decimal_label = labelled(dialog::label("&Decimal separator:"), label_w);
        let decimal = widgets::combo(
            "Decimal separator",
            &names(&DECIMALS),
            place(&DECIMALS, numbers.decimal),
            &[],
            112.,
            cx,
            |this, at, _, cx| change(this, cx, |n| n.set_decimal(DECIMALS[at].0)),
        );
        let thousands_label = labelled(dialog::label("&Thousands separator:"), label_w);
        let thousands = widgets::combo(
            "Thousands separator",
            &names(&THOUSANDS),
            place(&THOUSANDS, numbers.thousands),
            &[],
            112.,
            cx,
            |this, at, _, cx| change(this, cx, |n| n.set_thousands(THOUSANDS[at].0)),
        );
        let minus = dialog::checkbox(
            "Trailing &minus for negative numbers",
            numbers.trailing_minus,
            cx,
            |this, _, cx| change(this, cx, |n| n.trailing_minus = !n.trailing_minus),
        );
        let panel = dialog::panel(
            "Advanced Text Import Settings",
            ADVANCED_W,
            self.bar_height() + 24.,
            window,
            cx,
        )
        .child(
            framed(
                "Settings used to recognize numeric data",
                column()
                    .gap_2()
                    .child(row().child(decimal_label).child(decimal))
                    .child(row().child(thousands_label).child(thousands))
                    .child(
                        "Note: The numbers are shown with a decimal point, whatever is chosen \
                         here.",
                    ),
            )
            .mt_1(),
        )
        .child(div().mt_2().child(minus))
        .child(dialog::buttons([
            dialog::button("&Reset", cx, |this, _, cx| {
                change(this, cx, |n| *n = TextNumbers::default());
            }),
            dialog::default_button("OK", cx, |this, _, cx| this.end_text_numbers(true, cx)),
            dialog::button("Cancel", cx, |this, _, cx| {
                this.end_text_numbers(false, cx);
            }),
        ]))
        .on_action(cx.listener(|this, _: &Confirm, _, cx| this.end_text_numbers(true, cx)))
        .on_action(cx.listener(|this, _: &Cancel, _, cx| this.end_text_numbers(false, cx)));
        self.data_dialog_layer(panel, cx)
    }

    /// The texts in their columns. With `types` each column has its type
    /// for a heading, which selects the column the choices above set.
    fn wizard_preview(
        types: Option<&Wizard>,
        rows: &[Vec<String>],
        count: usize,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        dialog::new_set();
        let most = if count == 1 { WIDTH } else { 240. };
        let columns: Vec<Div> = (0..count)
            .map(|i| {
                let chosen = types.is_some_and(|d| d.selected == i);
                let heading = types.map(|d| {
                    let kind = type_name(d.type_of(i));
                    widgets::text_cell(
                        format!("Column {}: {kind}", i + 1),
                        chosen,
                        count,
                        cx,
                        move |this, _, cx| this.change_wizard(cx, |d| d.selected = i),
                    )
                    .px_1()
                    .border_b_1()
                    .border_color(colors::stroke2())
                    .child(kind)
                });
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .min_w(px(48.))
                    .max_w(px(most))
                    .border_r_1()
                    .border_color(colors::stroke2())
                    .when(chosen, |d| d.bg(colors::bg1_selected()))
                    .children(heading)
                    .children(rows.iter().map(|row| {
                        let piece = row.get(i).cloned().unwrap_or_default();
                        div()
                            .h(px(PREVIEW_ROW_H))
                            .px_1()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .child(SharedString::from(piece.replace(['\n', '\r'], " ")))
                    }))
            })
            .collect();
        div()
            .id("text preview")
            .h(px(PREVIEW_H + if types.is_some() { 24. } else { 0. }))
            .w_full()
            .overflow_x_scroll()
            .border_1()
            .border_color(colors::stroke1())
            .radius_medium()
            .child(div().flex().flex_none().children(columns))
    }
}

#[cfg(test)]
mod tests {
    use gpui::accesskit::Role;
    use gpui::{TestAppContext, VisualTestContext};
    use zcel_core::Book;

    use super::*;
    use crate::workbook::a11y_shell::seen;
    use crate::workbook::key_bindings;

    fn open<'a>(
        cx: &'a mut TestAppContext,
        cells: &[(&str, &str)],
        select: &str,
    ) -> (gpui::Entity<Workbook>, &'a mut VisualTestContext) {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        for (at, input) in cells {
            book.set_input(sheet, at.parse().unwrap(), input).unwrap();
        }
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        let (from, to) = select.split_once(':').unwrap();
        wb.update(vcx, |wb, cx| {
            wb.update(cx, |s| {
                s.select(from.parse().unwrap(), false);
                s.select(to.parse().unwrap(), true);
            });
        });
        vcx.dispatch_action(TextToColumnsWizard);
        vcx.run_until_parked();
        (wb, vcx)
    }

    fn press(vcx: &mut VisualTestContext, keys: &str) {
        for key in keys.split(' ') {
            vcx.simulate_keystrokes(key);
            vcx.run_until_parked();
        }
    }

    fn named(role: Role, label: &str) -> bool {
        seen::last_frame()
            .iter()
            .any(|a| a.role == role && a.label == label)
    }

    fn texts(wb: &gpui::Entity<Workbook>, vcx: &VisualTestContext, cells: &[&str]) -> Vec<String> {
        wb.read_with(vcx, |wb, _| {
            cells
                .iter()
                .map(|at| wb.state.display(at.parse().unwrap()).unwrap_or_default())
                .collect()
        })
    }

    #[gpui::test]
    fn the_three_steps_split_a_delimited_column(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx, &[("A1", "01,02,x"), ("A2", "'3,4")], "A1:A2");
        assert!(named(
            Role::Dialog,
            "Convert Text to Columns Wizard - Step 1 of 3"
        ));
        press(vcx, "enter");
        assert!(named(Role::CheckBox, "Treat consecutive delimiters as one"));
        press(vcx, "alt-c alt-n");
        assert!(named(
            Role::Dialog,
            "Convert Text to Columns Wizard - Step 3 of 3"
        ));
        assert!(named(Role::ListBoxOption, "Column 3: General"));
        // The first column as text, then Finish.
        press(vcx, "alt-t");
        assert!(named(Role::ListBoxOption, "Column 1: Text"));
        press(vcx, "alt-f");
        assert_eq!(
            texts(&wb, vcx, &["A1", "B1", "C1", "A2", "B2"]),
            ["01", "2", "x", "3", "4"]
        );
        wb.update(vcx, |wb, cx| {
            assert!(wb.data_ui.dialog.is_none());
            wb.apply(cx, |s| {
                s.undo();
                assert!(!s.can_undo(), "one step");
            });
        });
        assert_eq!(texts(&wb, vcx, &["A1", "B1"]), ["01,02,x", ""]);
    }

    #[gpui::test]
    fn fixed_widths_are_guessed_and_breaks_toggled(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx, &[("A1", "ab  cd e"), ("A2", "fg  hi j")], "A1:A2");
        press(vcx, "enter");
        let chosen = || -> Vec<String> {
            seen::last_frame()
                .iter()
                .filter(|a| a.label.starts_with("Break after") && a.selected == Some(true))
                .map(|a| a.label.to_string())
                .collect()
        };
        assert_eq!(
            chosen(),
            ["Break after character 2", "Break after character 6"]
        );
        wb.update(vcx, |wb, cx| wb.change_wizard(cx, |d| d.toggle_break(6)));
        vcx.run_until_parked();
        assert_eq!(chosen(), ["Break after character 2"]);
        press(vcx, "alt-f");
        assert_eq!(texts(&wb, vcx, &["A1", "B1", "B2"]), ["ab", "cd e", "hi j"]);
    }

    #[gpui::test]
    fn it_asks_before_writing_over_cells(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx, &[("A1", "a;b"), ("B1", "old")], "A1:A1");
        press(vcx, "enter alt-m alt-f");
        assert!(vcx.has_pending_prompt());
        vcx.simulate_prompt_answer("Cancel");
        vcx.run_until_parked();
        assert_eq!(texts(&wb, vcx, &["A1", "B1"]), ["a;b", "old"]);
        vcx.dispatch_action(TextToColumnsWizard);
        vcx.run_until_parked();
        // A character typed as the delimiter, and a bad destination.
        press(vcx, "enter alt-o");
        wb.update(vcx, |wb, cx| {
            wb.change_wizard(cx, |d| d.other_text = TextBuffer::new(";".to_owned()));
        });
        press(vcx, "alt-n");
        wb.update(vcx, |wb, cx| {
            wb.change_wizard(cx, |d| {
                d.destination = TextBuffer::new("nowhere".to_owned())
            });
        });
        press(vcx, "alt-f");
        wb.update(vcx, |wb, cx| {
            assert!(wb.data_ui.dialog.is_some(), "it stays to be put right");
            wb.change_wizard(cx, |d| d.destination = TextBuffer::new("$D$4".to_owned()));
        });
        press(vcx, "alt-f");
        assert_eq!(texts(&wb, vcx, &["A1", "D4", "E4"]), ["a;b", "a", "b"]);
    }

    #[gpui::test]
    fn the_advanced_settings_and_a_destination_pointed_at(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx, &[("A1", "1.234,5;5-;1.5")], "A1:A1");
        press(vcx, "enter alt-m");
        assert!(!wb.read_with(vcx, |wb, _| wb.data_takes_cells()));
        press(vcx, "alt-n alt-a");
        assert!(named(Role::Dialog, "Advanced Text Import Settings"));
        // A decimal comma moves the thousands separator to the period.
        press(vcx, "alt-d down alt-m enter");
        assert!(named(
            Role::Dialog,
            "Convert Text to Columns Wizard - Step 3 of 3"
        ));
        wb.update_in(vcx, |wb, window, cx| {
            assert!(wb.data_takes_cells());
            wb.point_data_dialog("B3".parse().unwrap(), false, window, cx);
        });
        press(vcx, "enter");
        let cells = texts(&wb, vcx, &["A1", "B3", "C3", "D3"]);
        assert_eq!(cells, ["1.234,5;5-;1.5", "1,234.50", "5-", "1.5"]);
        wb.read_with(vcx, |wb, _| {
            let text = |at: &str| wb.state.input(at.parse().unwrap()).unwrap().into_owned();
            // Texts, though nobody typed an apostrophe before them.
            assert_eq!((text("C3"), text("D3")), ("5-".into(), "1.5".into()));
            let sheet = wb.state.sheet();
            for at in ["C3", "D3"] {
                let value = wb.state.book.get(sheet, at.parse().unwrap());
                assert!(matches!(value, Some(zcel_core::CellValue::Text(_))));
            }
        });
    }

    #[gpui::test]
    fn more_than_a_column_is_refused(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx, &[("A1", "a"), ("B1", "b")], "A1:B1");
        wb.read_with(vcx, |wb, _| {
            assert!(wb.data_ui.dialog.is_none());
            assert!(wb.notice.is_some());
        });
    }
}
