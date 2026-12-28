//! The printers of Windows. Not compiled for tests.

use winsafe::{EnumPrinters2, GetDefaultPrinter, co};
use zcel_io::raster::{Device, Tile};

use super::gdi::{self, Dc};
use super::{Abilities, Asked, Failure, Job, Mode, Printer, Printers, State};

pub(super) struct Spooler;

/// A printer's settings with what a page asks for, as far as its driver
/// has it.
fn mode(printer: &str, asked: &Asked) -> Result<Mode, Failure> {
    let mut mode = gdi::settings(printer, None)?;
    mode.ask(asked);
    gdi::settings(printer, Some(&mode))
}

impl Printers for Spooler {
    fn list(&self) -> Result<Vec<Printer>, Failure> {
        let which = co::PRINTER_ENUM::LOCAL | co::PRINTER_ENUM::CONNECTIONS;
        // The reason `winsafe` gives is always a wrong parameter; Windows
        // has the true one still.
        let found = EnumPrinters2(which).map_err(|_| gdi::last())?;
        // An error when there is none.
        let default = GetDefaultPrinter().unwrap_or_default();
        let printers = found.iter().filter_map(|p| {
            let name = p.pPrinterName().filter(|name| !name.is_empty())?;
            Some(Printer {
                is_default: name == default,
                state: State::of(p.Status.raw(), p.Attributes.raw()),
                name,
            })
        });
        Ok(printers.collect())
    }

    fn abilities(&self, printer: &str) -> Result<Abilities, Failure> {
        gdi::abilities(printer)
    }

    fn start(&self, printer: &str, title: &str, asked: &Asked) -> Result<Box<dyn Job>, Failure> {
        let mut dc = Dc::of(printer, &mode(printer, asked)?)?;
        dc.start(title)?;
        Ok(Box::new(Sent {
            dc,
            printer: printer.to_owned(),
            asked: *asked,
            is_done: false,
        }))
    }
}

/// A job on its way to a printer.
struct Sent {
    dc: Dc,
    printer: String,
    /// What the settings of the context were asked for.
    asked: Asked,
    is_done: bool,
}

impl Job for Sent {
    fn page(&mut self, asked: &Asked) -> Result<Device, Failure> {
        if self.asked != *asked {
            self.dc.reset(&mode(&self.printer, asked)?)?;
            self.asked = *asked;
        }
        self.dc.start_page()?;
        Ok(self.dc.device())
    }

    fn tile(&mut self, tile: &Tile) -> Result<(), Failure> {
        self.dc.draw(tile)
    }

    fn end_page(&mut self) -> Result<(), Failure> {
        self.dc.end_page()
    }

    fn end(mut self: Box<Self>) -> Result<(), Failure> {
        // One that would not end is taken back.
        self.dc.end()?;
        self.is_done = true;
        Ok(())
    }
}

impl Drop for Sent {
    fn drop(&mut self) {
        if !self.is_done {
            self.dc.take_back();
        }
    }
}
