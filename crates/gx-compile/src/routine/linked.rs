//! `gx-compile::routine::linked`: the cards a source's ability linked in exile
//! (CR 607.1, 607.2a).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `Move(Zone { Exile, filter: ExiledWith { link } }, d)`, `d` a zone | `LINKED_SET s0, #link`; `MOVE_SET s0, #zone, #0` | 607.2a |
//! | `Move(One(Target(i)), Exile)` on a face that holds such a reader, or a static with `LinkedCreatureCard(link)` | `EXILE ri`; `LINK ri, #link` | 607.2a |
//! | `ChooseCards { You, Zone { Exile, filter: ExiledWith { link } or AllOf[f.., ExiledWith { link }] }, n, to }` ([`picked`]) | `LINKED_SET sP, #link`; `CHOOSE_HAND rP, #f, rK` (set mode); the move or the put (`put_from_hand`) | 607.2a, 608.2d |
//! | the same on a face that exiles cards face down which nobody may look at | `CHOOSE_RANDOM rP, #0, rK` in the pick's place (`AMONG` mode) | 406.4 |
//! | `PlayCards { set }` of such a set (`effects::play`) | `LINKED_SET sP, #link`; those that pass into `sN`; `CAST sN` | 607.2a, 608.2g |
//! | a `MOVE_SET sN, #exile` of chosen objects, a pick list or a single-object optional payment, on such a face ([`moved`], [`moved_paid`]) | after it, `LINK r, #link` for each object of `sN` (`FOR_EACH_IN`) | 607.2a, 607.3 |
//!
//! The link id is the one the face's first reader names ([`face`]): every
//! exile of a target, chosen objects or an optional single-object payment on that face writes it. The IR does not say
//! which ability is the linking one; the front kind that does is left (CR
//! 607.2a), so the writer is the whole face's. `Filter::ExiledWith` as a test of
//! one object (a count, a total, a target filter) is the atom `EXILED_WITH`
//! ([`exiled_with`]), which asks the same rows of the ability's source; a static's
//! scope refuses it.

use std::cell::Cell;

use gx_ir::ability::{Ability, ActCond, Repl};
use gx_ir::card::Card;
use gx_ir::change::Change;
use gx_ir::cost::CostPart;
use gx_ir::effect::{Body, Counter, Destination, Effect, ExiledGain};
use gx_ir::filter::{Filter, ObjRef, ObjSet, Zone};
use gx_ir::library::Library;
use gx_ir::statics::StaticCond;

pub(crate) mod partner;

use super::{Compiled, Text};
use crate::count::amount::link_of;
use crate::filter::{Lit, Refusal, Subtypes};
use gx_ir::casting::Casting;
use gx_ir::value::{Cmp, Value};
use gx_prog::count::{
    COUNT_YARD, EXT_SUPERTYPES, REL_HOST, SET_BATTLEFIELD, SET_LOYALTY, SET_NON_LINKED, SET_OTHER,
    SET_OTHER_NAME, SET_P1P1, SET_SOURCE, SET_SUPERS_SHIFT, SET_TOP_LIBRARY, amount_linked,
    amount_of, set_arg, set_link,
};
use gx_prog::filter::{atom, cmp};
use gx_prog::keyword_set::{COUNTER_SHIFT, LINKED};

/// The low byte of `MOVE_SET`'s zone operand for exile (`gx-core::exec::codes`).
pub(super) const EXILE: u16 = 5;

thread_local! {
    /// The link the face being compiled reads, set by [`face`].
    static FACE: Cell<Option<u8>> = const { Cell::new(None) };
    /// Whether an ability of the face being compiled asks for the tokens created with it (CR 607.2c), set by
    /// [`face`].
    static CREATED: Cell<bool> = const { Cell::new(false) };
    /// Whether the face being compiled picks among its linked cards at random ([`blind`]), set by [`face`].
    static BLIND: Cell<bool> = const { Cell::new(false) };
    /// The printed paragraph of the ability being compiled (CR 603.11), `0`
    /// when none is recorded: the paragraph's own link id, in place of the
    /// face's, for every link that ability reads or writes ([`mapped`]).
    static PARA: Cell<u8> = const { Cell::new(0) };
    /// Whether the face being compiled is the back of a card with craft ([`crafted`]).
    static CRAFTED: Cell<bool> = const { Cell::new(false) };
}

