//! `gx-core::control::activate::rows::parts`: the cost parts of a mana ability in a row
//! ([`crate::payment::table::Row`]; CR 118.3, 601.2h, 602.2b), each as its entry in `gx_prog::part`
//! says.
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "Packed rows".

use gx_prog::filter::Filter;
use gx_prog::op::Opcode;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::part::{Does, Part, Takes, To, flag as part_flag, from};
use gx_prog::spell::{Ability, Leg, leg};
use gx_prog::spell_legs;
use gx_prog::touch::{OTHERS_LIFE, Touch};
use gx_state::journal::{FullLog, Journal};
use gx_state::mutant::trial::{self, Forgets};
use gx_state::rng::ChanceSource;
use gx_view::chars;
use gx_view::derive::Buffer;
use gx_view::sba_cand::counter;

use super::super::super::question::any_card;
use super::super::super::question::hand::mark;
use super::super::costs::{self, event, pick};
use super::super::question::{Ends, buries, ends, exact, lost};
use super::super::{Ctx, GameStore, SLOT_WORDS, StepError};
use super::closed::{self, Board, Can};
use super::{Built, flag, reads};
use crate::payment::step::bit;
use crate::payment::table::{Goes, Row, Zone};

/// The names of limits ([`Built::cell`]): the uses of an ability this turn or ever, and counters.
pub(super) const USES: u32 = 1 << 16;
const COUNTERS: u32 = 2 << 16;

/// The kind of counter that the limit `(on, name)` counts, if it is one of counters on object `obj`.
pub(super) fn kind_of(&(on, name): &(u8, u32), obj: u8) -> Option<u8> {
    (on == obj && name & COUNTERS != 0).then_some(name as u8)
}

/// Adds to `can` what the cost and the effect of `ab`, which the object in `slot` has, could change.
pub(super) fn can<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    ab: &Ability<'_>,
    can: &mut Can,
) {
    let who = (seat, slot, false, None, None);
    for l in ab.costs {
        let p = l.part();
        // What it gives up says itself from which zones it goes, where it is named.
        if !p.gives() || p.takes == Takes::Nobody {
            can.does = can.does.and(p.changes());
        }
        can.far |= matches!(p.does, Does::Put | Does::Take) && p.takes != Takes::Source;
        if p.gives_source() {
            mark(&mut can.gone, slot);
        } else if p.takes == Takes::Host {
            if let Some(h) = costs::host(cx, slot) {
                mark(&mut can.taken, h);
                if p.gives() {
                    mark(&mut can.gone, h);
                }
            }
        } else if !matches!(p.takes, Takes::Nobody | Takes::Source) {
            // As a pick, whatever chooses them: X, all of them or chance.
            let l = Leg {
                kind: p.plain,
                ..*l
            };
            pick::each_unordered(cx, &l, who, |s| {
                mark(&mut can.taken, s);
                if p.gives() {
                    mark(&mut can.gone, s);
                }
                true
            });
        }
    }
    // An effect that does more is no row: its step is made in the game.
    let stays = ends(cx, slot, ab, false) == Ends::Stays;
    if !stays {
        mark(&mut can.gone, slot);
    }
    let held = ab
        .effect
        .ops
        .iter()
        .filter(|&&op| !(stays && buries(ab, op)));
    can.does = held.filter_map(Op::changes).fold(can.does, Touch::and);
}

/// What one use of `ab` does to the life of each other player ([`flag::far`]), 0 for nothing; `None` where that is
/// more than a row says.
pub(super) fn far(ab: &Ability<'_>) -> Option<u8> {
    // Engine point (CR 611.3a, wrong): no condition feels the life that mana gives others or takes from them.
    if gx_state::mutant::on("judge-life-of-others-unfelt") {
        return Some(0);
    }
    match others_life(ab) {
        (0, 0) => Some(0),
        (1, 0) => Some(flag::far::GETS),
        (0, 1) => Some(flag::far::LOSES),
        _ => None,
    }
}

