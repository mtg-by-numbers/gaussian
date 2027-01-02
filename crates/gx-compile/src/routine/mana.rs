//! `gx-compile::routine::mana`: mana with a restriction on how it is spent (CR 106.6) as routine ops.
//!
//! A restricted unit is an `ADD_MANA` whose constant word carries the
//! unit's restriction class (the key's low byte, `gx_state::event::mana::key`):
//! [`class`] codes a `gx_ir::mana::Only`, by card type in the byte itself (1 to
//! 63) or as a row of the program's `mana_only` table (`64 + k`). The
//! routine's constants are the `adds` pairs (type and amount, always class
//! 0, as `gx-bench` `real.rs` words them) and then the raw `words`, whose
//! first index is the final count of `adds`, known only when
//! `routine::compile` assembles the text. Its placeholder pass resolves
//! `k@F<off>` to the constant operand `k<base + off>`, so a restricted word
//! names its own constant. One dummy `(type, 0)` pair goes into `adds` per
//! word so the ability is a mana ability (`layout.rs`: a mana ability has
//! `adds`). The program's `has_restricted_mana` (`gx-bench` `real/mana.rs`)
//! and `mana_only` (`real.rs`, `Subtypes::mana_only`) and the
//! engine's `admit` (`gx-core` `control/admit.rs`) read the word.

mod among;
pub(crate) mod class;
mod classed;
mod different;
mod each;
mod persist;

pub(crate) use class::spells;

use super::{Compiled, Text};
use crate::filter::{Refusal, RiderKey};
use gx_ir::effect::{Destination, Effect, Mana};
use gx_ir::filter::{ObjSet, PlayerRef};
use gx_ir::mana::{Gives, ManaMore, Mark};
use gx_ir::players::{ForEach, Seats};
use gx_ir::value::Value;

/// The five colours in W U B R G order (CR 105.1).
const FIVE: [Mana; 5] = [Mana::W, Mana::U, Mana::B, Mana::R, Mana::G];
/// The unit key's attribute nibble: the unit may pay generic pips
/// (`gx_state::event::mana::GENERIC`).
const GENERIC: u16 = 2;
/// The attribute nibble's `gx_state::event::mana::OF_TYPE` bit: the class byte is
/// the rank of the creature type the source chose, which `ADD_MANA` fills in.
const OF_TYPE: u16 = 4;
/// `gx_state::event::mana::OF_TYPE_ABILITY`: the unit also pays an ability of a creature of that type.
const OF_TYPE_ABILITY: u16 = 8;

/// Whether a constant `word` is mana of the type its source chose (CR 106.6, 607.2d).
pub(crate) fn of_chosen_type(word: u32) -> bool {
    (word >> 12) as u16 & (OF_TYPE | OF_TYPE_ABILITY) != 0
}

/// Compiles mana limited to creature spells of the type its source chose (CR 106.6,
/// 205.3m), and maybe to abilities of creatures of it (`attr`, the nibble [`class::chosen`] says): one
/// `ADD_MANA` per type whose word has the class byte 1 `ADD_MANA` replaces with the rank
/// of the chosen type.
fn chosen_line(x: &ManaMore, attr: u16, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if x.mana
        .iter()
        .any(|&(m, n)| n == 0 || matches!(m, Mana::Any | Mana::Chosen))
    {
        return Err("compile:mana chosen type".into());
    }
    for &(m, n) in &x.mana {
        let ty = m as u8;
        let off = c.words.len();
        c.words
            .push(u32::from(1 | u16::from(ty) << 8 | attr << 12) | u32::from(n) << 16);
        c.adds.push((ty, 0));
        t.lines
            .push(format!("ADD_MANA {}, k@F{off}", t.mana_seat()));
    }
    Ok(())
}