/// Holds [`CRAFTED`] until dropped.
pub(crate) struct Crafted(bool);

impl Drop for Crafted {
    fn drop(&mut self) {
        CRAFTED.set(self.0);
    }
}

/// Says that the face compiled while the guard lives is the back of a card with craft, or is not: the cards it
/// reads as exiled with it are those exiled to craft it (CR 702.167c).
pub(crate) fn crafted(is: bool) -> Crafted {
    Crafted(CRAFTED.replace(is))
}

/// Whether the face being compiled is the back of a card with craft.
pub(crate) fn is_crafted() -> bool {
    CRAFTED.get()
}

/// Holds one ability's paragraph link until dropped.
pub(crate) struct Paragraph {
    face: Option<u8>,
    para: u8,
    /// The ability's face index, for its resolution count (CR 603.7h).
    _index: super::resolved::Index,
}

impl Drop for Paragraph {
    fn drop(&mut self) {
        FACE.set(self.face);
        PARA.set(self.para);
    }
}

/// Marks ability `idx` of `c` as compiled inside its printed paragraph (CR
/// 603.11, 607.2h): the paragraph's number is its link id, written by the
/// paragraph's exiles when one of its abilities reads a link, and read by
/// the abilities of that paragraph only, once two paragraphs of the face
/// each read one ([`split`]). An ability with no paragraph recorded keeps the
/// face's link.
pub(crate) fn paragraph(c: &Card, idx: usize, st: &Subtypes) -> Paragraph {
    let held = Paragraph {
        face: FACE.get(),
        para: PARA.get(),
        _index: super::resolved::ability(super::resolved::first_event(c, idx)),
    };
    let p = c.paragraph(idx);
    if p != 0 && split(c, st) && !crate::toggle::on("paragraph-link-is-face-wide") {
        let own = (0..c.abilities.len()).filter(|&j| c.paragraph(j) == p);
        PARA.set(p);
        FACE.set(card_link(own.map(|j| &c.abilities[j]), st).map(|_| p));
    }
    held
}

/// Whether the face has two paragraphs that each read a link: with one, every
/// link of the face is that paragraph's and nothing tells it from the
/// face's (CR 607.2h), so the face keeps its one link.
fn split(c: &Card, st: &Subtypes) -> bool {
    // CR 702.167c: every ability of a crafted face reads the one link of its materials.
    if is_crafted() {
        return false;
    }
    let mut seen: Vec<u8> = Vec::new();
    for (i, a) in c.abilities.iter().enumerate() {
        let p = c.paragraph(i);
        if p != 0 && !seen.contains(&p) && card_link(core::iter::once(a), st).is_some() {
            seen.push(p);
        }
    }
    seen.len() > 1
}

/// A static row of the ability being compiled, its links read as its
/// paragraph's (CR 603.11).
pub(crate) fn remap_static(r: &mut crate::statics::StaticRow) {
    use crate::statics::{Op, cond};
    if r.cond == cond::LINKED_CREATURE_CARD {
        r.arg.1 = mapped(r.arg.1);
    }
    for p in &mut r.parts {
        match &mut p.op {
            Op::SetPtLinked(n) | Op::AddTypesLinked(n) => *n = mapped(*n),
            Op::GrantActivatedOf(a) if *a & SET_NON_LINKED == 0 => {
                *a = set_arg(*a as u16, mapped(set_link(*a)));
            }
            Op::GrantKeywordsOf(a) if *a & LINKED != 0 => {
                let link = mapped((*a >> COUNTER_SHIFT) as u8);
                *a = *a & !(0xFF << COUNTER_SHIFT) | u64::from(link) << COUNTER_SHIFT;
            }
            Op::ModPtCount(a)
            | Op::SetPtCount(a)
            | Op::SetPowerCount(a)
            | Op::SetToughnessCount(a)
            | Op::SetBasePtCount(a, _)
                if amount_linked(amount_of(*a)) =>
            {
                *a = *a & !0xFF | u64::from(mapped(*a as u8));
            }
            _ => {}
        }
    }
}