/// The most life that one use of `ab` gives each other player, and the most it takes from each;
/// `u32::MAX` where that is not told.
fn others_life(ab: &Ability<'_>) -> (u32, u32) {
    const ANY: (u32, u32) = (u32::MAX, u32::MAX);
    let far = ab.effect.ops.iter().filter_map(Op::changes);
    if !far
        .fold(Touch::NONE, Touch::and)
        .meets(Touch::of(OTHERS_LIFE))
    {
        return (0, 0);
    }
    // What is done for each object is done any number of times.
    if ab.effect.ops.iter().any(|o| o.is(Opcode::ForEachObj)) {
        return ANY;
    }
    ab.effect.ops.iter().fold((0u32, 0u32), |(up, down), &op| {
        (
            up.saturating_add(exact::given(op, ab.effect.consts)),
            down.saturating_add(lost(op, ab.effect.consts).map_or(0, |n| match n {
                u16::MAX => u32::MAX,
                n => n.into(),
            })),
        )
    })
}

/// Notes in `row` that the source is sacrificed as the ability of the object at `at` resolves, as a part of its cost
/// would do it.
pub(super) fn buried<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: (u8, u16),
    b: &mut Built,
    row: &mut Row,
) -> Result<(), StepError> {
    let l = Leg {
        kind: leg::SACRIFICE_SELF,
        n: 1,
        filter: Filter::ANY,
    };
    row.flags |= (goes(l.part()) as u8) << flag::OWN;
    gone(cx, at, (&l, l.part()), at.1, b).map(|_| ())
}

/// What became of a cost part.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Held {
    /// The row holds it.
    Yes,
    /// The row cannot hold it, or paying it does more than a position holds.
    Open,
    /// It can't be paid in this payment.
    Never,
}

/// The most counters fewer than all of them that have a way of their own ([`ways`]). More mana than a cost
/// takes does no harm (CR 106.4), so all of them pays whatever a number between pays.
const FEWER: u32 = 6;

/// Whether part `p` removes a number of counters from its source that is announced or all of them (CR 107.3a, 601.2b).
fn counts(p: Part) -> bool {
    p.does == Does::Take && p.has(part_flag::KEEPS_X)
}

/// The part of `ab` that [`counts`].
fn of_x<'a>(ab: &Ability<'a>) -> Option<&'a Leg> {
    (ab.costs.iter()).find(|l| counts(l.part()))
}

/// The counters there are for part `l`.
fn there<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    l: &Leg,
) -> u32 {
    costs::have(cx, slot, costs::amount_kind(l.n).1).min(u8::MAX.into())
}

/// `x` counters and all that they leave, for `ab` of the object in `slot`, where [`ways`] has no way for them.
pub(super) fn between<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    ab: &Ability<'_>,
    x: u8,
) -> [Option<u8>; 2] {
    let Some(l) = of_x(ab).filter(|l| !spell_legs::takes_all_counters(l)) else {
        return [None; 2];
    };
    let all = there(cx, slot, l) as u8;
    let own = |x: u8| (u32::from(x) > FEWER && x < all).then_some(x);
    let left = all.checked_sub(x).filter(|&left| left != x);
    [own(x), left.and_then(own)]
}

/// How many ways there are to pay the cost parts of `ab` of the object in `slot`, each a row of its own: a forage
/// gives up one permanent or exiles cards of the graveyard (CR 701.61a), and any number of counters can be removed
/// ([`x`]).
pub(super) fn ways<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    ab: &Ability<'_>,
) -> u8 {
    match of_x(ab) {
        Some(l)
            if spell_legs::takes_all_counters(l)
                || gx_state::mutant::on("mana-ability-x-is-all") =>
        {
            1
        }
        Some(l) => 1 + there(cx, slot, l).min(FEWER + 1) as u8,
        None => 1 + u8::from(ab.costs.iter().any(|l| l.part().to == To::Forage)),
    }
}

/// The X that the `way`-th of [`ways`] announces: all the counters there are, then none, one and so on.
pub(super) fn x<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    (ab, way): (&Ability<'_>, u8),
) -> Option<u8> {
    let l = of_x(ab)?;
    Some(match way.checked_sub(1) {
        Some(n) => n,
        None if gx_state::mutant::on("mana-ability-x-is-none") => 0,
        None => there(cx, slot, l) as u8,
    })
}

