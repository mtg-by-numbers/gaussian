//! `gx-compile::effects::play`: "you may play/cast a card of a set" (CR 608.2g, 608.2d, 118.9).

use super::{
    CAST_ANY, CAST_FACE_FILTER, CAST_FREE, CAST_INSTANT_FACE, CAST_INTO_EXILE, CAST_MAY, CAST_ONE,
    CAST_PERMANENT_FACE, CAST_SORCERY_FACE, filter_ref,
};
use crate::filter::Refusal;
use crate::routine::{Compiled, Text};
use gx_ir::filter::{CardType, Filter, ObjSet, Prop, SharedProp};
use gx_ir::play::PlayCards;
use gx_ir::value::{Cmp, Value};

/// What a cast of "a spell" asks of the face being cast, and what is left to ask of
/// the card (CR 601.3e, 715.3a, 709.3a).
struct Asked<'a> {
    /// The kind of face, as `CAST`'s flags.
    kind: u16,
    /// The most mana value the spell may have ("a spell with mana value 3 or less").
    cap: Option<&'a Value>,
    /// A test of the face that neither of these says.
    face: Option<Filter>,
    /// The test of the card.
    card: Filter,
}

/// The last two operands of `CAST` for what `x` asks of the face, computed before the op.
fn face_operands(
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
fn spell_asked(f: &Filter) -> Asked<'_> {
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

/// Refuses the tests of a spell's type that [`spell_asked`] would leave to the card, whose types are
/// its front face's: an instant or sorcery beside the zone of the card, one type of both kinds, and
/// a type the spell may not have. The face being cast has to be asked (CR 601.3e, 709.3a, 712.8c).
fn by_card(f: &Filter) -> Result<(), Refusal> {
    let mut all = Vec::new();
    conjuncts(f, &mut all);
    let typed = all.iter().any(|x| spell_types(x) != 0);
    if typed && all.iter().any(|x| matches!(x, Filter::Zone(_))) {
        return Err("engine:spell type beside a zone".into());
    }
    for x in all {
        match x {
            Filter::AnyOf(v)
                if v.iter().any(|x| spell_types(x) != 0) && v.iter().any(is_permanent) =>
            {
                return Err("engine:spell type of either kind".into());
            }
            Filter::Not(n) if matches!(&**n, Filter::Type(t) if *t != CardType::Land) => {
                return Err("engine:spell not of a type".into());
            }
            _ => {}
        }
    }
    Ok(())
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
pub(crate) fn asked_flags(x: &PlayCards, may: bool) -> u16 {
    (u16::from(x.free) * CAST_FREE)
        | (u16::from(may) * CAST_MAY)
        | (u16::from(x.into_exile) * CAST_INTO_EXILE)
}

/// Emits a [`gx_ir::play::PlayCards`] of the cards of a zone, of those exiled with the source or of
/// the top of a library (CR 608.2g, 607.2a): [`cast_among`] of the cards that pass.
pub(crate) fn play_cards(
    x: &PlayCards,
    may: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let linked = crate::routine::linked::picked(&x.set);
    let f = match (&linked, &x.set) {
        (Some((_, rest)), _) => rest,
        (None, ObjSet::Zone { filter, .. }) => filter,
        (None, ObjSet::Top(_)) => &Filter::Any,
        _ => return Err("engine:play cards set".into()),
    };
    cast_among(x, may, f, c, t, |card, reg, c, t| {
        let mut set = x.set.clone();
        if let ObjSet::Zone { filter, .. } = &mut set {
            *filter = match linked {
                Some((link, _)) => match card {
                    Filter::Any | Filter::Card => Filter::ExiledWith { link },
                    _ => Filter::AllOf(vec![Filter::ExiledWith { link }, card.clone()]),
                },
                None => card.clone(),
            };
        }
        crate::routine::mill_this_way::collect_into(&set, reg, c, t)
    })
}

/// The cast of one or more of the cards `gather` puts into a set register, given the test of the
/// card in `f` and the register: `CAST sN, #flags, cap` (the most mana value, `#65535` for any) with
/// `CAST_FREE` when `free`, `CAST_ONE` (one card, its caster's choice; "up to two" is asked twice)
/// or, for any number (`u8::MAX`, CR 107.1c), `CAST_ANY` with its pick list in the register after,
/// and `CAST_MAY` when `may`.
pub(crate) fn cast_among(
    x: &PlayCards,
    may: bool,
    f: &Filter,
    c: &mut Compiled,
    t: &mut Text<'_>,
    gather: impl Fn(&Filter, u8, &mut Compiled, &mut Text<'_>) -> Result<(), Refusal>,
) -> Result<(), Refusal> {
    use crate::routine::sacrifice::{free_pair, free_set};
    let any = x.count == u8::MAX;
    if x.count == 0 || x.count > 4 && !any {
        return Err("engine:play cards count".into());
    }
    let pick = if any {
        free_pair(t, "play cards")?
    } else {
        free_set(t, "play cards")?
    };
    by_card(f)?;
    let asked = spell_asked(f);
    let (kind, cap) = face_operands(&asked, c, t)?;
    let (count, times) = if any {
        (CAST_ANY, 1)
    } else {
        (CAST_ONE, x.count)
    };
    let flags = asked_flags(x, may) | count | kind;
    // `CAST_ONE` empties the register, so each is asked of what is still there.
    for _ in 0..times {
        t.lines.push(format!("SET_OP s{pick}, s{pick}, #0"));
        gather(&asked.card, pick, c, t)?;
        if any {
            // Names the pick list, so the routine's set count holds it.
            t.lines.push(format!("SET_OP s{0}, s{0}, #0", pick + 1));
        }
        t.lines.push(format!("CAST s{pick}, #{flags}, {cap}"));
    }
    Ok(())
}