/// The link id `n` as the ability being compiled sees it: its paragraph's
/// when it has one (CR 603.11), that of the materials on a crafted face (CR 702.167c), else `n`.
pub(super) fn mapped(n: u8) -> u8 {
    match PARA.get() {
        _ if is_crafted() => gx_prog::enter::CRAFTED_WITH_LINK,
        0 => n,
        p => p,
    }
}

/// Holds the face's link until dropped, then restores the previous one.
pub(crate) struct Face {
    link: Option<u8>,
    created: bool,
    blind: bool,
    /// Dropped with the guard: restores the partner name ([`partner`]).
    _partner: partner::Held,
}

impl Drop for Face {
    fn drop(&mut self) {
        FACE.set(self.link);
        CREATED.set(self.created);
        BLIND.set(self.blind);
    }
}

/// Marks `c`'s first linked-exile reader's link as the face's, for the
/// exiles compiled while the guard lives.
pub(crate) fn face(c: &Card, st: &Subtypes) -> Result<Face, Refusal> {
    let blind = blind(c)?;
    refuse_delved(c)?;
    refuse_activated(c, st)?;
    Ok(Face {
        link: FACE.replace(card_link(c.abilities.iter(), st)),
        created: CREATED.replace(
            c.abilities
                .iter()
                .filter_map(body)
                .any(super::targets::asks_created),
        ),
        blind: BLIND.replace(blind),
        _partner: partner::hold(c),
    })
}

/// The body of a spell, an activated or a triggered ability.
fn body(a: &Ability) -> Option<&Body> {
    match a {
        Ability::Spell(b)
        | Ability::Activated { body: b, .. }
        | Ability::Triggered { body: b, .. } => Some(b),
        _ => None,
    }
}

/// Whether a pick among the linked cards is made at random (CR 406.4): the face exiles cards face down that
/// no player may look at. Where each of them may be looked at, by the ability that exiles it or by a static
/// ability (CR 406.3), the pick is a choice; a face that has both kinds is refused, and so is a card to play
/// that nobody may look at (CR 406.3b).
fn blind(c: &Card) -> Result<bool, Refusal> {
    let hides = |e: &Effect| match e {
        Effect::Library(l) => matches!(**l, Library::ExileTopFaceDown { .. }),
        Effect::ChooseCards(x) => x.to == Some(Destination::ExileFaceDown),
        _ => false,
    };
    let plays = |e: &Effect| matches!(e, Effect::PlayCards(x) if picked(&x.set).is_some());
    let picks = |e: &Effect| matches!(e, Effect::ChooseCards(x) if picked(&x.set).is_some());
    let shows = |e: &Effect| matches!(e, Effect::ExiledGains(_, ExiledGain::Look));
    let shown = |a: &Ability| matches!(a, Ability::Static(s) if s.changes.iter().any(|c| matches!(c, Change::LookExiled(_))));
    let bodies = || {
        let all = c.abilities.iter().filter_map(body);
        all.map(|b| crate::walk::all(&b.effects))
    };
    let any = |f: &dyn Fn(&Effect) -> bool| bodies().any(|b| b.into_iter().any(f));
    if !any(&|e| plays(e) || picks(e)) || c.abilities.iter().any(shown) {
        return Ok(false);
    }
    let (mut seen, mut unseen) = (false, false);
    for b in bodies().filter(|b| b.iter().any(|e| hides(e))) {
        let look = b.into_iter().any(shows);
        seen |= look;
        unseen |= !look;
    }
    if unseen && (seen || any(&plays)) {
        return Err("engine:pick among cards exiled face down".into());
    }
    // Wrong compile (scenario mutant, CR 406.4): the player sees the cards and chooses one.
    Ok(unseen && !crate::toggle::on("unseen-card-is-chosen"))
}