/// Part `l` as the `way`-th of [`ways`] pays it, where that is another part than `l`. No other part is
/// copied: what is kept of a test is kept by the place of its part ([`costs::payable`]).
fn paid(l: &Leg, (way, x): (u8, Option<u8>)) -> Option<Leg> {
    let p = l.part();
    if let Some(x) = x.filter(|_| counts(p)) {
        let n = l.n & 0xFF00 | u16::from(x);
        return Some(Leg {
            kind: p.plain,
            n,
            ..*l
        });
    }
    if p.to != To::Forage {
        return None;
    }
    Some(match way {
        0 => Leg {
            kind: leg::SACRIFICE,
            n: 1,
            ..*l
        },
        _ => Leg {
            kind: spell_legs::EXILE_FROM_GRAVEYARD,
            filter: Filter::ANY,
            ..*l
        },
    })
}

/// Puts the cost parts of `ab` of the object in `slot`, paid the `way`-th way with `x` as its X, into `row`, and sets
/// `open` where the row cannot hold them or a step does more than a position holds; `false` where that
/// is of no use in this payment.
pub(super) fn packed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: (u8, u16),
    (ab, way, x): (&Ability<'_>, u8, Option<u8>),
    board: &Board,
    b: &mut Built,
    (row, open): (&mut Row, &mut bool),
) -> Result<bool, StepError> {
    if of_x(ab).is_some_and(|l| x < Some(spell_legs::least_x(l))) {
        return Ok(false);
    }
    for l in ab.costs {
        let paid = paid(l, (way, x));
        // CR 122.1: none are removed.
        if x == Some(0) && paid.is_some() {
            continue;
        }
        match part(cx, at, (ab, paid.as_ref().unwrap_or(l)), board, b, row)? {
            Held::Yes => {}
            Held::Open => *open = true,
            Held::Never => return Ok(false),
        }
    }
    Ok(true)
}

/// Puts part `l` of `ab` into `row`.
fn part<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: (u8, u16),
    (ab, l): (&Ability<'_>, &Leg),
    board: &Board,
    b: &mut Built,
    row: &mut Row,
) -> Result<Held, StepError> {
    let p = l.part();
    let open = |open| if open { Held::Open } else { Held::Yes };
    Ok(match (p.does, p.takes) {
        (Does::Nothing, _) => Held::Yes,
        (Does::Test, _) => {
            let now = alone(cx, at, ab, l);
            if reads::condition(cx, at, (l, now), board)? {
                Held::Open
            } else if now {
                Held::Yes
            } else {
                Held::Never
            }
        }
        (Does::Mark | Does::Energy, _) | (Does::Take, Takes::Source) if row.uses == 0 => {
            limit(cx, at, (ab, l), board, b, row)
        }
        (Does::Life, _) if l.kind == leg::LIFE && row.life == 0 => {
            let n = u8::try_from(l.n);
            row.life = if trial::forgets(Forgets::Life) {
                0
            } else {
                n.unwrap_or(0)
            };
            open(n.is_err() || board.life)
        }
        (Does::Give, Takes::Source) => {
            row.flags |= (goes(p) as u8) << flag::OWN;
            gone(cx, at, (l, p), at.1, b)?;
            Held::Yes
        }
        (Does::Give | Does::Tap, Takes::Pick) if row.pick == 0 => {
            // What the filter reads must stay as it is while the payment is open.
            open(l.filter.moved_by(board.does) || !picks(cx, at, (ab, l, p), b, row)?)
        }
        _ => Held::Open,
    })
}

/// Puts part `l`, a use, energy or counters of the source, into `row` as its one limit.
fn limit<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: (u8, u16),
    (ab, l): (&Ability<'_>, &Leg),
    board: &Board,
    b: &mut Built,
    row: &mut Row,
) -> Held {
    let (name, left, n) = match l.part().does {
        Does::Mark => match uses(cx, at, ab, l) {
            Some((_, 0)) => return Held::Never,
            Some((name, left)) => (name, left, 1),
            None => return Held::Open,
        },
        Does::Energy => {
            // An effect can say that a player can't lose counters (CR 614.17b).
            if costs::energy(cx, at.0) >= u32::from(l.n) && !alone(cx, at, ab, l) {
                return Held::Never;
            }
            row.flags |= flag::ENERGY;
            row.uses = u8::try_from(l.n).unwrap_or(0);
            return if row.uses == 0 { Held::Open } else { Held::Yes };
        }
        _ => {
            let (n, kind) = costs::amount_kind(l.n);
            let sizes = [counter::PLUS_ONE, counter::MINUS_ONE].contains(&kind);
            if n == 0 || kind == 0 || sizes || board.counters {
                return Held::Open;
            }
            let left = costs::have(cx, at.1, kind);
            if left >= u32::from(n) && !alone(cx, at, ab, l) {
                return Held::Never;
            }
            (COUNTERS | u32::from(kind), left, n)
        }
    };
    row.cell = b.cell(row.obj, name, left);
    row.uses = n;
    if row.cell == 0 { Held::Open } else { Held::Yes }
}