/// Compiles a restricted production `x` into `t`: one `ADD_MANA` per type,
/// each naming a raw word of the production's class (CR 106.6).
pub(super) fn line(x: &ManaMore, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if let Some(only) = &x.only
        && let Some(attr) = class::chosen(only, t.st)?
    {
        return chosen_line(x, attr, c, t);
    }
    let any_units = x.mana.iter().filter(|(m, _)| *m == Mana::Any).count();
    // One mana of any colour is split into one ability per colour first
    // (`routine::mana_choices`, CR 605.1a): left here, it is of no mana ability.
    // Multiple `(Mana::Any, 1)` entries are per-unit choices ("in any
    // combination of colours") compiled via `CHOOSE_VALUE` below.
    if any_units >= 1
        && (x.mana.len() != any_units || any_units > 1 && x.mana.iter().any(|&(_, n)| n != 1))
    {
        return Err("compile:mana any colour outside a mana ability".into());
    }
    let class = class::of(x.only.as_ref(), t.st)?;
    if let [(Mana::Any, n)] = x.mana[..] {
        // One colour for all of it, chosen as the effect resolves (CR 106.1, 608.2d).
        return classed::pick(&FIVE, n, class, None, c, t);
    }
    if any_units > 1 {
        return each_unit(any_units, class, c, t);
    }
    for &(m, n) in &x.mana {
        let ty = m as u8;
        let key = u16::from(class) | u16::from(ty) << 8 | GENERIC << 12;
        let off = c.words.len();
        c.words.push(u32::from(key) | u32::from(n) << 16);
        c.adds.push((ty, 0));
        t.lines
            .push(format!("ADD_MANA {}, k@F{off}", t.mana_seat()));
    }
    Ok(())
}

/// Compiles `x`, 2 or 3 units of different colours under its restriction
/// (CR 106.1, 106.6): the picks of `different`, each word of the class `x`'s
/// uses code. Mana of a chosen creature type, or units other than one of any
/// colour each, is refused by name.
fn different_more(x: &ManaMore, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let n = u8::try_from(x.mana.len()).unwrap_or(0);
    let chosen = match &x.only {
        Some(only) => class::chosen(only, t.st)?.is_some(),
        None => false,
    };
    if chosen || !(2..=3).contains(&n) || x.mana.iter().any(|&u| u != (Mana::Any, 1)) {
        return Err("compile:mana different colours restricted".into());
    }
    let class = class::of(x.only.as_ref(), t.st)?;
    different::line(n, class, c, t)
}

/// Compiles `made`, mana that does something to a spell it is spent on (CR 106.6): each word's class is the mark's row
/// of the program's table (`Subtypes::rider_class`).
fn marked(made: &Effect, mark: &Mark, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let key = RiderKey::Mark(mark.clone());
    classed::line(made, t.st.rider_class(&key)?, c, t)?;
    // The trigger of one is noted with its place among the granted ones (`effects::table_with`).
    if !matches!(mark.gives, Gives::Trigger(_)) {
        t.st.rider_note(key, None);
    }
    Ok(())
}

/// Compiles `units` independent choices of 1 mana of any of the five colours
/// with restriction `class` (0 for unrestricted) via `CHOOSE_VALUE` (CR 106.1,
/// 605.3b).
fn each_unit(units: usize, class: u8, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let d = t.reg()?;
    let e = t.reg()?;
    let mut offs = [0usize; 5];
    for (i, &m) in FIVE.iter().enumerate() {
        let ty = m as u8;
        let key = u16::from(class) | u16::from(ty) << 8 | GENERIC << 12;
        offs[i] = c.words.len();
        c.words.push(u32::from(key) | (1u32 << 16));
        c.adds.push((ty, 0));
    }
    for _ in 0..units {
        t.lines.push(format!(
            "CHOOSE_VALUE r{d}, #{}, {}",
            gx_prog::op::OPTION_BASE + 5,
            t.mana_seat()
        ));
        let mut ends = Vec::with_capacity(4);
        for (i, &off) in offs.iter().enumerate() {
            let last = i + 1 == 5;
            let skip = (!last).then(|| {
                t.lines.push(format!("EQ r{e}, r{d}, #{i}"));
                let at = t.pc();
                t.lines.push(String::new());
                at
            });
            t.lines
                .push(format!("ADD_MANA {}, k@F{off}", t.mana_seat()));
            if let Some(at) = skip {
                let end_jump = t.pc();
                t.lines.push(String::new());
                ends.push(end_jump);
                let next = t.pc();
                t.lines[at] = format!("JUMP_IF_NOT r{e}, #{next}");
            }
        }
        let end = t.pc();
        for at in ends {
            t.lines[at] = format!("JUMP #{end}");
        }
    }
    Ok(())
}

/// The most units one `ADD_MANA` word carries (its amount is one byte).
const MOST: u16 = 255;