/// Whether the face being compiled picks among its linked cards at random ([`blind`]).
pub(super) fn picks_blind() -> bool {
    BLIND.get()
}

/// Refuses the keywords of the cards exiled with an object that has delve (CR 607.2a, 702.66a): those are the
/// cards exiled as it was cast, and a cost writes no link.
fn refuse_delved(c: &Card) -> Result<(), Refusal> {
    let delve = |a: &Ability| matches!(a, Ability::Casting(c) if matches!(**c, Casting::Delve));
    let reads = |a: &Ability| {
        let Ability::Static(s) = a else { return false };
        (s.changes.iter())
            .any(|c| matches!(c, Change::GainKeywordsOf(of) if picked(&of.set).is_some()))
    };
    if c.abilities.iter().any(delve) && c.abilities.iter().any(reads) {
        return Err("engine:linked exile of a payment".into());
    }
    Ok(())
}

/// Refuses an activated ability whose cost exiles other objects on a face that reads the cards exiled with it
/// (CR 607.2a, 602.2b): a cost writes no link.
fn refuse_activated(c: &Card, st: &Subtypes) -> Result<(), Refusal> {
    let others = |p: &CostPart| match p {
        CostPart::Move { set, to, .. } | CostPart::MoveAll { set, to } => {
            *to == Destination::Exile && *set != ObjSet::One(ObjRef::Source)
        }
        _ => false,
    };
    let exiles =
        |a: &Ability| matches!(a, Ability::Activated { cost, .. } if cost.parts.iter().any(others));
    let asked = |a: &Ability| body(a).is_some_and(super::targets::asks_exiled);
    let reads = card_link(c.abilities.iter(), st).is_some() || c.abilities.iter().any(asked);
    if c.abilities.iter().any(exiles) && reads {
        return Err("engine:linked exile of a payment".into());
    }
    Ok(())
}

/// Refuses a `PAY_COST` payment that exiles beside a reader of "the exiled card"
/// (CR 607.2a): single-object optional exile payments compile through `pay_chosen`
/// and link their move ([`moved_paid`]); any payment that falls through to
/// `PAY_COST` writes no link and stays refused.
pub(super) fn refuse_paid_exile(parts: &[CostPart]) -> Result<(), Refusal> {
    let exiles = |p: &CostPart| {
        matches!(
            p,
            CostPart::Move {
                to: Destination::Exile,
                ..
            }
        )
    };
    if face_link().is_some() && parts.iter().any(exiles) {
        return Err("engine:linked exile of a payment".into());
    }
    Ok(())
}

/// The link that every exile of the face being compiled writes, `None` where none of its abilities reads "the exiled
/// card" (CR 607.2a).
pub(crate) fn written() -> Option<u8> {
    face_link().map(mapped)
}

/// Refuses an exile that writes no link on a face that reads "the exiled card" (CR 607.2a): one until the source
/// leaves.
pub(super) fn refuse_unlinked(what: &str) -> Result<(), Refusal> {
    match face_link() {
        Some(_) => Err(format!("engine:linked exile of {what}")),
        None => Ok(()),
    }
}

/// Runs `f`, which compiles an exile whose link a text behind it writes
/// ([`ExiledGain::Linked`](gx_ir::effect::ExiledGain::Linked)): it is not refused for having none.
pub(crate) fn linked_behind<T>(f: impl FnOnce() -> T) -> T {
    let was = FACE.replace(None);
    let r = f();
    FACE.set(was);
    r
}