/// Whether part `l` of `ab` alone can be paid now.
fn alone<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    ab: &Ability<'_>,
    l: &Leg,
) -> bool {
    let costs = core::slice::from_ref(l);
    costs::payable(cx, seat, slot, &Ability { costs, ..*ab })
}

/// The name of the limit `l` of `ab` and the uses left of it (CR 602.5b); `None` where it is not told.
fn uses<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: (u8, u16),
    ab: &Ability<'_>,
    l: &Leg,
) -> Option<(u32, u32)> {
    let name = costs::limit_name(cx, at.1, ab, l);
    if l.kind == spell_legs::MAX_PER_TURN {
        let used = costs::uses_this_turn(cx, at.1, ab);
        let plain = l.n & spell_legs::MAX_PER_COUNT == 0;
        return plain.then(|| (name, l.n.saturating_sub(used).into()));
    }
    Some((name, u32::from(alone(cx, at, ab, l))))
}

/// Where a part of entry `p` puts what it takes.
const fn goes(p: Part) -> Goes {
    match p.to {
        To::Stays => Goes::Stays,
        To::Sacrificed | To::Discarded | To::Forage => Goes::Yard,
        To::Hand => Goes::Hand,
        To::Exile | To::Library | To::Bottom => Goes::Away,
    }
}

/// Notes what becomes of the object in `slot` when part `l` of entry `p`, which the ability at `at`
/// has, takes it.
fn gone<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: (u8, u16),
    (l, p): (&Leg, Part),
    slot: u16,
    b: &mut Built,
) -> Result<bool, StepError> {
    let Some(i) = b.obj(slot) else {
        return Ok(false);
    };
    let by = event::By {
        seat: at.0,
        src: event::object(cx.g, usize::from(at.1)).to_u32(),
        cycling: false,
    };
    let o = event::object(cx.g, usize::from(slot));
    let ev = event::of(cx, (l.kind, l.n), o, by);
    let plain = match ev {
        Some(ev) => closed::plain(cx, &ev)?,
        None => false,
    };
    if !plain {
        b.t.go_open |= bit(i);
    }
    if matches!(p.to, To::Hand) {
        b.to_hand |= bit(i);
    }
    Ok(true)
}

/// Gives `row` the picks of part `l` of `ab`; `false` where a row cannot hold them.
fn picks<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: (u8, u16),
    (ab, l, p): (&Ability<'_>, &Leg, Part),
    b: &mut Built,
    row: &mut Row,
) -> Result<bool, StepError> {
    let zone = match p.from {
        from::FIELD => Zone::Field,
        from::HAND => Zone::Hand,
        from::YARD => Zone::Yard,
        _ => return Ok(false),
    };
    let who = (at.0, at.1, costs::spent(cx, at, ab), None, None);
    let mut found = [0; SLOT_WORDS];
    pick::each_unordered(cx, l, who, |s| {
        mark(&mut found, s);
        true
    });
    let mut set = 0;
    for (w, word) in found.into_iter().enumerate() {
        let mut word = word;
        while word != 0 {
            let slot = (w * 32) as u16 + word.trailing_zeros() as u16;
            word &= word - 1;
            let Some(i) = b.obj(slot) else {
                return Ok(false);
            };
            set |= bit(i);
            if p.gives() && !gone(cx, at, (l, p), slot, b)? {
                return Ok(false);
            }
        }
    }
    let Ok(n) = u8::try_from(p.picks(l.n)) else {
        return Ok(false);
    };
    row.pick = b.picks(set, zone, any_card(&l.filter, false));
    row.n = n;
    row.flags |= (goes(p) as u8) << flag::PICKED;
    Ok(row.pick != 0)
}

/// Whether damage by the object in `slot` gives a player poison instead of taking life (CR 120.3b).
pub(super) fn poisons<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> bool {
    chars::get(&cx.d.view(), usize::from(slot))
        .is_some_and(|e| chars::keywords(&e) & chars::kw::INFECT != 0)
}
