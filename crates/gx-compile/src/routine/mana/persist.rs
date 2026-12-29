//! `gx-compile::routine::mana::persist`: mana that does not empty as steps end until the cleanup
//! step's end-of-turn stage, or until end of combat (CR 106.4, 500.5, 511.3, 514.2, 611.2a) as
//! routine ops.
//!
//! `Effect::AddManaPersists(inner, EndOfTurn)` compiles `inner`'s production with the class byte
//! `gx_prog::mana_rider::PERSIST_CLASS` (row 127 of the program's mana-unit table, test
//! `PERSISTS`), or for `EndOfCombat` `PERSIST_COMBAT_CLASS` (row 126), in every word: a fixed production is one `ADD_MANA` per type; a choice of one type
//! is a `CHOOSE_VALUE` with one `ADD_MANA` per type. Any restriction inside, or a mana ability,
//! refuses by name. The engine keeps those units through step ends (`gx-core`
//! `control::step::pool`), turns them into plain mana at 514.2, and pays with them last.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::{Compiled, Text};
use crate::filter::{Refusal, RiderKey};
use gx_ir::continuous::Duration;
use gx_ir::effect::Effect;

/// Compiles `inner` as mana that persists for `d` (CR 106.4, 611.2a).
pub(super) fn line(
    inner: &Effect,
    d: Duration,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if !matches!(d, Duration::EndOfTurn | Duration::EndOfCombat) {
        return Err("compile:mana persists duration".into());
    }
    if matches!(
        inner,
        Effect::AddManaMore(_)
            | Effect::AddManaOnly(..)
            | Effect::AddManaRider(_)
            | Effect::AddManaWhenSpent(_)
    ) {
        return Err("compile:mana persists restriction".into());
    }
    let key = RiderKey::Persist(d);
    let class = if crate::toggle::on("mana-persists-plain") {
        0
    } else {
        t.st.rider_class(&key)?
    };
    // Wrong engine: the counted words keep class 0.
    let counted = matches!(
        inner,
        Effect::AddManaCounted { .. } | Effect::AddManaCountedEach { .. }
    );
    let plain = counted && crate::toggle::on("mana-persists-counted-plain");
    super::classed::line(inner, if plain { 0 } else { class }, c, t)?;
    t.st.rider_note(key, None);
    Ok(())
}