/// Refuses an ability `a` that a permanent enters with and that reads the cards exiled with it (CR 607.2a, 702.138d):
/// those are the cards exiled for the cost it was cast for, and a cost writes no link.
pub(crate) fn refuse_given(a: &Ability, st: &Subtypes) -> Result<(), Refusal> {
    match card_link(core::iter::once(a), st) {
        Some(_) => Err("engine:linked exile of a payment".into()),
        None => Ok(()),
    }
}

/// The link of the face currently being compiled, when it holds a reader.
pub(crate) fn face_link() -> Option<u8> {
    FACE.get()
}

fn card_link<'a>(abilities: impl Iterator<Item = &'a Ability>, st: &Subtypes) -> Option<u8> {
    abilities.into_iter().find_map(|a| {
        // CR 607.2a, 611.3a: a static that reads the link ("as long as a card
        // exiled with this is a creature card") makes the face's exile the writer.
        if let Ability::Static(s) = a
            && let Some(
                StaticCond::LinkedCreatureCard(n)
                | StaticCond::LinkedTypes { link: n, .. }
                | StaticCond::LinkedAtLeast { link: n, .. },
            ) = s.cond
        {
            return Some(n);
        }
        // CR 607.2a: so does an activated ability whose choice of a colour reads the linked cards.
        if let Ability::Activated { limits, .. } = a
            && let Some(ActCond::ColourAmong {
                filter: Filter::ExiledWith { link },
                ..
            }) = limits.cond
        {
            return Some(link);
        }
        // CR 607.2a, 613.1f: so does one that gives the abilities of the cards exiled with it.
        if let Ability::Static(s) = a {
            return s.changes.iter().find_map(|c| match c {
                Change::GainActivatedOf(of) => picked(of).map(|p| p.0),
                Change::GainKeywordsOf(of) => picked(&of.set).map(|p| p.0),
                // CR 607.2a, 601.3: and one that lets a player play those cards.
                Change::PlayFromExile { cards, .. } | Change::LookExiled(cards) => {
                    picked(cards).map(|p| p.0)
                }
                // CR 607.2a, 613.4: and one whose size is worked out from those cards.
                c => link_of(c, st),
            });
        }
        // CR 607.2a, 601.3: and a ban on spells that share a name with them.
        if let Ability::Replacement(Repl::CantCast { spells, .. }) = a
            && let Filter::SharesWithSet(_, set) = spells
        {
            return picked(set).map(|p| p.0);
        }
        // CR 607.2a: and a trigger whose event asks about them.
        if let Ability::Triggered { event, .. } = a
            && let Some(n) = crate::layout::heard(event, st).and_then(super::targets::linked_in)
        {
            return Some(n);
        }
        let body = body(a)?;
        let play = |e: &Effect| match e {
            // CR 607.2a: the first link, for a face without a reader of its own.
            Effect::PlayGrant(x) if super::cast_permit::reads_exiler(&x.play) => Some(0),
            Effect::Library(b) => match **b {
                Library::MayPlayLinked { link, .. } => Some(link),
                _ => None,
            },
            Effect::SeatAbility(x) => match &x.ability {
                Ability::Static(s) => s.changes.iter().find_map(|c| match c {
                    Change::PlayFromExile { cards, .. } | Change::LookExiled(cards) => {
                        picked(cards).map(|p| p.0)
                    }
                    _ => None,
                }),
                _ => None,
            },
            _ => None,
        };
        let all = crate::walk::all(&body.effects);
        super::targets::linked(body).or_else(|| all.into_iter().find_map(play))
    })
}

