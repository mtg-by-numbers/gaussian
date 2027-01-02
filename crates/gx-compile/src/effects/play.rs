//! `gx-compile::effects::play`: "you may play/cast a card of a set" (CR 608.2g, 608.2d, 118.9).

use super::{
    CAST_ANY, CAST_ANY_TYPE, CAST_BY, CAST_EXILE_FILTER, CAST_FACE_FILTER, CAST_FREE,
    CAST_INSTANT_FACE, CAST_INTO_EXILE, CAST_MAY, CAST_ONE, CAST_PERMANENT_FACE, CAST_PLAY,
    CAST_SORCERY_FACE, filter_ref,
};
use crate::filter::Refusal;
use crate::routine::{Compiled, Text};
use gx_ir::filter::{CardType, Filter, ObjSet, PlayerRef, Prop, SharedProp, Zone};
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

/// The last two operands of `CAST` for what `x` asks of the face, computed before the op. `exiled` is the test
/// of the spells it exiles, whose words stand behind those of the filter of the face.
fn face_operands(
    x: &Asked<'_>,
    exiled: Option<&Filter>,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(u16, String), Refusal> {
    if let Some(f) = exiled {
        if x.cap.is_some() {
            return Err("engine:play cards set".into());
        }
        let face = filter_ref(c, x.face.as_ref().unwrap_or(&Filter::Any), t)?;
        filter_ref(c, f, t)?;
        return Ok((x.kind | CAST_FACE_FILTER | CAST_EXILE_FILTER, face));
    }
    match &x.face {
        Some(f) => Ok((CAST_FACE_FILTER, filter_ref(c, f, t)?)),
        None => Ok((x.kind, face_cap(x.cap, c, t)?)),
    }
}

/// What the filter `f` of the cards of `x` asks: of the spell to cast ([`spell_asked`]), or, of cards
/// that are copied first, of the card alone (CR 707.12).
fn asked_of<'a>(x: &PlayCards, f: &'a Filter) -> Asked<'a> {
    if x.copies.is_none() {
        return spell_asked(f);
    }
    Asked {
        kind: 0,
        cap: None,
        face: None,
        card: f.clone(),
    }
}

/// Puts the copies that `x` casts in the place of the cards of set register `reg` (CR 707.12).
pub(crate) fn copy_cards(
    x: &PlayCards,
    reg: u8,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let Some(n) = &x.copies else {
        return Ok(());
    };
    let n = crate::routine::amount(n, c, t)?;
    t.lines
        .push(format!("COPY_CARD s{reg}, {n}, ctx.controller"));
    Ok(())
}

