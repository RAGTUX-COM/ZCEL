//! The document properties of the Info page: Title, Tags, Categories and
//! Author, and the rest under Show All Properties, each a field that
//! takes what is typed when it is left, with what a save writes (who
//! saved the workbook last, and when) under them.

use gpui::accesskit::Role;
use gpui::{Context, Div, SharedString, Stateful, Window, div, prelude::*, px};
use zcel_core::{DocProperties, DocProperty, TextBuffer, comment_time_shown};

use super::super::a11y_shell::Access;
use super::super::text_input::TextTarget;
use super::super::tokens;
use super::super::{Workbook, colors, dialog};
use super::Item;
use super::pages::{heading, shown_size};

/// Excel's column of properties: its width, and where the values start.
pub(super) const PROPERTIES_W: f32 = 327.;
const VALUE_X: f32 = 120.;
/// From one property to the next.
const ROW_H: f32 = 31.;

/// The properties Excel's page shows, and those it adds with Show All
/// Properties, in its order.
const FIRST: [DocProperty; 3] = [
    DocProperty::Title,
    DocProperty::Tags,
    DocProperty::Categories,
];
const ALL: [DocProperty; 9] = [
    DocProperty::Title,
    DocProperty::Tags,
    DocProperty::Comments,
    DocProperty::Status,
    DocProperty::Categories,
    DocProperty::Subject,
    DocProperty::HyperlinkBase,
    DocProperty::Company,
    DocProperty::Manager,
];

/// The Info page's form.
#[derive(Default)]
pub(in crate::workbook) struct Form {
    /// The property being typed.
    pub(super) editing: Option<(DocProperty, TextBuffer)>,
    /// Show All Properties was pressed.
    all: bool,
}

/// `text` on one line, as a field shows it: comments may have several.
fn one_line(text: &str) -> String {
    text.replace("\r\n", " ").replace(['\n', '\r'], " ")
}

/// A property that is shown and not edited.
fn fact(name: &'static str, value: impl Into<SharedString>) -> Stateful<Div> {
    let value = value.into();
    row(name, div().child(value.clone()))
        .id(name)
        .map(|el| Access::new(Role::Label, format!("{name}: {value}")).apply(el))
}

fn row(name: &'static str, value: impl IntoElement) -> Div {
    div()
        .h(px(ROW_H))
        .flex()
        .items_center()
        .child(
            div()
                .w(px(VALUE_X))
                .flex_none()
                .text_color(colors::fg3())
                .child(name),
        )
        .child(value)
}

impl Workbook {
    /// The workbook's properties as Info shows them and a save writes
    /// them: a new workbook is by the person at the computer.
    pub(in crate::workbook) fn doc_properties(&self) -> DocProperties {
        let mut properties = self.state.book.properties().clone();
        if self.path.is_none()
            && properties.created.is_empty()
            && properties.author.is_empty()
            && !properties.remove_personal
        {
            properties.author = crate::state::account_name().unwrap_or_default();
        }
        properties
    }

    /// The workbook has been saved with `properties`: it has them from
    /// now on, saved just now, whatever has been undone or typed since.
    pub(in crate::workbook) fn properties_saved(&mut self, properties: DocProperties) {
        let mut now = self.state.book.properties().clone();
        now.last_modified_by = properties.last_modified_by;
        now.modified = super::iso_utc(std::time::SystemTime::now());
        if now.created.is_empty() {
            now.author = properties.author;
            now.created.clone_from(&now.modified);
        }
        self.state.book.set_properties(now);
    }

    /// Starts typing in the field of `property`; what was typed in
    /// another is taken.
    fn edit_property(
        &mut self,
        property: DocProperty,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let info = &self.backstage.info;
        if info.editing.as_ref().is_none_or(|(p, _)| *p != property) {
            self.take_property(cx);
            let mut text = TextBuffer::new(one_line(self.doc_properties().get(property)));
            text.select_all();
            self.backstage.info.editing = Some((property, text));
        }
        window.focus(&self.backstage.focus, cx);
        cx.notify();
    }

