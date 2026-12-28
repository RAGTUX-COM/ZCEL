//! A password to open the workbook: Encrypt with Password (File > Info >
//! Protect Workbook), and the password asked for when a file that has one
//! is opened. The encryption itself is `zcel_io`'s; the dialogs are
//! `protection.rs`'s.
//!
//! The passwords stay in the window that needs them to save, and in the
//! others on the same book: they are in no setting, no list and no
//! recovery copy, which is itself encrypted under them.

use std::path::{Path, PathBuf};

use gpui::{Context, Window, actions};
use zcel_io::{MAX_PASSWORD, Password, SaveOptions};

use super::Workbook;
use super::document::{Notice, file_name};
use super::protection::Kind;

actions!(zcel, [EncryptWithPassword]);

/// The passwords of a workbook. They differ from when Encrypt with
/// Password changes the first until the workbook is saved.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Keys {
    /// What the next save encrypts the workbook under.
    pub next: Option<Password>,
    /// What opens the file, or the template, the workbook came from.
    pub file: Option<Password>,
}

impl Keys {
    /// How a save writes the workbook.
    pub(super) fn save_options(&self, utf8_bom: bool) -> SaveOptions {
        SaveOptions {
            utf8_bom,
            password: self.next.clone(),
            source_password: self.file.clone(),
        }
    }

    /// How a recovery copy is written. Until a save takes the password off
    /// the file, what is kept of the workbook is not to be read without it
    /// either.
    pub(super) fn recovery_options(&self) -> SaveOptions {
        SaveOptions {
            password: self.next.clone().or_else(|| self.file.clone()),
            ..self.save_options(false)
        }
    }
}

/// What a password is asked for, and done with it once given.
#[derive(Debug, Clone)]
pub(super) enum Asked {
    /// Opening the file at `path`: itself, or a workbook made from it, or
    /// unsaved changes to `restoring`'s file.
    Open {
        path: PathBuf,
        from_template: bool,
        restoring: Option<(Option<PathBuf>, PathBuf)>,
    },
    /// Saving to `to`, which needs what the workbook's own file holds.
    Save { to: PathBuf, file: PathBuf },
}

impl Asked {
    /// The name the dialog gives the file.
    pub(super) fn name(&self) -> String {
        match self {
            Self::Open {
                restoring: Some((original, _)),
                ..
            } => original
                .as_deref()
                .map_or_else(|| "Untitled".to_owned(), file_name),
            Self::Open { path, .. } => file_name(path),
            Self::Save { file, .. } => file_name(file),
        }
    }

    /// What the dialog says besides, where the name does not say it all.
    pub(super) fn detail(&self) -> Option<&'static str> {
        match self {
            Self::Open { restoring, .. } => restoring
                .is_some()
                .then_some("zcel kept unsaved changes to it, under the same password."),
            Self::Save { .. } => {
                Some("Saving keeps what the file holds, which needs its password.")
            }
        }
    }
}

impl Workbook {
    /// The file whose password the window is asking for, to open it.
    pub(super) fn asking_to_open(&self) -> Option<&Path> {
        match &self.asked {
            Some(Asked::Open { path, .. }) => Some(path),
            _ => None,
        }
    }

    /// Asks for a password, saying so when the one given was `wrong`.
    pub(super) fn ask_password(
        &mut self,
        asked: Asked,
        wrong: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = asked.name();
        self.notice = None;
        self.asked = Some(asked);
        if !self.open_protection_saying(Kind::Password, wrong, window, cx) {
            self.asked = None;
            self.notice = Some(Notice::error(format!("{name} is protected by a password.")));
        }
    }

    /// The password asked for was given: goes on with what needs it.
    pub(super) fn password_given(
        &mut self,
        password: Option<Password>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.asked.take() {
            Some(Asked::Open {
                path,
                from_template,
                restoring,
            }) => {
                self.from_template = from_template;
                self.restoring = restoring;
                self.load_encrypted(path, password, window, cx);
            }
            Some(Asked::Save { to, .. }) => {
                self.keys.file = password;
                self.save_to(to, window, cx).detach();
            }
            None => {}
        }
    }

    /// The dialog was closed without a password.
    pub(super) fn password_refused(&mut self) {
        self.read_only_anyway = None;
        let Some(asked) = self.asked.take() else {
            return;
        };
        let name = asked.name();
        self.notice = Some(Notice::info(match asked {
            Asked::Open {
                restoring: Some(_), ..
            } => format!(
                "Did not recover the unsaved changes to {name}. zcel asks again when it next \
                 starts."
            ),
            Asked::Open { .. } => format!("Did not open {name}."),
            Asked::Save { .. } => format!("Did not save. {name} needs its password."),
        }));
    }

    /// Whether a password opens the workbook, once it is saved.
    pub(super) fn is_encrypted(&self) -> bool {
        self.keys.next.is_some()
    }

    /// Encrypts the workbook under `password` from the next save on, or
    /// with an empty one no longer. As in Excel this is a change to save
    /// and not one to undo.
    pub(super) fn set_password(
        &mut self,
        password: Option<Password>,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let long = |p: &Password| p.reveal().encode_utf16().count() > MAX_PASSWORD;
        if password.as_ref().is_some_and(long) {
            return Err(format!(
                "A password can have up to {MAX_PASSWORD} characters."
            ));
        }
        if self.keys.next == password {
            return Ok(());
        }
        // The next save would take the signatures, which nobody agreed to.
        if self.state.is_signed() {
            return Err(crate::state::SIGNED.to_owned());
        }
        self.notice = Some(Notice::info(match &password {
            Some(_) => "A password will open this workbook once it is saved.",
            None => "This workbook will open without a password once it is saved.",
        }));
        self.keys.next = password;
        self.state.mark_changed();
        self.rewrite_recovery(cx);
        self.sync_siblings(cx);
        Ok(())
    }
}

#[cfg(test)]
mod tests;