/// The word of the cards or permanents whose activated or loyalty abilities an object has
/// (CR 113.10, 606.2, 613.1f).
pub(crate) fn set_word(of: &ObjSet, loyalty: bool, st: &Subtypes) -> Result<u64, Refusal> {
    const YARD: u64 = 0xFFFF | 3 << 16 | COUNT_YARD | 0xFFFF << 32;
    let no = || Err("engine:activated abilities of this set".to_owned());
    let flag = if loyalty { SET_LOYALTY } else { 0 };
    if loyalty {
        return match of {
            ObjSet::One(ObjRef::Source) => Ok(SET_LOYALTY | SET_SOURCE),
            ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                filter,
            } => battlefield_set_word(filter, st).map(|w| w | SET_LOYALTY | SET_BATTLEFIELD),
            _ => no(),
        };
    }
    if let ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter,
    } = of
    {
        return battlefield_set_word(filter, st).map(|w| w | SET_BATTLEFIELD);
    }
    if let ObjSet::Top(t) = of {
        let one = t.n == Value::Fixed(1) && t.player == gx_ir::filter::PlayerRef::You;
        return if one { Ok(SET_TOP_LIBRARY) } else { no() };
    }
    let word = |s: ObjSet| crate::count::arg(&Value::Count(Box::new(s)), st);
    if let Some((link, rest)) = picked(of) {
        // The rest of the filter is read as a graveyard's is; only its types have room.
        let yard = ObjSet::Zone {
            zone: Zone::Graveyard,
            players: None,
            filter: rest,
        };
        return match word(yard) {
            Some(w) if w & !(0xFFFF | COUNT_YARD) == 0 => Ok(set_arg(w as u16, link) | flag),
            _ => no(),
        };
    }
    match word(of.clone()) {
        Some(w) if w & COUNT_YARD != 0 && w & !YARD == 0 && w & REL_HOST != REL_HOST => {
            Ok(w | flag)
        }
        _ => no(),
    }
}

/// Encodes a battlefield permanent filter (`Planeswalker & Not(Source)`, etc.) for `GrantActivatedOf`.
fn battlefield_set_word(filter: &Filter, st: &Subtypes) -> Result<u64, Refusal> {
    let mut asks = Vec::new();
    crate::effects::play::conjuncts(filter, &mut asks);
    let mut other = 0u64;
    let mut kept = Vec::new();
    for f in asks {
        if matches!(f, Filter::Not(inner) if **inner == Filter::SameObject(ObjRef::Source)) {
            other |= SET_OTHER;
        } else if matches!(f, Filter::Not(inner) if **inner == Filter::SharesNameWith(ObjRef::Source))
        {
            other |= SET_OTHER_NAME;
        } else if with_p1p1(f) {
            other |= SET_P1P1;
        } else if !matches!(f, Filter::Permanent) {
            kept.push(f.clone());
        }
    }
    let rest = match kept.len() {
        0 => Filter::Any,
        1 => kept.remove(0),
        _ => Filter::AllOf(kept),
    };
    let set = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: rest,
    };
    const BF_MASK: u64 = 0xFFFF | 3 << 16 | 0xFFFF << 32;
    match crate::count::packed(&Value::Count(Box::new(set)), st) {
        Some((w, ext))
            if w & !BF_MASK == 0 && w & REL_HOST != REL_HOST && ext & !EXT_SUPERTYPES == 0 =>
        {
            Ok(w | other | u64::from(ext) << SET_SUPERS_SHIFT)
        }
        _ => Err("engine:activated abilities of this set".to_owned()),
    }
}

/// Whether `f` is "with a +1/+1 counter on it" (CR 122.1).
fn with_p1p1(f: &Filter) -> bool {
    matches!(
        f,
        Filter::Counters {
            kind: Counter::PlusOne,
            cmp: Cmp::Gt,
            value: Value::Fixed(0),
        }
    )
}

/// The link of a set that is exactly the cards in exile linked to the source.
pub(super) fn reader(s: &ObjSet) -> Option<u8> {
    match s {
        ObjSet::Zone {
            zone: Zone::Exile,
            players: None,
            filter: Filter::ExiledWith { link },
        } => Some(*link),
        _ => None,
    }
}