    /// Gives the workbook the property typed, if it was changed. The
    /// field stays the page's current one.
    pub(super) fn take_property(&mut self, cx: &mut Context<Self>) {
        let Some((property, text)) = &self.backstage.info.editing else {
            return;
        };
        let (property, text) = (*property, text.text().to_owned());
        if one_line(self.doc_properties().get(property)) != text {
            self.apply(cx, |s| s.set_doc_property(property, &text));
        }
    }

    /// Escape in a property's field: what it was comes back. Returns
    /// whether there was anything typed to drop.
    pub(super) fn drop_property(&mut self, cx: &mut Context<Self>) -> bool {
        if self.backstage.page != Some(Item::Info) {
            return false;
        }
        let Some((property, text)) = &self.backstage.info.editing else {
            return false;
        };
        let was = one_line(self.doc_properties().get(*property));
        if was == text.text() {
            return false;
        }
        let mut text = TextBuffer::new(was);
        text.select_all();
        self.backstage.info.editing = Some((*property, text));
        cx.notify();
        true
    }

    /// The Info page is left: what was typed is taken.
    pub(super) fn leave_info(&mut self, cx: &mut Context<Self>) {
        self.take_property(cx);
        self.backstage.info = Form::default();
    }

    fn property_row(
        &self,
        property: DocProperty,
        properties: &DocProperties,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let editing = self
            .backstage
            .info
            .editing
            .as_ref()
            .filter(|(p, _)| *p == property);
        let text = editing.map_or_else(
            || one_line(properties.get(property)),
            |(_, buffer)| buffer.text().to_owned(),
        );
        let hint = (text.is_empty() && editing.is_none()).then(|| {
            div()
                .absolute()
                .left(px(tokens::SPACE_6))
                .text_color(colors::fg3())
                .child(property.hint())
        });
        let field = self
            .dialog_field(
                TextTarget::Backstage,
                property.label(),
                &text,
                editing.is_some(),
                false,
                window,
                cx,
                move |this, window, cx| this.edit_property(property, window, cx),
            )
            .relative()
            .w(px(PROPERTIES_W - VALUE_X))
            .children(hint);
        row(property.label(), field)
    }

    /// The column of properties at the right of the Info page.
    pub(super) fn info_properties(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let properties = self.doc_properties();
        let all = self.backstage.info.all;
        let size = self
            .path
            .as_deref()
            .and_then(|p| std::fs::metadata(p).ok())
            .map_or_else(|| "Not saved yet".to_owned(), |meta| shown_size(meta.len()));
        let when = |stamp: &str| {
            if stamp.is_empty() {
                String::new()
            } else {
                comment_time_shown(stamp)
            }
        };
        let shown = if all { &ALL[..] } else { &FIRST[..] };
        let fields: Vec<Div> = shown
            .iter()
            .map(|p| self.property_row(*p, &properties, window, cx))
            .collect();
        let toggle = dialog::button(
            if all {
                "Show Fewer Properties"
            } else {
                "Show All Properties"
            },
            cx,
            |this, _, cx| {
                this.take_property(cx);
                this.backstage.info.editing = None;
                this.backstage.info.all = !this.backstage.info.all;
                cx.notify();
            },
        );
        div()
            .w(px(PROPERTIES_W))
            .flex()
            .flex_none()
            .flex_col()
            .child(heading("Properties"))
            .child(fact("Size", size))
            .children(fields)
            .child(heading("Related Dates").mt(px(tokens::SPACE_16)))
            .child(fact("Last Modified", when(&properties.modified)))
            .child(fact("Created", when(&properties.created)))
            .child(fact("Last Printed", when(&properties.printed)))
            .child(heading("Related People").mt(px(tokens::SPACE_16)))
            .child(self.property_row(DocProperty::Author, &properties, window, cx))
            .child(fact(
                "Last Modified By",
                properties.last_modified_by.clone(),
            ))
            .child(div().mt(px(tokens::SPACE_16)).flex().child(toggle))
    }
}
