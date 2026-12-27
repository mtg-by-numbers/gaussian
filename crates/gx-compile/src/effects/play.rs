//! `gx-compile::effects::play`: "you may play/cast a card of a set" (CR 608.2g, 608.2d, 118.9).

use super::{
    CAST_ANY, CAST_FACE_FILTER, CAST_FREE, CAST_INSTANT_FACE, CAST_INTO_EXILE, CAST_MAY, CAST_ONE,
    CAST_PERMANENT_FACE, CAST_SORCERY_FACE, emit_skips, filter_ref, patch_skips, set_filter,
};
use crate::filter::Refusal;
use crate::routine::{Compiled, Text};
use gx_ir::filter::{CardType, Filter, ObjSet, Prop, SharedProp};
use gx_ir::value::{Cmp, Value};

/// What a cast of "a spell" asks of the face being cast, and what is left to ask of
/// the card (CR 601.3e, 715.3a, 709.3a).
pub(crate) struct Asked<'a> {
    /// The kind of face, as `CAST`'s flags.
    pub kind: u16,
    /// The most mana value the spell may have ("a spell with mana value 3 or less").
    pub cap: Option<&'a Value>,
    /// A test of the face that neither of these says.
    pub face: Option<Filter>,
    /// The test of the card.
    pub card: Filter,
}

/// The last two operands of `CAST` for what `x` asks of the face, computed before the op.
pub(crate) fn face_operands(
    x: &Asked<'_>,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(u16, String), Refusal> {
    match &x.face {
        Some(f) => Ok((CAST_FACE_FILTER, filter_ref(c, f, t)?)),
        None => Ok((x.kind, face_cap(x.cap, c, t)?)),
    }
}

/// Splits the test `f` of a spell. "An instant or sorcery spell with mana value 3 or
/// less" is a test of the face being cast, so an adventurer creature card whose
/// Adventure is one passes; "a creature spell" is not cast as that Adventure. Beside
/// a test of another kind the card itself has to pass the type too, by the face it
/// shows.
pub(crate) fn spell_asked(f: &Filter) -> Asked<'_> {
    let mut all = Vec::new();
    conjuncts(f, &mut all);
    all.retain(|x| **x != Filter::Card);
    // "A spell that shares a card type with it", "with mana value equal to / less than ...".
    if all.iter().any(|x| only_face(x)) && all.iter().all(|x| only_face(x) || of_types(x)) {
        return Asked {
            kind: 0,
            cap: None,
            face: Some(Filter::AllOf(all.into_iter().cloned().collect())),
            card: Filter::Card,
        };
    }
    let capped = |x: &&Filter| matches!(x, Filter::Compare(Prop::ManaValue, Cmp::Le, _));
    let mut cap = None;
    if all.iter().filter(|x| capped(x)).count() == 1 {
        let at = all.iter().position(capped);
        if let Some(Filter::Compare(_, _, v)) = at.map(|i| all.remove(i)) {
            cap = Some(v);
        }
    }
    let mut kind = all.iter().fold(0, |m, x| m | spell_types(x));
    if kind != 0 && all.iter().all(|x| spell_types(x) != 0) {
        all.clear();
    } else if kind == 0 && all.iter().any(|x| is_permanent(x)) {
        kind = CAST_PERMANENT_FACE;
    }
    let card = match all.as_slice() {
        [] => Filter::Card,
        [one] => (*one).clone(),
        _ => Filter::AllOf(all.into_iter().cloned().collect()),
    };
    Asked {
        kind,
        cap,
        face: None,
        card,
    }
}

/// A test of the spell that `CAST`'s flags and cap do not say.
fn only_face(f: &Filter) -> bool {
    matches!(
        f,
        Filter::SharesWith(SharedProp::CardTypes, _)
            | Filter::Compare(Prop::ManaValue, Cmp::Eq | Cmp::Lt, _)
    )
}

/// A card type, or one of several.
fn of_types(f: &Filter) -> bool {
    spell_types(f) != 0 || is_permanent(f)
}

/// The tests that all have to hold for `f` to hold.
fn conjuncts<'a>(f: &'a Filter, out: &mut Vec<&'a Filter>) {
    match f {
        Filter::AllOf(v) => v.iter().for_each(|x| conjuncts(x, out)),
        _ => out.push(f),
    }
}

