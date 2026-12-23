//! View > Zoom: Excel's dialog of magnifications, and Zoom to Selection,
//! which its Fit selection does too (`state/zoom.rs`).

use gpui::{Context, Div, Stateful, Window, actions, div, prelude::*, px};
use zcel_core::TextBuffer;

use super::dialog_field::{error_line, framed, row};
use super::forms::Form;
use super::text_input::TextTarget;
use super::{Cancel, Confirm, Workbook, dialog};
use crate::state::{GridState, MAX_ZOOM, MIN_ZOOM};

actions!(zcel, [OpenZoom, ZoomToSelection]);

/// Excel's is 161 wide; the shared frame's margins and buttons need more.
const DIALOG_W: f32 = 200.;
const VALUE_W: f32 = 48.;

/// The percentages the dialog has a choice for.
const PRESETS: [(u16, &str); 5] = [
    (200, "2&00%"),
    (100, "&100%"),
    (75, "&75%"),
    (50, "&50%"),
    (25, "&25%"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Magnification {
    Percent(u16),
    Fit,
    Custom,
}

pub(super) struct ZoomDialog {
    chosen: Magnification,
    custom: TextBuffer,
    error: Option<String>,
}

impl ZoomDialog {
    /// Typing goes to the box while Custom is chosen.
    pub(super) fn buffer(&mut self) -> Option<&mut TextBuffer> {
        (self.chosen == Magnification::Custom).then_some(&mut self.custom)
    }

    pub(super) fn buffer_ref(&self) -> Option<&TextBuffer> {
        (self.chosen == Magnification::Custom).then_some(&self.custom)
    }
}

/// The zoom a percentage typed in the box means, if it is one Excel has.
fn typed_zoom(text: &str) -> Option<f32> {
    let number = text.trim().trim_end_matches('%').trim_end();
    let zoom = number.parse::<f32>().ok()? / 100.;
    (MIN_ZOOM..=MAX_ZOOM).contains(&zoom).then_some(zoom)
}

impl Workbook {
    pub(super) fn zoom_actions(&self, root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &OpenZoom, window, cx| this.open_zoom(window, cx)))
            .on_action(cx.listener(|this, _: &ZoomToSelection, _, cx| {
                if !this.is_modal() {
                    this.update(cx, GridState::zoom_to_selection);
                }
            }))
    }

    pub(super) fn open_zoom(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let percent = (self.state.zoom() * 100.).round() as u16;
        let mut custom = TextBuffer::new(percent.to_string());
        custom.select_all();
        let preset = PRESETS.iter().any(|(p, _)| *p == percent);
        let form = Form::Zoom(ZoomDialog {
            chosen: if preset {
                Magnification::Percent(percent)
            } else {
                Magnification::Custom
            },
            custom,
            error: None,
        });
        self.open_form(form, window, cx);
    }

    fn choose_zoom(&mut self, chosen: Magnification, cx: &mut Context<Self>) {
        if let Some(Form::Zoom(d)) = &mut self.forms.dialog {
            d.chosen = chosen;
            d.error = None;
            if chosen == Magnification::Custom {
                // The box takes the typing at once.
                d.custom.select_all();
                self.dialog_keys.enter_field();
            }
            cx.notify();
        }
    }

    /// OK: zooms, or says what a custom zoom may be and keeps the dialog.
    fn apply_zoom(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Form::Zoom(d)) = &mut self.forms.dialog else {
            return;
        };
        let zoom = match d.chosen {
            Magnification::Percent(percent) => Some(f32::from(percent) / 100.),
            Magnification::Fit => None,
            Magnification::Custom => {
                let zoom = typed_zoom(d.custom.text());
                if zoom.is_none() {
                    d.error = Some("Type a number from 10 to 400.".to_owned());
                    d.custom.select_all();
                    cx.notify();
                    return;
                }
                zoom
            }
        };
        self.close_form(window, cx);
        self.update(cx, |s| match zoom {
            Some(zoom) => s.set_zoom(zoom),
            None => s.zoom_to_selection(),
        });
    }

    pub(super) fn zoom_panel(
        &self,
        d: &ZoomDialog,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let choice = |label: &'static str, what: Magnification, cx: &mut Context<Self>| {
            dialog::choice(label, d.chosen == what, cx, move |this, _, cx| {
                this.choose_zoom(what, cx);
            })
        };
        let mut choices: Vec<_> = PRESETS
            .iter()
            .map(|(percent, label)| choice(label, Magnification::Percent(*percent), cx))
            .collect();
        choices.push(choice("&Fit selection", Magnification::Fit, cx));
        choices.push(choice("&Custom:", Magnification::Custom, cx));
        let choices = dialog::group("Magnification", choices)
            .flex_col()
            .items_start()
            .gap_0p5();
        let value = self
            .dialog_field(
                TextTarget::Form,
                "Custom",
                d.custom.text(),
                d.chosen == Magnification::Custom,
                false,
                window,
                cx,
                |this, _, cx| this.choose_zoom(Magnification::Custom, cx),
            )
            .w(px(VALUE_W));
        let body = div()
            .flex()
            .items_end()
            .gap_2()
            .child(choices)
            .child(row().gap_1().child(value).child("%"));
        self.form_panel("Zoom", DIALOG_W, window, cx)
            .child(framed("Magnification", body))
            .children(error_line(d.error.as_deref()))
            .child(dialog::buttons([
                dialog::default_button("OK", cx, Self::apply_zoom),
                dialog::button("Cancel", cx, Self::close_form),
            ]))
            .on_action(cx.listener(|this, _: &Confirm, window, cx| this.apply_zoom(window, cx)))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| this.close_form(window, cx)))
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;
    use gpui::accesskit::{Role, Toggled};
    use zcel_core::Book;

    use super::*;
    use crate::workbook::a11y_shell::seen;
    use crate::workbook::key_bindings;

    #[test]
    fn a_typed_zoom_is_a_percentage_from_10_to_400() {
        assert_eq!(typed_zoom("10"), Some(0.1));
        assert_eq!(typed_zoom(" 400 % "), Some(4.));
        for refused in ["", "5", "401", "abc", "-50", "NaN"] {
            assert_eq!(typed_zoom(refused), None, "{refused}");
        }
    }

    #[gpui::test]
    fn the_zoom_dialog_sets_the_zoom(cx: &mut TestAppContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        let zoom = |vcx: &mut gpui::VisualTestContext| {
            wb.read_with(vcx, |wb, _| {
                let closed = wb.forms.dialog.is_none();
                closed.then(|| (wb.state.zoom() * 100.).round())
            })
        };
        let chosen = || {
            seen::last_frame()
                .into_iter()
                .find(|a| a.role == Role::RadioButton && a.toggled == Some(Toggled::True))
                .map(|a| a.label.to_string())
        };
        vcx.dispatch_action(OpenZoom);
        vcx.run_until_parked();
        assert_eq!(chosen().as_deref(), Some("100%"));
        vcx.simulate_keystrokes("alt-7 enter");
        assert_eq!(zoom(vcx), Some(75.));
        vcx.dispatch_action(OpenZoom);
        vcx.simulate_keystrokes("alt-0 enter");
        assert_eq!(zoom(vcx), Some(200.));
        // A custom zoom, first one Excel does not have.
        vcx.dispatch_action(OpenZoom);
        vcx.simulate_keystrokes("alt-c");
        vcx.simulate_input("5");
        vcx.simulate_keystrokes("enter");
        assert_eq!(zoom(vcx), None);
        vcx.simulate_input("62");
        vcx.simulate_keystrokes("enter");
        assert_eq!(zoom(vcx), Some(62.));
        vcx.dispatch_action(OpenZoom);
        vcx.run_until_parked();
        assert_eq!(chosen().as_deref(), Some("Custom:"));
        // A1 alone fills the window at Excel's largest zoom.
        vcx.simulate_keystrokes("alt-f enter");
        let fitted = zoom(vcx).unwrap();
        assert!(fitted > 200., "{fitted}");
        wb.update(vcx, |wb, cx| wb.update(cx, |s| s.set_zoom(1.)));
        vcx.dispatch_action(ZoomToSelection);
        assert_eq!(zoom(vcx), Some(fitted));
    }
}
