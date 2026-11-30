//! `gx-compile::enter`: how a permanent enters the battlefield (CR 614.1c,
//! 614.1d, 614.12) as the face's entry rows (`gx_prog::enter::Entry`).
//!
//! Every `Ability::Enter` of a face folds into one [`Rows`]: tapped, and up
//! to two counter kinds, each a fixed amount or the X its spell was cast
//! with (CR 107.3m). Two entries of one kind and amount form add up; a
//! third counter kind refuses `engine:enter counters`.

use crate::filter::{Refusal, Subtypes};
use crate::routine::counter;
use gx_ir::effect::Counter;
use gx_ir::enter::Entry;
use gx_ir::value::Value;

/// A face's entry rows: tapped, and (counter id, amount, amount is X) pairs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rows {
    /// It enters tapped (CR 614.1d).
    pub tapped: bool,
    /// Up to two counter pairs (CR 122.6); id 0 is an empty pair.
    pub counters: [(u8, u8, bool); 2],
}

impl Rows {
    /// The program record ([`gx_prog::enter::Entry`]).
    pub fn entry(&self) -> gx_prog::enter::Entry {
        use gx_prog::enter::flags;
        let [(i0, n0, x0), (i1, n1, x1)] = self.counters;
        let mut f = 0;
        for (on, bit) in [
            (self.tapped, flags::TAPPED),
            (x0, flags::X0),
            (x1, flags::X1),
        ] {
            if on {
                f |= bit;
            }
        }
        gx_prog::enter::Entry {
            flags: f,
            counters: [(i0, n0), (i1, n1)],
        }
    }
}

/// Compiles the entry `e` into `rows`.
pub fn row(e: &Entry, st: &Subtypes, rows: &mut Rows) -> Result<(), Refusal> {
    let _ = st;
    rows.tapped |= e.tapped;
    for (k, n) in &e.counters {
        let id = match k {
            Counter::PlusOne => counter::PLUS_ONE,
            Counter::MinusOne => counter::MINUS_ONE,
        };
        let (n, x) = match n {
            Value::Fixed(n) => (
                u8::try_from(*n)
                    .ok()
                    .filter(|&n| n > 0)
                    .ok_or("engine:enter counter amount")?,
                false,
            ),
            Value::X => (0, true),
            _ => return Err("engine:enter counter amount".into()),
        };
        add(rows, id, n, x)?;
    }
    Ok(())
}

/// Adds `n` (or X) counters of `id` to the first pair of that id and form,
/// else to the first empty pair.
fn add(rows: &mut Rows, id: u8, n: u8, x: bool) -> Result<(), Refusal> {
    if let Some(p) = rows.counters.iter_mut().find(|p| !x && !p.2 && p.0 == id) {
        p.1 = p.1.checked_add(n).ok_or("engine:enter counter amount")?;
        return Ok(());
    }
    let free = rows
        .counters
        .iter_mut()
        .find(|p| p.0 == 0)
        .ok_or("engine:enter counters")?;
    *free = (id, n, x);
    Ok(())
}
