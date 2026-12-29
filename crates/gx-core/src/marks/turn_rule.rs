//! The rules a resolving effect gave a seat (CR 611.2a): the rows of
//! [`link::TURN_RULE`] (the turn, or until the seat's next turn).

use super::{link, used_rows};
use crate::control::combat::ty;
use gx_prog::player_rule::spells;
use gx_state::zone::status;

/// Bit 15 of a row's value: the rule lasts until its seat's next turn begins
/// (CR 611.2a, 500.1), so the per-turn sweep spares the row and the seat's
/// turn beginning ends it ([`ends_at_turn_start`]).
pub const UNTIL_TURN: u16 = 0x8000;

/// The link id and the value of a turn row: the value holds the seat in bits 0 to 2, the kind within
/// its page (`gx_prog::player_rule::kind`, modulo 16) in bits 3 to 6 and the number in bits 7 to 14;
/// the id says the page ([`link_of`]). [`kind_of`] reads both back.
///
/// A rule for the turn binds one seat; the compile makes no other (`gx-compile::routine::turn_rule`).
pub const fn pack(seat: u8, kind: u8, n: u8) -> (u16, u16) {
    let value = (seat as u16 & 7) | (kind as u16 & 15) << 3 | (n as u16) << 7;
    (link_of(kind), value)
}

/// The link id of the turn rows of `kind`: the one place that knows the pages. Kinds 16 to 31 are
/// rows of [`link::TURN_RULE_PAGE`].
pub const fn link_of(kind: u8) -> u16 {
    debug_assert!(kind < 32, "a kind that a page holds");
    if kind < 16 {
        link::TURN_RULE
    } else {
        link::TURN_RULE_PAGE
    }
}

/// Whether a row under `id` is a turn rule's, of either page.
pub const fn is_turn(id: u16) -> bool {
    id == link::TURN_RULE || id == link::TURN_RULE_PAGE
}

/// The kind of the turn row `value` under `id`.
pub const fn kind_of(id: u16, value: u16) -> u8 {
    let page = if id == link::TURN_RULE_PAGE { 16 } else { 0 };
    ((value >> 3) & 15) as u8 + page
}

const _: () = assert!(gx_prog::player_rule::kind::NEXT_SPELL < 32);

/// Whether `rec` is a rule row that lasts until its seat's next turn.
pub const fn lasts(rec: &gx_state::store::d05_cast_resolve::LinkedAbilityRecord) -> bool {
    is_turn(rec.link) && rec.value & UNTIL_TURN != 0
}

/// Whether `rec` is a rule row of `seat` that lasts until its next turn:
/// the row that ends as that seat's turn begins (CR 611.2a, 500.1). An attack
/// requirement row is not: it is read during that turn ([`attack_objects`]).
pub const fn ends_at_turn_start(
    rec: &gx_state::store::d05_cast_resolve::LinkedAbilityRecord,
    seat: u8,
) -> bool {
    lasts(rec) && (rec.value & 7) as u8 == seat && !is_attack_row(rec)
}

/// Whether `rec` is a row of `ATTACK_NEXT_TURN` (CR 508.1d, 611.2a).
pub const fn is_attack_row(rec: &gx_state::store::d05_cast_resolve::LinkedAbilityRecord) -> bool {
    is_turn(rec.link) && kind_of(rec.link, rec.value) == gx_prog::player_rule::kind::ATTACK_OBJECT
}

/// The objects `seat`'s creatures must attack this turn if able (CR 508.1d): the
/// owners of its attack rows that apply now, up to `out.len()`; how many.
pub fn attack_objects<G: gx_state::event::EmitStore + ?Sized>(
    g: &mut G,
    seat: u8,
    out: &mut [u32],
) -> usize {
    let r = g.regions();
    if crate::control::step::none_used(r.links_free, r.links.len()) {
        return 0;
    }
    let mut n = 0;
    for rec in used_rows(r.links_free, r.links.len()).filter_map(|i| r.links.get(i)) {
        if is_attack_row(rec)
            && (rec.value & 7) as u8 == seat
            && let Some(o) = out.get_mut(n)
        {
            *o = rec.owner;
            n += 1;
        }
    }
    n
}