/// The flags of "instant", "sorcery" or "instant or sorcery"; 0 for any other test.
fn spell_types(f: &Filter) -> u16 {
    match f {
        Filter::Type(CardType::Instant) => CAST_INSTANT_FACE,
        Filter::Type(CardType::Sorcery) => CAST_SORCERY_FACE,
        Filter::AnyOf(v) if !v.is_empty() && v.iter().all(|x| spell_types(x) != 0) => {
            v.iter().fold(0, |m, x| m | spell_types(x))
        }
        _ => 0,
    }
}

/// A permanent type, or one of several.
fn is_permanent(f: &Filter) -> bool {
    use CardType::{Artifact, Battle, Creature, Enchantment, Land, Planeswalker};
    match f {
        Filter::Type(t) => {
            matches!(
                t,
                Artifact | Battle | Creature | Enchantment | Land | Planeswalker
            )
        }
        Filter::AnyOf(v) => !v.is_empty() && v.iter().all(is_permanent),
        _ => false,
    }
}

/// The operand of `CAST`'s cap for [`Asked::cap`]: `#65535` for none, a constant, or a
/// register with the number, never below 0 (CR 107.1b).
fn face_cap(v: Option<&Value>, c: &mut Compiled, t: &mut Text<'_>) -> Result<String, Refusal> {
    match v {
        None => Ok("#65535".into()),
        Some(Value::Fixed(n)) if (0..0xffff).contains(n) => Ok(format!("#{n}")),
        Some(v) => {
            let a = crate::routine::amount(v, c, t)?;
            let r = t.reg()?;
            t.lines.push(format!("ADD r{r}, {a}, #0"));
            t.lines.push(format!("MAX r{r}, r{r}, #0"));
            Ok(format!("r{r}"))
        }
    }
}

/// The flags of `CAST` that `x` itself says, and `CAST_MAY` when `may`.
pub(crate) fn asked_flags(x: &gx_ir::play::PlayCards, may: bool) -> u16 {
    (u16::from(x.free) * CAST_FREE)
        | (u16::from(may) * CAST_MAY)
        | (u16::from(x.into_exile) * CAST_INTO_EXILE)
}

/// Emits an [`gx_ir::play::PlayCards`] effect (CR 608.2g, 608.2d, 118.9):
/// fills `s0` from the plain zone set with `FOR_EACH_OBJ` + `SET_ADD s0`, then
/// emits `CAST s0, #flags, cap` (the most mana value, `#65535` for any): `CAST_FREE` when `free`, `CAST_ONE` (one
/// card, its caster's choice) or, for a count of any number (`u8::MAX`, CR
/// 107.1c), `CAST_ANY` with its pick list in `s1`, and `CAST_MAY` when `may`
/// (a `May`'s one step).
pub(crate) fn play_cards(
    x: &gx_ir::play::PlayCards,
    may: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let any = x.count == u8::MAX;
    if x.count != 1 && !any {
        return Err("engine:play cards count".into());
    }
    // `CAST_ANY`'s pick list is `s1`: an earlier line's `s1` would be lost.
    let names_s1 = |l: &String| {
        l.split(|ch: char| !ch.is_ascii_alphanumeric())
            .any(|w| w == "s1")
    };
    if any && t.lines.iter().any(names_s1) {
        return Err("engine:play cards beside a set register".into());
    }
    let ObjSet::Zone {
        zone,
        players,
        filter,
    } = &x.set
    else {
        return Err("engine:play cards set".into());
    };
    let asked = spell_asked(filter);
    let (kind, cap) = face_operands(&asked, c, t)?;
    let set = ObjSet::Zone {
        zone: *zone,
        players: *players,
        filter: asked.card,
    };
    let (fl, excluded) = set_filter(&set).map_err(|_| "engine:play cards set".to_owned())?;
    let f = filter_ref(c, &fl, t)?;
    let r = t.reg()?;
    t.lines.push("SET_OP s0, s0, #0".into());
    let head = t.lines.len();
    t.lines.push(String::new());
    let skips = emit_skips(t, r, &excluded)?;
    t.lines.push(format!("SET_ADD s0, r{r}, #0"));
    let nx = t.lines.len();
    t.lines.push(format!("NEXT #{head}"));
    let end = t.lines.len();
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_OBJ r{r}, {f}, #{end}");
    }
    patch_skips(&mut t.lines, &skips, nx);
    let count = if any { CAST_ANY } else { CAST_ONE };
    let flags = asked_flags(x, may) | count | kind;
    if any {
        // Names `s1` so the routine's `regs` byte counts it (`effects::sets`).
        t.lines.push("SET_OP s1, s1, #0".into());
    }
    t.lines.push(format!("CAST s0, #{flags}, {cap}"));
    Ok(())
}
