//! `gx-scenario::dsl::words::ability::tapped`: the `triggered-tapped-for-mana`
//! word (CR 106.12a, 605.1b, 605.4a).

use super::*;

/// `triggered-tapped-for-mana "ASM"`: a trigger on a permanent its
/// controller taps for colourless mana (CR 106.12a), which is a triggered
/// mana ability and resolves at once (605.1b, 605.4a). The tapped
/// permanent is any (no `this` word), tapped by the ability's controller.
pub(super) fn tapped_for_mana_trigger(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let does = c.string("op assembly")?;
    d.triggered.push(Triggered {
        on: "tapped-for-mana".to_string(),
        this: gx_prog::spell::this::ANY,
        filter: None,
        does,
        ..Triggered::default()
    });
    d.last = Owner::Triggered(d.triggered.len() - 1);
    Ok(())
}
