//! `gx-compile::routine::resolved`: `Expr::TimesResolved` (CR 603.7h): "if
//! this is the second time this ability has resolved this turn".
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md) "Routine compile".
//!
//! A body that reads the count begins with one `RESOLVED rN, #idx` (the op
//! writes this resolution down and sets `rN` to the number of resolutions this
//! turn, this one included); `rN` is held for the whole body, so every
//! comparison of the count reads the same number, however many the body has
//! and whichever branch runs:
//!
//! ```text
//! RESOLVED r0, #idx
//! EQ r1, r0, #2 ; JUMP_IF_NOT r1, next              the "second time" step
//! ```
//!
//! `idx` is the ability's index in its face, for an ability of several events the first one's
//! ([`first_event`]), set by `layout::abilities` while
//! the ability compiles ([`ability`]); a body compiled outside a face's
//! ability, or at an index with no mark, refuses.

use super::Text;
use crate::filter::Refusal;
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::effect::Body;
use std::cell::Cell;

std::thread_local! {
    /// The face index of the ability being compiled, `None` outside one.
    static INDEX: Cell<Option<u8>> = const { Cell::new(None) };
}

/// Holds one ability's face index until dropped.
pub(crate) struct Index(Option<u8>);

impl Drop for Index {
    fn drop(&mut self) {
        INDEX.set(self.0);
    }
}

/// Marks the ability at face index `idx` as the one being compiled.
pub(crate) fn ability(idx: usize) -> Index {
    Index(INDEX.replace(u8::try_from(idx).ok()))
}

/// The face index of the first event of the ability at `idx`: an "or" trigger is one ability with one
/// count, compiled to a trigger with the same body for each of its events, one after another (CR 603.7h).
pub(super) fn first_event(c: &Card, idx: usize) -> usize {
    let body = |i: usize| match c.abilities.get(i) {
        Some(Ability::Triggered { body, .. }) => Some(body),
        _ => None,
    };
    // Wrong compile (scenario mutant): each event has a count of its own.
    if crate::toggle::on("each-event-counts-its-resolutions") {
        return idx;
    }
    let mut at = idx;
    while at > 0 && body(at).is_some() && body(at - 1) == body(at) {
        at -= 1;
    }
    at
}

/// The routine's first line when the body reads the count: `RESOLVED`, its
/// register held (CR 603.7h).
pub(super) fn prologue(b: &Body, t: &mut Text<'_>) -> Result<(), Refusal> {
    if !super::targets::reads_resolved(b) {
        return Ok(());
    }
    let idx = INDEX
        .get()
        .filter(|i| *i < gx_prog::spell::cond::ONCE_TAKEN_N)
        .ok_or_else(|| Refusal::from("engine:resolutions outside a face's ability"))?;
    let r = t.reg()?;
    t.lines.push(format!("RESOLVED r{r}, #{idx}"));
    t.resolved = Some(r);
    Ok(())
}

/// `Expr::TimesActivated` as an operand (CR 602.2, 602.5b): how often the ability on the stack was
/// activated this turn. The cost of the ability counts it (`layout::abilities`), so nothing but the
/// body of an activated ability can ask.
pub(super) fn activated(t: &mut Text<'_>) -> Result<String, Refusal> {
    if !t.activated {
        return Err("engine:activations outside an activated ability".into());
    }
    let r = t.reg()?;
    t.lines.push(format!(
        "GET r{r}, ctx.self, #{}",
        gx_prog::filter::prop::ACTIVATED_THIS_TURN
    ));
    Ok(format!("r{r}"))
}

/// The register holding the count (`Expr::TimesResolved` as an operand).
pub(super) fn read(t: &Text<'_>) -> Result<String, Refusal> {
    t.resolved
        .map(|r| format!("r{r}"))
        .ok_or_else(|| "engine:resolutions outside a face's ability".into())
}
