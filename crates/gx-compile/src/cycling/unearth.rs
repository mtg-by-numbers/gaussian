//! `gx-compile::cycling::unearth`: unearth (CR 702.84a) as an ability row its
//! owner's graveyard works.
//!
//! CR 702.84a: "Unearth [cost]" means "[Cost]: Return this card from your
//! graveyard to the battlefield. It gains haste. Exile it at the beginning of
//! the next end step. If it would leave the battlefield, exile it instead of
//! putting it anywhere else. Activate only as a sorcery."
//!
//! `Keyword::Unearth(cost)` becomes one [`AbilityRow`] with `zone`
//! [`GRAVEYARD`](super::GRAVEYARD) (CR 113.6b: it works only there), its
//! mana cost (hybrid and Phyrexian symbols as legs, as equip's), sorcery
//! timing (CR 602.5d) and the routine
//!
//! | Op | Does |
//! |---|---|
//! | `LOAD r0, ctx.self` | the card in the graveyard |
//! | `PUT_ONTO_BATTLEFIELD r0, ctx.controller, #0` | returns it under its owner's control (CR 110.2a); `r0` follows it to the new object (CR 400.7) |
//! | `ADD_EFFECT #0, r0, #0` | it gains haste: one indefinite layer-6 grant on that object (CR 611.2a, 613.1f) |
//! | `UNEARTH r0` | the end-step exile and the leave-the-battlefield redirect (`gx-core::exec::unearth`, `replace::unearth`) |
//!
//! A card that left the graveyard before the ability resolves is a new object
//! (CR 400.7): the put finds no card and the later ops do nothing. The row's
//! effect table holds the haste part; its token table is empty.
//!
//! Every other keyword goes on to [`crate::mech::keyword`]. Each wrong-compile
//! branch sits behind `toggle::on` (scenario mutants, `cr_compile_kw2b`).
//!
//! Cost: compile time only.

use crate::effects;
use crate::filter::{Refusal, Subtypes};
use crate::layout::{AbilityRow, MAX_ABILITIES, Row, pips};
use crate::toggle;
use crate::tokens;
use gx_ir::card::Card;
use gx_ir::change::Change;
use gx_ir::continuous::{Continuous, Duration};
use gx_ir::cost::ManaCost;
use gx_ir::effect::{Body, Effect, Recipient};
use gx_ir::filter::{ObjRef, ObjSet};
use gx_ir::keyword::Keyword;
use gx_prog::spell;

/// The token and effect tables of a face's activated abilities, row-aligned
/// with `Row.abilities` (`layout::abilities`).
pub(crate) type Tables<'a> = (&'a mut Vec<Vec<tokens::Face>>, &'a mut Vec<effects::Table>);

/// Compiles keyword `k` of face `c` into `row`: unearth here, with its
/// tables pushed beside its row; any other keyword by [`crate::mech::keyword`].
pub(crate) fn keyword(
    k: &Keyword,
    c: &Card,
    row: &mut Row,
    st: &Subtypes,
    (ta, ea): Tables<'_>,
) -> Result<(), Refusal> {
    if let Keyword::Encore(m) = k {
        return crate::mech::encore::keyword(m, row, st, (ta, ea));
    }
    // CR 702.141a: encore at a cost that is not plain mana has no printed row (#6278).
    if let Keyword::EncoreCost(_) = k {
        return Err("engine:encore cost".into());
    }
    let Keyword::Unearth(m) = k else {
        return crate::mech::keyword(k.clone(), c, row, st);
    };
    if row.abilities.len() == MAX_ABILITIES {
        return Err("engine:ability count".into());
    }
    row.keywords |= crate::layout::keyword_bit(k.clone());
    let (a, haste) = ability(m, st)?;
    row.abilities.push(a);
    ta.resize(row.abilities.len(), Vec::new());
    ea.resize(row.abilities.len(), Vec::new());
    if let Some(e) = ea.last_mut() {
        *e = haste;
    }
    Ok(())
}

/// The effect table of an unearth row: its one haste grant (CR 702.84a, 613.1f).
pub fn table(st: &Subtypes) -> Result<effects::Table, Refusal> {
    let grant = Continuous {
        duration: Duration::Indefinite,
        changes: vec![Change::GrantKeyword(Keyword::Haste)],
        on: Recipient::Objects(ObjSet::One(ObjRef::Source)),
    };
    effects::table(
        &Body {
            targets: Vec::new(),
            effects: vec![Effect::Continuous(grant)],
            ..Default::default()
        },
        st,
    )
}

/// Unearth that a static gives to cards of a graveyard (CR 702.84a, 113.6b, 613.1f): the printed
/// row, its zone marked [`GRANTED`](super::GRANTED), so the granting card works no such ability itself.
pub(crate) fn granted(
    m: &ManaCost,
    st: &Subtypes,
) -> Result<(AbilityRow, effects::Table), Refusal> {
    let (mut row, table) = ability(m, st)?;
    row.zone |= super::GRANTED;
    Ok((row, table))
}

/// The unearth ability row for cost `m` and its effect table.
fn ability(m: &ManaCost, st: &Subtypes) -> Result<(AbilityRow, effects::Table), Refusal> {
    if m.x > 0 {
        return Err("engine:unearth cost".into());
    }
    // CR 107.4e, 107.4f, 602.2b: each symbol is announced, as any ability's.
    let legs = crate::mech::flex_pips(m)
        .iter()
        .map(|f| spell::Leg {
            kind: spell::leg::FLEX_PIP,
            n: f.pack(),
            filter: gx_prog::filter::Filter::ANY,
        })
        .collect::<Vec<_>>();
    if legs.len() > crate::layout::MAX_FLEX {
        return Err("engine:flex pip in ability cost".into());
    }
    let haste = table(st)?;
    let mut text = String::from("LOAD r0, ctx.self\nPUT_ONTO_BATTLEFIELD r0, ctx.controller, #0\n");
    if !toggle::on("unearth-no-haste") {
        text.push_str("ADD_EFFECT #0, r0, #0\n");
    }
    if !toggle::on("unearth-not-marked") {
        text.push_str("UNEARTH r0\n");
    }
    text.push_str("RET");
    let row = AbilityRow {
        cost: pips(m),
        mana: false,
        ops: crate::routine::assemble_text(&text)?,
        regs: 1,
        sorcery: !toggle::on("unearth-any-time"),
        legs,
        zone: super::GRAVEYARD,
        zero_mana: *m == ManaCost::default(),
        sort: 0,
        ..AbilityRow::default()
    };
    Ok((row, haste))
}