/// Compiles `per` mana of type `m` for each of `count`, the count read when
/// the ability runs (CR 106.4, 605.3b): the word is the type's unrestricted
/// word with no units plus the units shifted into the amount byte, so a count
/// of 0 is a word of no units, which adds nothing (CR 106.5). A count over
/// 255 units adds 255: the word's one byte (`gx_state::event::mana::word`).
pub(super) fn counted(
    m: Mana,
    per: u8,
    count: &Value,
    class: u8,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    // One colour for the whole count, outside a mana ability (a mana ability
    // is split into one ability per colour first, `routine::mana_choices`,
    // CR 605.1a): chosen as the effect resolves (CR 608.2d).
    if m == Mana::Any {
        return counted_pick(per, count, class, c, t);
    }
    let n = super::amount(count, c, t)?;
    let ty = m as u8;
    let (base, shift) = (c.words.len(), c.words.len() + 1);
    c.words
        .push(u32::from(class) | u32::from(u16::from(ty) << 8 | GENERIC << 12));
    c.words.push(1 << 16);
    c.adds.push((ty, 0));
    let w = t.reg()?;
    t.lines.push(format!("MUL r{w}, {n}, #{per}"));
    // CR 107.1b: a number below 0 (a negative power) is 0, so no mana.
    t.lines.push(format!("MAX r{w}, r{w}, #0"));
    t.lines.push(format!("MIN r{w}, r{w}, #{MOST}"));
    t.lines.push(format!("MUL r{w}, r{w}, k@F{shift}"));
    t.lines.push(format!("ADD r{w}, r{w}, k@F{base}"));
    t.lines.push(format!("ADD_MANA {}, r{w}", t.mana_seat()));
    Ok(())
}

/// Compiles `per` mana of one colour for each of `count`, the colour chosen once
/// as the effect resolves (CR 106.1, 608.2d): the count's amount is computed as
/// in [`counted`], then `CHOOSE_VALUE` poses one option per colour in W U B R G
/// order and each arm adds that colour's word with the amount.
fn counted_pick(
    per: u8,
    count: &Value,
    class: u8,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let n = super::amount(count, c, t)?;
    let shift = c.words.len();
    c.words.push(1 << 16);
    let mut bases = [0usize; 5];
    for (b, &m) in bases.iter_mut().zip(&FIVE) {
        let ty = m as u8;
        *b = c.words.len();
        c.words
            .push(u32::from(class) | u32::from(u16::from(ty) << 8 | GENERIC << 12));
        c.adds.push((ty, 0));
    }
    let (w, d, e, u) = (t.reg()?, t.reg()?, t.reg()?, t.reg()?);
    t.lines.push(format!("MUL r{w}, {n}, #{per}"));
    // CR 107.1b: a number below 0 (a negative power) is 0, so no mana.
    t.lines.push(format!("MAX r{w}, r{w}, #0"));
    t.lines.push(format!("MIN r{w}, r{w}, #{MOST}"));
    t.lines.push(format!("MUL r{w}, r{w}, k@F{shift}"));
    t.lines.push(format!(
        "CHOOSE_VALUE r{d}, #{}, {}",
        gx_prog::op::OPTION_BASE + 5,
        t.mana_seat()
    ));
    let mut ends = Vec::with_capacity(4);
    for (i, &base) in bases.iter().enumerate() {
        let skip = (i + 1 < FIVE.len()).then(|| {
            t.lines.push(format!("EQ r{e}, r{d}, #{i}"));
            let at = t.pc();
            t.lines.push(String::new());
            at
        });
        t.lines.push(format!("ADD r{u}, r{w}, k@F{base}"));
        t.lines.push(format!("ADD_MANA {}, r{u}", t.mana_seat()));
        if let Some(at) = skip {
            ends.push(t.pc());
            t.lines.push(String::new());
            let next = t.pc();
            t.lines[at] = format!("JUMP_IF_NOT r{e}, #{next}");
        }
    }
    let end = t.pc();
    for at in ends {
        t.lines[at] = format!("JUMP #{end}");
    }
    Ok(())
}