/// [`gx_ir::effect::KeywordAct::CastKeptCard`]: a copy, made in exile, of the card whose number the
/// trigger's row carries, which its controller may cast without paying its mana cost (CR 702.192a,
/// 707.12). A copy that is not cast ceases to exist (CR 704.5e).
pub(crate) fn cast_kept_card(t: &mut Text<'_>) -> Result<(), Refusal> {
    let s = crate::routine::sacrifice::free_set(t, "cast kept card")?;
    t.lines.push(format!("SET_OP s{s}, s{s}, #0"));
    t.lines
        .push(format!("COPY_OF_CARD s{s}, ctx.event_n, ctx.controller"));
    // Wrong compile (scenario mutant, CR 702.192a): the copy has to be paid for.
    let free = if crate::toggle::on("paradigm-copy-is-paid-for") {
        0
    } else {
        CAST_FREE
    };
    t.lines.push(format!(
        "CAST s{s}, #{}, #65535",
        free | CAST_MAY | CAST_ONE
    ));
    Ok(())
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
    // Where the card is says nothing of the spell.
    let zone = all.iter().position(|x| matches!(x, Filter::Zone(_)));
    let zone = zone.map(|i| all.remove(i));
    let capped = |x: &&Filter| matches!(x, Filter::Compare(Prop::ManaValue, Cmp::Le, _));
    // "A spell that shares a card type with it", "with mana value equal to / less than ...", "a
    // noncreature spell", "a creature or sorcery spell".
    if all.iter().any(|x| only_face(x))
        && all.iter().all(|x| only_face(x) || of_types(x) || capped(x))
    {
        return Asked {
            kind: 0,
            cap: None,
            face: Some(Filter::AllOf(all.into_iter().cloned().collect())),
            card: zone.cloned().unwrap_or(Filter::Card),
        };
    }
    let mut cap = None;
    if all.iter().filter(|x| capped(x)).count() == 1 {
        let at = all.iter().position(capped);
        if let Some(Filter::Compare(_, _, v)) = at.map(|i| all.remove(i)) {
            cap = Some(v);
        }
    }
    let mut kind = all.iter().fold(0, |m, x| m | spell_types(x));
    // Wrong compile (scenario mutant, CR 601.3e): the card is asked.
    let of_card = crate::toggle::on("cast-type-asked-of-the-card");
    if of_card {
        kind = 0;
    } else if kind != 0 && all.iter().all(|x| spell_types(x) != 0) {
        all.clear();
    } else if kind == 0 && all.iter().any(|x| is_permanent(x)) {
        kind = CAST_PERMANENT_FACE;
    }
    all.extend(zone);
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

/// A test of the spell that `CAST`'s flags and cap do not say: a list of types of both kinds, a
/// type the spell may not have, or a subtype is asked of the face being cast, not of the front face its card
/// shows (CR 601.3e, 709.3a, 712.8c). "Nonland" says nothing of a spell.
fn only_face(f: &Filter) -> bool {
    match f {
        Filter::SharesWith(SharedProp::CardTypes, _)
        | Filter::Compare(Prop::ManaValue, Cmp::Eq | Cmp::Lt, _) => true,
        // CR 709.3a, 716.3a: "mana value 1 or 2" is that of the half or the Adventure too.
        Filter::AnyOf(v) if !v.is_empty() && v.iter().all(of_value) => true,
        Filter::Not(n) if matches!(**n, Filter::Type(CardType::Land)) => false,
        // Wrong compile (scenario mutant, CR 601.3e): the card is asked.
        _ => printed(f) && !of_types(f) && !crate::toggle::on("cast-type-asked-of-the-card"),
    }
}

/// A test of the mana value alone.
fn of_value(f: &Filter) -> bool {
    matches!(f, Filter::Compare(Prop::ManaValue, ..))
}

/// A test of the printed card types and subtypes alone.
fn printed(f: &Filter) -> bool {
    match f {
        Filter::Type(_) | Filter::Subtype(_) => true,
        Filter::Not(n) => printed(n),
        Filter::AnyOf(v) | Filter::AllOf(v) => v.iter().all(printed),
        _ => false,
    }
}

/// A card type, or one of several.
fn of_types(f: &Filter) -> bool {
    spell_types(f) != 0 || is_permanent(f)
}

/// The tests that all have to hold for `f` to hold.
pub(crate) fn conjuncts<'a>(f: &'a Filter, out: &mut Vec<&'a Filter>) {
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
fn flags(x: &PlayCards, may: bool) -> u16 {
    (u16::from(x.free) * CAST_FREE)
        | (u16::from(may) * CAST_MAY)
        // Wrong compile (scenario mutant, CR 305.2): "play" is read as "cast", and no land is offered.
        | (u16::from(x.plays && !crate::toggle::on("play-one-of-them-casts")) * CAST_PLAY)
        | (u16::from(x.into_exile.is_some()) * CAST_INTO_EXILE)
        | (u16::from(x.any_mana_type) * CAST_ANY_TYPE)
}

/// The test of the spells that the cast `x` exiles, where it is not all of them.
pub(crate) fn exiles_some(x: &PlayCards) -> Option<&Filter> {
    // Wrong compile (scenario mutant, CR 614.1a): every spell cast this way is exiled.
    let all = crate::toggle::on("cast-exiles-every-spell");
    x.into_exile.as_ref().filter(|f| **f != Filter::Any && !all)
}

/// [`flags`] of a cast of one card the text names, which has no test of the spells it exiles.
pub(crate) fn asked_flags(x: &PlayCards, may: bool) -> Result<u16, Refusal> {
    match exiles_some(x) {
        Some(_) => Err("engine:play cards set".into()),
        None if x.plays => Err("engine:play cards action".into()),
        None => Ok(flags(x, may)),
    }
}

/// The flag and operand `c` of a `CAST` of `x` whose cap or filter is `cap`: the player the text
/// names casts and is asked in the controller's place (CR 608.2d, 608.2g). `c` holds one of the two.
/// Without `may` they cast "if able", and a cost they refuse to make mana for leaves the card uncast
/// (CR 118.3c): not built for another player. Or `c` is the permission whose cost is paid rather than the mana
/// cost (CR 118.9), of the one card its controller casts.
pub(crate) fn cast_by(
    x: &PlayCards,
    may: bool,
    cap: String,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(u16, String), Refusal> {
    if let Some(cost) = &x.instead {
        if x.by != PlayerRef::You || x.free || x.any_mana_type || x.count != 1 || cap != NO_CAP {
            return Err("engine:play cards for another cost".into());
        }
        let row = gx_prog::side::Permit {
            price: gx_prog::side::price::COST,
            cost: crate::casting::record_of(cost, t.st)?,
            ..gx_prog::side::Permit::PLAIN
        };
        let i = crate::routine::cast_permit::made(row, c)?;
        return Ok((super::CAST_FOR_COST, format!("#{i}")));
    }
    if x.by == PlayerRef::You {
        return Ok((0, cap));
    }
    if !may {
        return Err("engine:forced cast of another player".into());
    }
    if cap != NO_CAP || x.copies.is_some() {
        return Err("engine:play cards actor".into());
    }
    Ok((CAST_BY, crate::routine::player(&x.by, t)?))
}

/// `CAST`'s `c` operand with no cap.
pub(crate) const NO_CAP: &str = "#65535";

/// Emits a [`gx_ir::play::PlayCards`] of the cards of a zone, of those exiled with the source, of
/// the top of a library or of several targets (CR 608.2g, 607.2a): [`cast_among`] of the cards that pass.
pub(crate) fn play_cards(
    x: &PlayCards,
    may: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let linked = crate::routine::linked::picked(&x.set);
    let both;
    let f = match (&linked, &x.set) {
        (Some((_, rest)), _) => rest,
        (None, ObjSet::Zone { filter, .. }) => filter,
        (None, ObjSet::Top(top)) => match &x.spell_filter {
            None => &top.filter,
            Some(f) if top.filter == Filter::Any => f,
            Some(f) => {
                both = Filter::AllOf(vec![top.filter.clone(), f.clone()]);
                &both
            }
        },
        (None, ObjSet::Without(..) | ObjSet::Held) => {
            x.spell_filter.as_ref().unwrap_or(&Filter::Any)
        }
        (None, ObjSet::EventGroupWhere(f)) if matches!(**f, Filter::Zone(Zone::Graveyard)) => {
            x.spell_filter.as_ref().unwrap_or(&Filter::Any)
        }
        // The targets of one word, each of them a card the text names: a target that is no longer legal is
        // none of them (CR 608.2b).
        (None, s @ ObjSet::Union(_))
            if x.spell_filter.is_none() && crate::routine::members::target_union(s).is_some() =>
        {
            &Filter::Any
        }
        _ => return Err("engine:play cards set".into()),
    };
    cast_among(x, may, f, c, t, |card, reg, c, t| {
        if let ObjSet::Without(all, those) = &x.set {
            return crate::routine::each_obj::without_into(all, those, reg, c, t);
        }
        if let ObjSet::EventGroupWhere(zone_f) = &x.set {
            return collect_event_group_where(zone_f, reg, c, t);
        }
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
        // Wrong compile (scenario mutant, CR 608.2c): only the first two places of the word are read.
        if let ObjSet::Union(places) = &mut set
            && crate::toggle::on("cast-of-targets-reads-the-first")
        {
            places.truncate(2);
        }
        crate::routine::mill_this_way::collect_into(&set, reg, c, t)
    })
}

/// Collects each member of the resolving trigger's event group that satisfies `f`
/// (e.g. `Filter::Zone(Zone::Graveyard)` for a discarded card still in a graveyard,
/// CR 701.9a, 400.7) into set register `reg`.
fn collect_event_group_where(
    f: &Filter,
    reg: u8,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    // Wrong compile (scenario mutant, CR 701.9a): ignores the zone check, so a
    // discarded card replaced to exile is still offered to be cast.
    if crate::toggle::on("discard-cast-ignores-graveyard") {
        return crate::routine::mill_this_way::collect_into(&ObjSet::EventGroup, reg, c, t);
    }
    let mark = t.next;
    let group = crate::routine::event_group_filter_ref(c);
    let flt = filter_ref(c, f, t)?;
    let (o, yes) = (t.reg()?, t.reg()?);
    let head = t.lines.len();
    t.lines.push(String::new());
    t.lines.push(format!("TEST r{yes}, {flt}, r{o}"));
    let skip = t.lines.len();
    t.lines.push(String::new());
    t.lines.push(format!("SET_ADD s{reg}, r{o}, #0"));
    let next = t.lines.len();
    t.lines.push(format!("NEXT #{head}"));
    let end = t.lines.len();
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_OBJ r{o}, {group}, #{end}");
    }
    if let Some(l) = t.lines.get_mut(skip) {
        *l = format!("JUMP_IF_NOT r{yes}, #{next}");
    }
    t.release(mark, c);
    Ok(())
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
    // Two casts out of one lot of copies would copy the cards twice.
    if x.count == 0 || x.count > 4 && !any || x.count != 1 && !any && x.copies.is_some() {
        return Err("engine:play cards count".into());
    }
    let pick = if any {
        free_pair(t, "play cards")?
    } else {
        free_set(t, "play cards")?
    };
    let asked = asked_of(x, f);
    let (kind, cap) = face_operands(&asked, exiles_some(x), c, t)?;
    if kind != 0 && x.instead.is_some() {
        return Err("engine:play cards for another cost".into());
    }
    let (by, cap) = cast_by(x, may, cap, c, t)?;
    // Scoped wrong compile (CR 702.60a): at most one of the cards is cast.
    let (count, times) = if any && crate::toggle::on("ripple-casts-one") {
        (CAST_ONE, 1)
    } else if any {
        (CAST_ANY, 1)
    } else {
        (CAST_ONE, x.count)
    };
    let flags = flags(x, may) | count | kind | by;
    // `CAST_ONE` empties the register, so each is asked of what is still there.
    for _ in 0..times {
        t.lines.push(format!("SET_OP s{pick}, s{pick}, #0"));
        gather(&asked.card, pick, c, t)?;
        copy_cards(x, pick, c, t)?;
        if any {
            // Names the pick list, so the routine's set count holds it.
            t.lines.push(format!("SET_OP s{0}, s{0}, #0", pick + 1));
        }
        t.lines.push(format!("CAST s{pick}, #{flags}, {cap}"));
    }
    Ok(())
}