/// Runs `f` over the numbers of `seat`'s rows of `kind` under the link id `id`
/// (a rule with no number counts one), from one pass over the used rows, or
/// over none when the pool holds no row at all.
fn numbers<G: gx_state::event::EmitStore + ?Sized, R>(
    g: &mut G,
    id: u16,
    (seat, kind): (u8, u8),
    f: impl FnOnce(&mut dyn Iterator<Item = u16>) -> R,
) -> R {
    let r = g.regions();
    let want = pack(seat, kind, 0).1 & 0x7F;
    let none = crate::control::step::none_used(r.links_free, r.links.len());
    let mut it = used_rows(r.links_free, if none { 0 } else { r.links.len() })
        .filter_map(|i| r.links.get(i))
        .filter(|rec| rec.link == id && rec.value & 0x7F == want)
        .map(|rec| ((rec.value >> 7) & 0xFF).max(1));
    f(&mut it)
}

/// The sum of the numbers of `seat`'s rows of `kind` for the turn (zero when
/// it has none).
pub fn sum<G: gx_state::event::EmitStore + ?Sized>(g: &mut G, seat: u8, kind: u8) -> u16 {
    numbers(g, link_of(kind), (seat, kind), |rows| {
        // Wrong on purpose under a mutant: two grants count as the larger one.
        if gx_state::mutant::on("turn-rule-counts-once") {
            return rows.max().unwrap_or(0);
        }
        rows.sum()
    })
}

/// Whether some turn row of `kind` for `seat` has a number `f` accepts.
pub fn any<G: gx_state::event::EmitStore + ?Sized>(
    g: &mut G,
    seat: u8,
    kind: u8,
    f: impl Fn(u16) -> bool,
) -> bool {
    numbers(g, link_of(kind), (seat, kind), |rows| {
        for n in rows {
            if f(n) {
                return true;
            }
        }
        false
    })
}

/// A "next spell" row of a seat ([`gx_prog::player_rule::kind::NEXT_SPELL`]).
#[derive(Clone, Copy)]
pub struct Next {
    /// Its index in the links pool.
    pub at: usize,
    /// The object that gave the rule.
    pub owner: u32,
    /// Its number ([`gx_prog::player_rule::spells`]).
    pub n: u16,
}

/// The first of `seat`'s "next spell" rows at index `from` or later that covers a spell with the card
/// types `types` and the subtypes `kinds`.
pub fn next_row<G: gx_state::event::EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn gx_view::ce::part::Program,
    (seat, mut from): (u8, usize),
    (types, kinds): (u16, &Kinds),
) -> Option<Next> {
    let (id, want) = pack(seat, gx_prog::player_rule::kind::NEXT_SPELL, 0);
    loop {
        let r = g.regions();
        let row = used_rows(r.links_free, r.links.len())
            .filter(|&at| at >= from)
            .find_map(|at| {
                let rec = r.links.get(at)?;
                (rec.link == id && rec.value & 0x7F == want).then_some(Next {
                    at,
                    owner: rec.owner,
                    n: (rec.value >> 7) & 0xFF,
                })
            })?;
        let set = row.n & spells::SET;
        let hit = if set == 0 {
            let ty = chosen_beside(g, row.owner);
            ty != 0 && kinds.has(prog, ty)
        } else {
            set & covered(types) != 0
        };
        if hit {
            return Some(row);
        }
        from = row.at + 1;
    }
}

/// The creature type kept beside `owner`'s row, 0 for none.
fn chosen_beside<G: gx_state::event::EmitStore + ?Sized>(g: &mut G, owner: u32) -> u16 {
    // Engine point (CR 607.2d): wrong, the type of the first such rule is read for each of them.
    if gx_state::mutant::on("next-spell-type-of-the-first-rule") {
        let r = g.regions();
        return used_rows(r.links_free, r.links.len())
            .filter_map(|i| r.links.get(i))
            .find(|rec| rec.link == link::NEXT_SPELL_TYPE)
            .map_or(0, |rec| rec.value);
    }
    super::link_value(g, owner, link::NEXT_SPELL_TYPE)
}

/// The subtypes of a spell, as a rule about spells of a creature type asks for them (CR 205.3m, 702.73a).
pub struct Kinds {
    subs: gx_prog::filter::ObjectSubtypes,
    every: bool,
}