/// Whether an activated ability with `cost` and `body` is a mana ability (CR 605.1a): it
/// doesn't require a target, it could add mana when it resolves, it isn't a loyalty ability,
/// and neither its cost nor its effect moves a card to or from a library. Asked once by the
/// routine compiler, not guessed beside each effect.
pub(crate) fn is_mana_ability(b: &gx_ir::effect::Body, cost: &gx_ir::cost::Cost) -> bool {
    use gx_ir::cost::CostPart;
    use gx_ir::library::Library;
    if crate::toggle::on("ability-without-stack") {
        return b.targets.is_empty();
    }
    let all = crate::walk::all(&b.effects);
    let adds = all.iter().any(|e| is_line(e));
    let loyalty = cost
        .parts
        .iter()
        .any(|p| matches!(p, CostPart::Loyalty(_) | CostPart::LoyaltyX));
    // Cards looked at or revealed stay in the library (CR 701.20b): a later move of them leaves it.
    let shown = all.iter().any(|e| match e {
        Effect::LookAtTop { .. } => true,
        Effect::Library(l) => matches!(
            **l,
            Library::RevealTops { .. } | Library::RevealMatching { .. }
        ),
        _ => false,
    });
    let moves = cost_moves_library(cost) || all.iter().any(|e| moves_library(e, shown));
    b.targets.is_empty() && adds && !loyalty && !moves
}

/// Whether `e`, its nested effects aside, could move a card to or from a library (CR 605.1a). An
/// order changed within a library (a shuffle, a scry, a clash) moves none to or from it. `shown`:
/// the body looks at or reveals cards that stay in a library, which a set it moved names.
fn moves_library(e: &Effect, shown: bool) -> bool {
    use gx_ir::effect::{ChooseActKind, KeywordAct};
    use gx_ir::library::{Chosen, Dest, Library, Rest};
    let of = |s: &ObjSet| {
        of_library(s) || shown && matches!(s, ObjSet::Moved(_) | ObjSet::MovedWhere(..))
    };
    let moved = |s: &ObjSet, to: Destination| of(s) != to.is_library();
    match e {
        Effect::Draw(..) | Effect::DrawUpTo { .. } | Effect::Mill(..) | Effect::Explore(_) => true,
        Effect::KeywordAct(a) => {
            matches!(**a, KeywordAct::Connive(..) | KeywordAct::Manifest { .. })
        }
        Effect::Library(l) => match &**l {
            Library::Shuffle(_)
            | Library::ShuffleIfSearched(_)
            | Library::Scry(..)
            | Library::PutFoundOnTop(_)
            | Library::RevealFound(_)
            | Library::RevealTops { .. }
            | Library::RevealMatching { .. }
            | Library::RevealAtRandom { .. }
            | Library::MayPlayUntil { .. }
            | Library::MayPlayLinked { .. } => false,
            Library::Put { from, to, .. } => {
                let out = matches!(from, Chosen::Set(s) if of(s));
                out != matches!(to, Dest::Zone(d) if d.is_library())
            }
            Library::PutAttacking { from, .. } => matches!(from, Chosen::Set(s) if of(s)),
            Library::LookOther { to, rest, .. } => {
                let stays = matches!(
                    rest,
                    Rest::Top | Rest::Bottom | Rest::BottomChosen | Rest::MayBottom | Rest::Stay
                );
                !to.is_library() || !stays
            }
            _ => true,
        },
        Effect::Move(s, d) => moved(s, *d),
        Effect::ChooseMove { set, to, .. } => moved(set, *to),
        Effect::Counter(_, to) | Effect::CounterWhen { to, .. } => to.is_library(),
        Effect::ChooseCards(c) => c.to.is_some_and(|d| moved(&c.set, d)),
        Effect::ChooseCardsTogether(v) => v.iter().any(|c| c.to.is_some_and(|d| moved(&c.set, d))),
        Effect::ChooseAct(c) => matches!(c.act, ChooseActKind::Move(d) if moved(&c.set, d)),
        Effect::ChooseRest(c) => {
            matches!(c.act, ChooseActKind::Move(d) if moved(&c.pick, d) || moved(&c.rest, d))
        }
        Effect::PutOntoBattlefieldWithCounters { set, .. }
        | Effect::PutAttached { set, .. }
        | Effect::PutWithCounter { set, .. } => of(set),
        Effect::PlayCards(p) => of(&p.set),
        Effect::Pay(p) | Effect::PayMust(p) => cost_moves_library(&p.cost),
        Effect::PayBy(p) => cost_moves_library(&p.pay.cost),
        Effect::Kept(_, e) | Effect::Unpreventable(e) => moves_library(e, shown),
        _ => false,
    }
}

