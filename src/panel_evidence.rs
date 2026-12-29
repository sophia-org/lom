//! Each disposable guest witness includes its newline in the first write.

use std::{fmt, io, io::Write};

pub(crate) fn record(fields: fmt::Arguments<'_>) {
    // Losing the log makes this run inconclusive. Do not interrupt a transfer.
    let _ = emit(&mut io::stderr().lock(), fields);
}

fn emit(output: &mut impl Write, fields: fmt::Arguments<'_>) -> io::Result<()> {
    // Formatting directly into stderr can yield between fields. The lock is
    // local to Lom, while the guest console is shared with Session.
    output.write_all(format!("lom_panel_trial {fields}\n").as_bytes())
}

#[cfg(test)]
#[path = "../tests/support/panel_evidence.rs"]
mod tests;