impl Kinds {
    /// Those of `would`, what the card would be or is as a spell (`costmods::as_spell`), or else those that
    /// the face `up` prints; a spell cast face down (`None`) has none of its own (CR 708.2a).
    pub fn of(
        prog: &dyn gx_view::ce::part::Program,
        up: Option<(u16, u8)>,
        would: Option<&gx_state::store::d06_layers::ChEntry>,
    ) -> Self {
        use gx_view::chars::{ch_flag, kw, subtypes};
        if let Some(e) = would {
            return Self {
                subs: subtypes(prog, e),
                every: e.flags & ch_flag::ALL_CREATURE_TYPES != 0,
            };
        }
        let subs = up.map_or_else(Default::default, |(card, face)| {
            gx_prog::filter::object_subtypes(prog.subtypes(card, face))
        });
        let every = up.is_some_and(|(c, f)| prog.face(c, f).keywords & kw::CHANGELING != 0);
        Self { subs, every }
    }

    /// Whether the subtype `ty` is one of them.
    pub fn has(&self, prog: &dyn gx_view::ce::part::Program, ty: u16) -> bool {
        self.subs.contains(&ty) || self.every && prog.is_creature_subtype(ty)
    }

    /// The same without what a changeling has: every creature type.
    pub fn listed(self) -> Self {
        Self {
            every: false,
            ..self
        }
    }
}

/// Whether an effect keeps the spell in slot `si` of the stack from being countered (CR 101.2,
/// 611.2a): the mark a "next spell" rule left on it as it was cast, or a rule of its controller's for
/// the spells of this turn that covers it.
///
/// A copy is covered only by the mark, so one cast before the rule for this turn's spells existed
/// (in response to the ability that gives it) is not.
#[cold]
#[inline(never)]
pub fn shields<G: gx_state::event::EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn gx_view::ce::part::Program,
    si: usize,
) -> bool {
    let Some((spell, seat, mask, copy)) = spell_at(g, prog, si) else {
        return false;
    };
    // Engine point (CR 101.2): wrong, the mark of the next spell is not read.
    if !gx_state::mutant::on("next-uncounterable-unread")
        && super::link_value(g, spell, link::SPELL_UNCOUNTERABLE) != 0
    {
        return true;
    }
    // Engine point (CR 611.2c): wrong, the rule for this turn's spells is not read.
    !gx_state::mutant::on("turn-uncounterable-unread")
        // CR 707.10, 707.12: a card on the stack was cast; a copy was only if its cast marked it.
        && (!copy || gx_state::mutant::on("turn-uncounterable-takes-a-copy"))
        && any(
            g,
            seat,
            gx_prog::player_rule::kind::CANT_BE_COUNTERED,
            |n| n & mask != 0,
        )
}

/// The object in slot `si`, its controller, the bits of a row's number its types answer to
/// ([`gx_prog::player_rule::spells`]), and whether it is a copy.
pub fn spell_at<G: gx_state::event::EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn gx_view::ce::part::Program,
    si: usize,
) -> Option<(u32, u8, u16, bool)> {
    let s = *g.regions().slots.get(si)?;
    let obj = gx_state::store::ObjRef {
        slot: si as u16,
        incarnation: s.incarnation,
    };
    let types = types_at(prog, (s.status, s.card, s.face));
    let copy = s.status & (status::TOKEN | status::COPY) != 0;
    Some((obj.to_u32(), s.controller(), covered(types), copy))
}

/// The card types of a spell from its slot's status, card and face: one cast face down is a creature
/// spell (CR 708.4).
pub fn types_at(prog: &dyn gx_view::ce::part::Program, (st, card, face): (u16, u16, u8)) -> u16 {
    if st & status::FACE_DOWN != 0 {
        ty::CREATURE
    } else {
        prog.face(card, face).types
    }
}

/// The bits of a row's number that a spell with the card types `types` (`Face::types`) answers to
/// (CR 205.2).
const fn covered(types: u16) -> u16 {
    // CR 304, 307: the signature bits of instant and sorcery.
    let (instant, sorcery) = (types & 1 << 6 != 0, types & 1 << 13 != 0);
    let creature = types & ty::CREATURE != 0;
    spells::ANY
        | if creature { spells::CREATURE } else { 0 }
        | if instant { spells::INSTANT } else { 0 }
        | if sorcery { spells::SORCERY } else { 0 }
}