/// Whether `s` is cards of a library.
fn of_library(s: &ObjSet) -> bool {
    match s {
        ObjSet::Top(t) => t.zone == gx_ir::filter::Zone::Library,
        ObjSet::Union(v) => v.iter().any(of_library),
        ObjSet::Without(a, _) => of_library(a),
        _ => super::dest::set_reads_library(s),
    }
}

fn part_moves_library(p: &gx_ir::cost::CostPart) -> bool {
    use gx_ir::cost::CostPart;
    match p {
        CostPart::Move { set, to, .. } | CostPart::MoveAll { set, to } => {
            of_library(set) != to.is_library()
        }
        CostPart::OneOf(opts) => opts.iter().any(cost_moves_library),
        CostPart::Announced { part, .. } | CostPart::Together { part, .. } => {
            part_moves_library(part)
        }
        _ => false,
    }
}

fn cost_moves_library(cost: &gx_ir::cost::Cost) -> bool {
    cost.parts.iter().any(part_moves_library)
}

/// Whether `e` is a mana-producing effect [`line_of`] compiles.
pub(super) fn is_line(e: &Effect) -> bool {
    matches!(
        e,
        Effect::AddManaChoice { .. }
            | Effect::AddMana(_)
            | Effect::AddManaMore(_)
            | Effect::AddManaCounted { .. }
            | Effect::AddManaCountedEach { .. }
            | Effect::AddManaDifferent(_)
            | Effect::AddManaEachColour(_)
            | Effect::AddManaDifferentMore(_)
            | Effect::AddManaPersists(..)
            | Effect::AddManaOnly(..)
            | Effect::AddManaMarked(..)
            | Effect::AddManaFor(..)
            | Effect::AddManaOfTap
    )
}

/// The constant mana that `x` adds for every player alike, where it does no more (CR 106.4).
pub(crate) fn for_each(x: &ForEach) -> Option<&Effect> {
    let [Effect::AddManaFor(PlayerRef::Bound(b), made)] = &x.body[..] else {
        return None;
    };
    (x.seats == Seats::All && *b == x.binding && matches!(**made, Effect::AddMana(_)))
        .then_some(&**made)
}

/// Compiles "each player adds" ([`for_each`]) as the controller's own mana and a loop over the others: a payment reads
/// the first and passes the second over (CR 106.4, 605.3b). The pools fill at once, whoever is first.
pub(super) fn each_player(
    x: &ForEach,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<bool, Refusal> {
    let Some(made) = for_each(x) else {
        return Ok(false);
    };
    line_of(made, c, t)?;
    let others = ForEach {
        seats: Seats::Opponents,
        ..x.clone()
    };
    super::players::line(&others, c, t)?;
    Ok(true)
}

/// Mana-producing effects (CR 106.1, 106.3, 106.6).
pub(super) fn line_of(e: &Effect, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    match e {
        Effect::AddManaChoice { .. } => super::flow::mana_pick(e, c, t)?,
        Effect::AddMana(list) => super::add_mana(list, c, t),
        Effect::AddManaMore(x) => line(x, c, t)?,
        Effect::AddManaMarked(made, mark) => marked(made, mark, c, t)?,
        Effect::AddManaCounted {
            mana: m,
            per,
            count,
        } => counted(*m, *per, count, 0, c, t)?,
        Effect::AddManaCountedEach { colours, count } => each::line(colours, count, 0, c, t)?,
        Effect::AddManaEachColour(set) => among::line(set, c, t)?,
        Effect::AddManaDifferent(n) => different::line(*n, 0, c, t)?,
        Effect::AddManaDifferentMore(x) => different_more(x, c, t)?,
        Effect::AddManaPersists(inner, d) => persist::line(inner, *d, c, t)?,
        Effect::AddManaOnly(made, only) => {
            if class::chosen(only, t.st)?.is_some() {
                return Err("compile:mana chosen type".into());
            }
            classed::line(made, class::of(Some(only), t.st)?, c, t)?;
        }
        // CR 106.4: that player's pool, and that player's choice of the type.
        Effect::AddManaOfTap => classed::of_tap(c, t)?,
        Effect::AddManaFor(who, made) => {
            let to = super::value::player(who, t)?;
            t.mana_to = (!crate::toggle::on("mana-for-the-controller")).then_some(to);
            let done = line_of(made, c, t);
            t.mana_to = None;
            done?;
        }
        _ => return Err("compile:not a mana line".into()),
    }
    Ok(())
}