/// The link of [`reader`] as the ability being compiled sees it, for a filter that compares an object
/// with those cards (CR 607.2a, 201.2a).
pub(crate) fn compared(s: &ObjSet) -> Option<u8> {
    reader(s).map(mapped)
}

/// The link and the rest of the filter of a set that is the cards in exile
/// linked to the source, narrowed or not (`AllOf` with one `ExiledWith`).
pub(crate) fn picked(s: &ObjSet) -> Option<(u8, Filter)> {
    let ObjSet::Zone {
        zone: Zone::Exile,
        players: None,
        filter,
    } = s
    else {
        return None;
    };
    let is_link = |f: &Filter| matches!(f, Filter::ExiledWith { .. });
    match filter {
        Filter::ExiledWith { link } => Some((*link, Filter::Any)),
        Filter::AllOf(v) if v.iter().filter(|f| is_link(f)).count() == 1 => {
            let link = v.iter().find_map(|f| match f {
                Filter::ExiledWith { link } => Some(*link),
                _ => None,
            })?;
            let mut rest: Vec<Filter> = v.iter().filter(|f| !is_link(f)).cloned().collect();
            Some((
                link,
                if rest.len() == 1 {
                    rest.remove(0)
                } else {
                    Filter::AllOf(rest)
                },
            ))
        }
        _ => None,
    }
}

/// [`picked`] with the link as the ability being compiled reads it (CR 603.11).
pub(super) fn picked_mapped(s: &ObjSet) -> Option<(u8, Filter)> {
    picked(s).map(|(link, f)| (mapped(link), f))
}

/// `Move(s, d)` when `s` reads a link or `d` exiles a target on a face that
/// reads one: its ops, `None` when neither applies (CR 607.2a).
pub(super) fn line(
    s: &ObjSet,
    d: Destination,
    alone: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Option<Result<(), Refusal>> {
    if let Some(link) = reader(s) {
        return Some(read(mapped(link), d, alone, c, t));
    }
    let link = FACE.get().filter(|_| d == Destination::Exile)?;
    Some(write(s, link, alone, c, t))
}

/// Whether a move to `d` writes a link: an exile on a face that reads one (CR 607.2a).
pub(super) fn writes(d: Destination) -> bool {
    d == Destination::Exile && FACE.get().is_some()
}

/// "Return the cards exiled with this": the linked set, then one move of it.
fn read(
    link: u8,
    d: Destination,
    alone: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if alone || t.found_live {
        return Err("engine:linked set in a batch".into());
    }
    let op = super::dest::move_op(d, c)?;
    let Some(to) = op.strip_prefix("MOVE {o}, ") else {
        return Err("engine:linked set moved to exile".into());
    };
    t.lines.push(format!("LINKED_SET s0, #{link}"));
    t.lines.push(format!("MOVE_SET s0, {to}"));
    // CR 608.2c: "each card put into a graveyard this way" counts what the move left.
    super::sacrifice::record_this_way_reg(t, 0);
    Ok(())
}

/// "Exile target card" on a face that reads link `link`: the exile, then the
/// link row of the card it made (the register `EXILE` leaves it in). Any other
/// object or set is exiled as one set, which [`moved`] links.
fn write(
    s: &ObjSet,
    link: u8,
    alone: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if alone {
        return Err("engine:linked exile in a batch".into());
    }
    let ObjSet::One(ObjRef::Target(i)) = s else {
        return super::sacrifice::move_this_way(s, Destination::Exile, c, t);
    };
    super::each_obj(s, alone, true, t, c, |o| format!("EXILE {o}"))?;
    t.lines.push(format!("LINK r{i}, #{link}"));
    Ok(())
}

/// Links what a `MOVE_SET s{set}, #{zone}` just exiled (CR 607.2a): on a face
/// that reads a link, every object left in `s{set}` gets the link's row, so
/// "the exiled card" is found whether a target or a pick list named it. Nothing for another zone, or on a face with no reader. `MOVE_SET` keeps
/// in its set only what arrived (CR 614.1a). The register is given back.
pub(super) fn moved(set: u8, zone: u16, t: &mut Text<'_>) -> Result<(), Refusal> {
    let mark = t.next;
    moved_kept(set, zone, t)?;
    t.next = mark;
    Ok(())
}

/// Links the one card a `MOVE r{o}` just exiled (CR 607.2a), on a face that reads a link.
pub(super) fn one(o: u8, t: &mut Text<'_>) {
    if let Some(link) = face_link() {
        t.lines.push(format!("LINK r{o}, #{link}"));
    }
}

/// Links what an optional payment's `MOVE_SET s{set}, #{zone}` just exiled
/// (CR 607.2a): the same link loop as [`moved`], behind its own test-only
/// wrong compile (`paid-exile-unlinked`).
pub(super) fn moved_paid(set: u8, zone: u16, t: &mut Text<'_>) -> Result<(), Refusal> {
    if crate::toggle::on("paid-exile-unlinked") {
        return Ok(());
    }
    moved(set, zone, t)
}

/// [`moved`], its register not given back.
pub(super) fn moved_kept(set: u8, zone: u16, t: &mut Text<'_>) -> Result<(), Refusal> {
    let Some(link) = face_link().filter(|_| zone & 0xFF == EXILE) else {
        return Ok(());
    };
    // Test-only wrong compile (docs/hld/16-scenarios.md, "Oracle faces"): only
    // the exile of a target is linked.
    if crate::toggle::on("chosen-exile-unlinked") {
        return Ok(());
    }
    let o = t.reg()?;
    let head = t.pc();
    t.lines.push(String::new());
    t.lines.push(format!("LINK r{o}, #{link}"));
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_IN r{o}, s{set}, #{end}");
    }
    Ok(())
}

