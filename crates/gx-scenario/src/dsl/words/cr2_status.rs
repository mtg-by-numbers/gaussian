//! `gx-scenario::dsl::words::cr2_status`: the `status` lane's card-table words
//! (suspect, CR 701.60; the Ring tempts you, CR 701.54). `Def::cr2_status`
//! ([`Cr2StatusWords`]) holds what they fill; the engine reads it in
//! `run::engine::program::cr2_status`.

use super::{Def, Problem, Word};
use crate::dsl::Cur;

/// What the `status` lane's words fill in a `def`.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Cr2StatusWords {
    /// `suspect`: the spell suspects its target permanent (CR 701.60a).
    pub suspect: bool,
    /// `unsuspect`: the spell causes its target permanent to no longer be
    /// suspected (CR 701.60a).
    pub unsuspect: bool,
    /// `ring-tempts`: the spell makes the Ring tempt its controller (CR 701.54a).
    pub ring_tempts: bool,
    /// `if-ring-bearer`: gates the def's triggered abilities on the source
    /// being its controller's Ring-bearer (CR 701.54e).
    pub if_ring_bearer: bool,
}

fn suspect(_c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.cr2_status.suspect = true;
    Ok(())
}

fn unsuspect(_c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.cr2_status.unsuspect = true;
    Ok(())
}

fn ring_tempts(_c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.cr2_status.ring_tempts = true;
    Ok(())
}

fn if_ring_bearer(_c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.cr2_status.if_ring_bearer = true;
    Ok(())
}

/// The `status` lane's card-table words.
pub const WORDS: &[Word] = &[
    Word {
        name: "suspect",
        parse: suspect,
        help: "suspect: the spell suspects its target creature until it leaves (CR 701.60a)",
    },
    Word {
        name: "unsuspect",
        parse: unsuspect,
        help: "unsuspect: the spell causes its target permanent to no longer be suspected (CR 701.60a)",
    },
    Word {
        name: "ring-tempts",
        parse: ring_tempts,
        help: "ring-tempts: the Ring tempts the spell's controller (CR 701.54a)",
    },
    Word {
        name: "if-ring-bearer",
        parse: if_ring_bearer,
        help: "if-ring-bearer: gates the def's triggered abilities on the source being your Ring-bearer (CR 701.54e)",
    },
];

/// Trigger event words (`triggered WORD ...`) the `status` lane adds; the
/// engine maps each in `run::engine::program::cr2_status::TRIGGERS`.
pub const TRIGGERS: &[&str] = &["ring-tempts"];

/// The `status` lane's check after the whole `def` line.
pub(crate) fn check(_line: u32, _d: &Def) -> Result<(), Problem> {
    Ok(())
}