/// Whether the tokens the face creates are linked to it: another ability of it asks for them (CR 607.2c).
pub(super) fn links_created() -> bool {
    CREATED.get()
}

/// Links each token in `set`, just created, to the ability's source (CR 607.2c).
pub(super) fn created(set: u8, t: &mut Text<'_>) -> Result<(), Refusal> {
    let o = t.reg()?;
    let head = t.pc();
    t.lines.push(String::new());
    t.lines
        .push(format!("LINK r{o}, #{}", gx_prog::enter::CREATED_WITH_LINK));
    // Test-only wrong compile (CR 607.2c, 614.1a): of several created at once only the first is linked.
    if !crate::toggle::on("created-with-links-the-first") {
        t.lines.push(format!("NEXT #{head}"));
    }
    let end = t.pc();
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_IN r{o}, s{set}, #{end}");
    }
    Ok(())
}

/// The test of `Filter::ExiledWith`, or of `Filter::CreatedWith` for any other filter, as one object's.
pub(crate) fn lit(f: &gx_ir::filter::Filter, neg: bool) -> Lit {
    match f {
        gx_ir::filter::Filter::ExiledWith { link } => exiled_with(*link, neg),
        _ => created_with(neg),
    }
}

/// The test of `Filter::CreatedWith` as one object's filter (CR 607.2c).
fn created_with(neg: bool) -> Lit {
    let op = [cmp::EQ, cmp::NE][usize::from(neg)];
    Lit::Atom(
        atom::EXILED_WITH,
        op,
        gx_prog::enter::CREATED_WITH_LINK as i16,
    )
}

/// The test of `Filter::ExiledWith { link }` as one object's filter (CR 607.2a), of the link as
/// the ability being compiled reads it (CR 603.11).
fn exiled_with(link: u8, neg: bool) -> Lit {
    let op = [cmp::EQ, cmp::NE][usize::from(neg)];
    Lit::Atom(atom::EXILED_WITH, op, i16::from(mapped(link)))
}
