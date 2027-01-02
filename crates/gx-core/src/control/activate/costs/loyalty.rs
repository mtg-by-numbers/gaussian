//! `gx-core::control::activate::loyalty`: loyalty ability costs and per-turn
//! activation limits (CR 209.2, 306.5d, 602.5b, 606.2, 606.3, 606.4, 606.6).
//!
//! Each per-turn activation mark lives in the store's `links` pool as a
//! `LinkedAbilityRecord` written via `LinkSet` and cleared at the start of a
//! later turn via `LinkClear`, so undo marks (CR 734.1), replay and blob
//! canonicalisation handle it without any new store field or event kind:
//!
//! - `owner` is the permanent's `ObjRef` (`slot | incarnation << 16`), so the
//!   limit persists across controller changes (CR 602.5b, 606.3) and resets
//!   automatically when the permanent leaves and re-enters the battlefield
//!   (CR 400.7).
//! - `link` has bit 15 set ([`ACT_LIMIT_BIT`]), disjoint from card `LINK` ops
//!   (8-bit immediates): [`LOYALTY_LINK`] (`0xFFFF`) is shared by every
//!   loyalty ability of the permanent (CR 606.3), while [`once_link`] keys a
//!   non-loyalty once-each-turn ability by its routine id (CR 602.5b).
//! - `value` is `turn_plan.turn_no as u16`, so even a direct `TurnBegin`
//!   immediately stops matching prior-turn rows.

use gx_prog::player_rule::loyalty;
use gx_prog::spell::{self, leg};
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d05_cast_resolve::LinkedAbilityRecord;
use gx_state::store::d08_triggers::Delayed;
use gx_view::derive::Buffer;
use gx_view::sba_cand::{counter, counters_in};

use super::super::super::{Ctx, Flow, FrameRef, GameStore, StepError};
use super::{Ability, PART, Paid};
use crate::marks::link::{
    ACT_COUNT, ACT_COUNT_GRANT, ACT_ONCE, ACT_ONCE_GRANT, ACT_ONCE_TURN_GRANT,
};
use gx_prog::spell_legs::{MAX_PER_COUNT, MAX_PER_TURN_N};

pub(in crate::control::activate) mod tally;

/// Bit 15 of `LinkedAbilityRecord.link`: marks a per-turn activation record,
/// disjoint from card `LINK` ops (`0..=255`); from the engine mark registry
/// ([`crate::marks::link::ACT_LIMIT_BIT`]).
pub use crate::marks::link::ACT_LIMIT_BIT;

/// Object-lifetime link marks cleared by the turn sweep once their owner
/// `ObjRef` no longer resolves to a live object (CR 400.7). The
/// chosen-type and chosen-colour marks (`crate::chosen::is_mark_record`) go
/// with their object the same way (CR 400.7, 614.1c). The mana-spent marks
/// (`mana::spent`, `mana::rider`) are written for every spell cast in a
/// program that reads them, so they must not outlive the spell and the
/// permanent it became; a delayed trigger that names the object may still read
/// them (see `delayed_reads`). The size choice, the madness mark, the suspend a card in exile was given, the replacement's reflexive-trigger mark, the haste
/// of suspend and of an alternative cost, the mana rider and the prepared
/// copy's tag are read only for the object they name while it is that object,
/// so none outlives it either. The convoke rows (`CONVOKED`, one per creature
/// that convoked a spell, carried onto its permanent) are one more per spell
/// of a convoke deck and every link walk pays for each, so they go with their
/// owner too; a delayed trigger that names the object may still read them.
/// The tap-pay rows (`TAP_PAID`) are read only while the spell or ability is paid for, the
/// paid-object rows (`PAID_OBJECT`) only while their owner is on the stack, the rows of a token
/// that is gone (`GONE_*`) only while something names it (`act::gone_token::waits`), and
/// the later-text rows (`LATER_*`) only while it resolves, which no turn outlasts. The counters
/// a spell was given to enter with (`ENTERS_WITH_*`) are read once, as it enters. The secret answers
/// (`SECRET_CHOICE`) are freed as their object's routine ends; here only those of one that never came to its end.
pub const OBJECT_MARKS: [u16; 47] = [
    crate::marks::link::LINK_ORIGIN,
    crate::marks::link::SPELL_UNCOUNTERABLE,
    crate::marks::link::MODES_GAME,
    crate::marks::link::ACT_ONCE,
    crate::marks::link::ACT_ONCE_GRANT,
    crate::marks::link::SPENT_WU,
    crate::marks::link::SPENT_BR,
    crate::marks::link::SPENT_GC,
    crate::marks::link::SPENT_SNOW,
    crate::marks::link::MANA_FROM,
    crate::marks::link::PRODUCED,
    crate::marks::link::MANA_WHEN_SPENT,
    crate::marks::link::MADNESS,
    crate::marks::link::GIVEN_SUSPEND,
    crate::marks::link::REPL_REFLEX,
    crate::marks::link::COPIED_WHEN,
    crate::marks::link::ALT_HASTE,
    crate::marks::link::MANA_RIDER,
    crate::marks::link::PREPARED_COPY,
    crate::marks::link::CONVOKED,
    crate::marks::link::TAP_PAID,
    crate::marks::link::PAID_OBJECT,
    crate::marks::link::GONE_CARD,
    crate::marks::link::GONE_LOOKS,
    crate::marks::link::PILE_FIRST,
    crate::marks::link::LATER_TEXT,
    crate::marks::link::LATER_SEAT,
    crate::marks::link::LATER_OBJECT.0,
    crate::marks::link::LATER_OBJECT.0 + 1,
    crate::marks::link::LATER_OBJECT.0 + 2,
    crate::marks::link::LATER_OBJECT.0 + 3,
    crate::marks::link::LATER_OBJECT.0 + 4,
    crate::marks::link::LATER_OBJECT.0 + 5,
    crate::marks::link::LATER_OBJECT.0 + 6,
    crate::marks::link::LATER_OBJECT.1,
    crate::marks::link::ENTERS_WITH_PLUS,
    crate::marks::link::ENTERS_WITH_LOYALTY,
    crate::marks::link::ENTERS_WITH_CHARGE,
    crate::marks::link::ENTERS_WITH_FINALITY,
    crate::marks::link::ENTERS_WITH_UNDER,
    crate::marks::link::ENTERS_TAPPED,
    crate::marks::link::ENTERED_KEYWORD,
    crate::marks::link::LAST_ATTACKS,
    crate::marks::link::HAS_DEALT,
    crate::marks::link::CREATED_WITH,
    crate::marks::link::SECRET_CHOICE,
    crate::marks::link::TRIG_ONCE_EVER,
];

/// Link id shared by all loyalty abilities of one permanent (CR 606.3); from
/// the engine mark registry.
pub use crate::marks::link::LOYALTY as LOYALTY_LINK;

/// Link id for a non-loyalty once-each-turn ability key (CR 602.5b).
///
/// An unsplit ability passes its routine id (`< ACT_LIMIT_BIT`). A split mana
/// ability's compiler-assigned shared key has bit 15 set (`0x8000 | idx` for
/// printed rows, `0x8100 | base` for granted rows) and maps into
/// `0xF800..=0xFBFF`, disjoint from both low routine ids (`0, 1, ...`) and
/// [`LOYALTY_LINK`] (`0xFFFF`).
pub const fn once_link(key: u16) -> u16 {
    if key & ACT_LIMIT_BIT != 0 {
        return ACT_LIMIT_BIT | 0x7800 | (key & 0x03FF);
    }
    let lo = key & 0x7FFF;
    ACT_LIMIT_BIT | if lo == 0x7FFF { 0x7FFE } else { lo }
}

/// Loyalty counters currently on `slot` (CR 306.5c, 606.6).
pub(crate) fn counters<G: GameStore>(g: &mut G, slot: u16) -> u32 {
    let r = g.regions();
    let Some(s) = r.slots.get(usize::from(slot)) else {
        return 0;
    };
    counters_in(r.counter_spill, s, counter::LOYALTY)
}

/// Whether `slot` already has an activation mark `link` for the current turn
/// (CR 606.3, 602.5b). Keyed by `ObjRef`, never controller.
pub(super) fn used<G: GameStore>(g: &mut G, slot: u16, link: u16) -> bool {
    let r = g.regions();
    let Some(s) = r.slots.get(usize::from(slot)) else {
        return false;
    };
    let owner = ObjRef {
        slot,
        incarnation: s.incarnation,
    }
    .to_u32();
    let turn = r.turn_plan.turn_no as u16;
    let len = r.links.len();
    for (w_idx, &word) in r.links_free.iter().enumerate() {
        let base = w_idx * 32;
        if base >= len {
            break;
        }
        let mut live = !word;
        while live != 0 {
            let b = live.trailing_zeros() as usize;
            live &= live - 1;
            let i = base + b;
            if i >= len {
                break;
            }
            if r.links
                .get(i)
                .is_some_and(|rec| rec.owner == owner && rec.link == link && rec.value == turn)
            {
                return true;
            }
        }
    }
    false
}

/// Whether a loyalty ability of `slot` requiring `remove` loyalty counters
/// removed may be activated by `seat` now (CR 209.2, 306.5d, 606.3, 606.6), its
/// counters being ones that can be put or removed ([`cant`]).
pub(super) fn ready<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    ab: &Ability<'_>,
    remove: u32,
) -> bool {
    let timely = super::super::targets::sorcery_now(cx.g, seat) || any_time(cx, (seat, slot), ab);
    timely
        // Engine points `loyalty-limit-plus-only` and, for CR 306.5d,
        // `loyalty-listing-ignores-used` (wrong: the listing offers a second
        // loyalty ability of a turn; payment still refuses).
        && (!spent_now(cx, (seat, slot))
            || (remove > 0 && gx_state::mutant::on("loyalty-limit-plus-only"))
            || gx_state::mutant::on("loyalty-listing-ignores-used"))
        && (remove == 0 || counters(cx.g, slot) >= remove)
        && !ab.costs.iter().any(|l| cant(cx, (slot, seat), l.kind, l.n))
}

/// Whether `ab` of `slot` is a loyalty ability that a rule lets `seat` activate any time they could cast an
/// instant (CR 606.3). Asked once sorcery timing has said no; one flag in a program without such a rule.
#[inline]
pub(in crate::control::activate) fn any_time<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: (u8, u16),
    ab: &Ability<'_>,
) -> bool {
    let of_loyalty = |l: &spell::Leg| l.part().does == gx_prog::part::Does::Loyalty;
    let prog = cx.env.derive.prog;
    if !prog.has_loyalty_grants() {
        return false;
    }
    // Engine point (CR 702.6a): wrong, the freedom of equip abilities is that of every sorcery-speed one.
    if prog.ability_sort(ab.effect.routine) == spell::ability_sort::EQUIP
        || gx_state::mutant::on("equip-freedom-is-of-every-ability")
    {
        // Engine point (CR 702.6a): wrong, no rule lifts the timing.
        return may(cx, at, loyalty::EQUIP_ANY_TIME)
            && !gx_state::mutant::on("equip-any-time-unread");
    }
    ab.costs.iter().any(of_loyalty)
        && may(cx, at, loyalty::ANY_TIME)
        // Engine point (CR 606.3): wrong, no rule lifts the timing.
        && !gx_state::mutant::on("loyalty-any-time-unread")
}

/// Whether a rule gives `seat` the freedom `what` with the loyalty abilities of `slot`
/// ([`player_rules::loyalty_may`](super::super::super::player_rules::loyalty_may)).
fn may<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: (u8, u16),
    what: u8,
) -> bool {
    let (prog, v) = (cx.env.derive.prog, cx.d.view());
    super::super::super::player_rules::loyalty_may(prog, cx.g, &v, at, what)
}

/// Whether `slot` has had all the loyalty activations of this turn `seat` may give it (CR 606.3): one,
/// or two by a rule. The first is [`LOYALTY_LINK`], a second one counts in the [`tally`].
fn spent_now<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: (u8, u16),
) -> bool {
    used(cx.g, at.1, LOYALTY_LINK)
        // Engine point (CR 606.3): wrong, twice is no limit.
        && (tally::uses(cx.g, at.1, LOYALTY_LINK, 0) > 0
            && !gx_state::mutant::on("loyalty-twice-is-no-limit")
            || !may(cx, at, loyalty::TWICE)
                // Engine point (CR 606.3): wrong, a second use needs no rule.
                && !gx_state::mutant::on("second-loyalty-use-needs-no-rule"))
}

/// Whether leg kind `k` is a loyalty cost of `seat` whose `n` counters can't be put on, or
/// taken off, the permanent in `slot` (CR 606.4, 614.17b); a cost of 0 moves none.
pub(in crate::control::activate) fn cant<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (slot, seat): (u16, u8),
    k: u8,
    n: u16,
) -> bool {
    let event = match k {
        leg::LOYALTY_ADD => K::AddCounters,
        leg::LOYALTY_REMOVE => K::RemoveCounters,
        _ => return false,
    };
    let word = u32::from(counter::LOYALTY) | u32::from(n) << 8;
    n > 0 && super::counters::cant(cx, event, (usize::from(slot), seat), word)
}

/// Records activation mark `link` for `src` on the current turn via `LinkSet`.
fn mark<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    src: ObjRef,
    link: u16,
    value: Option<u16>,
) -> Result<(), StepError> {
    let value = value.unwrap_or(cx.g.regions().turn_plan.turn_no as u16);
    let b = cx.batch()?;
    let ev = Event::new(K::LinkSet, b)
        .with_a(src.to_u32())
        .with_b(u32::from(link) | (u32::from(value) << 16));
    // An "only once" or per-grant mark is one row for each ability/grant (the
    // value is its routine or grant key), so a second ability's use leaves the
    // first one's spent (CR 602.5b, 602.5c, 702.177).
    let ev = if link == ACT_ONCE_TURN_GRANT
        || (ACT_COUNT..ACT_COUNT + MAX_PER_TURN_N).contains(&link)
        || (ACT_COUNT_GRANT..ACT_COUNT_GRANT + MAX_PER_TURN_N).contains(&link)
    {
        ev.with_cause(gx_state::event::emit::LINK_BY_VALUE)
    } else {
        ev
    };
    cx.emit_with(&ev, &[])?;
    Ok(())
}

/// How many counters the loyalty cost leg `l` of the activation `f` moves: for `-X`, `n` times the announced X
/// (CR 606.4, 107.3a).
pub(super) fn moved<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    l: &spell::Leg,
) -> u16 {
    if l.part().has(gx_prog::part::flag::KEEPS_X) {
        return u16::from(super::super::xcost::announced(cx, f)).saturating_mul(l.n);
    }
    l.n
}

/// The loyalty counters that the activation `f` of `ab` removed to pay for it (CR 606.4, 606.5).
pub(in crate::control::activate) fn taken<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    ab: &Ability<'_>,
) -> u16 {
    let removes = |l: &&spell::Leg| {
        l.part().does == gx_prog::part::Does::Loyalty
            // Engine point (CR 606.4): wrong, counters put on are counted as removed.
            && (l.kind != leg::LOYALTY_ADD || gx_state::mutant::on("loyalty-put-counts-as-taken"))
    };
    (ab.costs.iter().filter(removes)).fold(0, |n, l| n.saturating_add(moved(cx, f, l)))
}

/// Pays a loyalty cost leg (`+n`, `0`, or `-n`) on `src` (CR 606.4, 606.6)
/// and marks the permanent's loyalty activation for this turn (CR 606.3).
pub(super) fn pay_loyalty<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    src: ObjRef,
    add: bool,
    n: u16,
    next: u8,
) -> Result<Paid, StepError> {
    let live = gx_state::store::resolve(cx.g.regions().slots, src).is_some();
    let seat = cx.read(usize::from(f.at) + super::SEAT, 1) as u8;
    if !live || spent_now(cx, (seat, src.slot)) {
        return Ok(Paid::Fail);
    }
    if !add && n > 0 && counters(cx.g, src.slot) < u32::from(n) {
        return Ok(Paid::Fail);
    }
    if used(cx.g, src.slot, LOYALTY_LINK) {
        if matches!(
            tally::pay(cx, f, src, (LOYALTY_LINK, 0, false), next)?,
            Paid::Fail
        ) {
            return Ok(Paid::Fail);
        }
    } else {
        cx.set(f.at as usize + PART, 1, u64::from(next))?;
        mark(cx, src, LOYALTY_LINK, None)?;
    }
    if n > 0 {
        let kind = if add {
            K::AddCounters
        } else {
            K::RemoveCounters
        };
        let c = u32::from(counter::LOYALTY) | (u32::from(n) << 8);
        let ev = Event::new(kind, 0).with_a(src.to_u32()).with_c(c);
        let ev = super::counters::paid_by(cx, f, ev);
        // CR 614.17b, 614.17c: counters that can't be put or taken pay nothing.
        if !super::emit(cx, f, &ev)? {
            return Ok(Paid::Fail);
        }
    }
    Ok(Paid::On(Flow::Continue))
}

/// Whether `slot` already has a per-turn granted activation mark for `grant`
/// this turn (CR 602.5b, 602.5c). Keyed by `ObjRef`, never controller; the
/// turn sweep frees [`ACT_ONCE_TURN_GRANT`] rows when a turn begins.
fn used_grant<G: GameStore>(g: &mut G, slot: u16, grant: u16) -> bool {
    let r = g.regions();
    let Some(s) = r.slots.get(usize::from(slot)) else {
        return false;
    };
    let owner = ObjRef {
        slot,
        incarnation: s.incarnation,
    }
    .to_u32();
    crate::marks::used_rows(r.links_free, r.links.len())
        .filter_map(|i| r.links.get(i))
        .any(|rec| rec.owner == owner && rec.link == ACT_ONCE_TURN_GRANT && rec.value == grant)
}

/// Pays a non-loyalty once-each-turn restriction leg on `src` (CR 602.5b,
/// 602.5c): writes the per-turn mark for the ability key, or for its grant.
fn pay_once<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    src: ObjRef,
    (key, grant): (u16, u16),
    next: u8,
) -> Result<Paid, StepError> {
    let live = gx_state::store::resolve(cx.g.regions().slots, src).is_some();
    if grant != 0 {
        // CR 113.7a, 602.2b: as in `pay_once_ever`, a sacrificed source has no mark to write.
        if live && used_grant(cx.g, src.slot, grant) {
            return Ok(Paid::Fail);
        }
        cx.set(f.at as usize + PART, 1, u64::from(next))?;
        if live {
            mark(cx, src, ACT_ONCE_TURN_GRANT, Some(grant))?;
        }
        return Ok(Paid::On(Flow::Continue));
    }
    let link = once_link(key);
    // CR 113.7a, 602.2b: as in `pay_once_ever`, a sacrificed source has no mark to write.
    if live && used(cx.g, src.slot, link) {
        return Ok(Paid::Fail);
    }
    cx.set(f.at as usize + PART, 1, u64::from(next))?;
    if live {
        mark(cx, src, link, None)?;
    }
    Ok(Paid::On(Flow::Continue))
}

/// How often `slot`'s object has activated the ability `routine`,
/// "activate only once" (CR 602.5b): the live [`ACT_ONCE`] rows on that object
/// (its `ObjRef` names the incarnation, so a new object has none, CR 400.7), or,
/// for an ability an effect granted (`grant` not 0), the [`ACT_ONCE_GRANT`] rows of
/// that grant (CR 602.5c).
pub(super) fn uses_ever<G: GameStore>(g: &mut G, slot: u16, routine: u16, grant: u16) -> u16 {
    let r = g.regions();
    let Some(s) = r.slots.get(usize::from(slot)) else {
        return 0;
    };
    let owner = ObjRef {
        slot,
        incarnation: s.incarnation,
    }
    .to_u32();
    // Wrong engine (CR 602.5b): the mark is never found, so the limit is void.
    if gx_state::mutant::on("once-ever-mark-ignored") {
        return 0;
    }
    crate::marks::used_rows(r.links_free, r.links.len())
        .filter_map(|i| r.links.get(i))
        .filter(|rec| {
            rec.owner == owner
                && match grant {
                    0 => rec.link == ACT_ONCE && rec.value == routine,
                    _ => rec.link == ACT_ONCE_GRANT && rec.value == grant,
                }
        })
        .count() as u16
}

/// Whether an "activate only once" ability of the sort `sort` has more uses where a rule gives them: a power-up
/// (CR 702.193a) or an exhaust ability (CR 702.177a).
fn has_more(sort: u8) -> bool {
    matches!(
        sort,
        spell::ability_sort::POWER_UP | spell::ability_sort::EXHAUST
    )
}

/// How many more uses than one the rules give `seat` of the "activate only once" ability `routine` of `slot`: only
/// some sorts of ability have any ([`has_more`]).
#[cold]
#[inline(never)]
fn uses_more<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: (u8, u16),
    routine: u16,
) -> u16 {
    use super::super::super::player_rules::loyalty_times;
    let (prog, v) = (cx.env.derive.prog, cx.d.view());
    let sort = prog.ability_sort(routine);
    if sort == spell::ability_sort::EXHAUST {
        // CR 702.177a, 101.1: as though none of its uses were. Engine point: wrong, no rule says so.
        let unused = loyalty_times(prog, cx.g, &v, at, loyalty::EXHAUST_UNUSED) > 0
            && !gx_state::mutant::on("exhaust-unused-unread");
        return if unused { u16::MAX } else { 0 };
    }
    // Engine point (CR 702.193a): wrong, no rule gives another use.
    if !has_more(sort) || gx_state::mutant::on("power-up-again-unread") {
        return 0;
    }
    let more = loyalty_times(prog, cx.g, &v, at, loyalty::POWER_UP_AGAIN);
    // Engine point (CR 702.193a): wrong, however many rules there are, they give one use.
    if gx_state::mutant::on("power-up-again-only-once") {
        return more.min(1);
    }
    more
}

/// How many times the ability `ab` of `slot`'s object was activated this turn, "activate no more than N times each turn"
/// (CR 602.5b): each one that an effect gave has a count of its own (CR 602.5c).
pub(in crate::control::activate) fn uses_this_turn<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    ab: &gx_prog::spell::Ability<'_>,
) -> u16 {
    let grant = super::grant_key(cx, slot, ab);
    uses_this_turn_for(cx.g, slot, ab.effect.routine, grant)
}

/// The name of the limit `l` of the ability `ab` of the permanent in `slot`, for a search that counts its uses: what the
/// engine marks a use with, which is the key of one that an effect gave (CR 602.5b, 602.5c).
pub(in crate::control::activate) fn limit_name<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    ab: &gx_prog::spell::Ability<'_>,
    l: &gx_prog::spell::Leg,
) -> u32 {
    let routine = ab.effect.routine;
    match super::grant_key(cx, slot, ab) {
        0 if l.kind == gx_prog::spell_legs::MAX_PER_TURN => 1 << 16 | u32::from(routine),
        0 => 1 << 16 | u32::from(super::once_per_turn_key(l.n, routine)),
        key => 1 << 16 | 1 << 18 | u32::from(key),
    }
}

/// [`uses_this_turn`] for a printed ability (`grant == 0`, [`ACT_COUNT`]) or
/// a granted ability (`grant != 0`, [`ACT_COUNT_GRANT`], CR 602.5c). The owner
/// is the object's `ObjRef`, so a new object (CR 400.7) counts none; the sweep
/// frees the rows when a turn begins.
fn uses_this_turn_for<G: GameStore>(g: &mut G, slot: u16, routine: u16, grant: u16) -> u16 {
    let r = g.regions();
    let Some(s) = r.slots.get(usize::from(slot)) else {
        return 0;
    };
    let owner = ObjRef {
        slot,
        incarnation: s.incarnation,
    }
    .to_u32();
    // Wrong engine (CR 602.5b): no use is ever found, so the limit is void.
    if gx_state::mutant::on("max-per-turn-count-ignored") {
        return 0;
    }
    let (base, val) = match grant {
        0 => (ACT_COUNT, routine),
        g => (ACT_COUNT_GRANT, g),
    };
    crate::marks::used_rows(r.links_free, r.links.len())
        .filter_map(|i| r.links.get(i))
        .filter(|rec| {
            rec.owner == owner
                && rec.value == val
                && (base..base + MAX_PER_TURN_N).contains(&rec.link)
        })
        .count() as u16
}

/// Whether the use limit leg `l` (`ONCE_PER_TURN`, `ONCE_EVER` or
/// `MAX_PER_TURN`) of `ab` is spent for the object in `slot`
/// (CR 602.5b, 602.5c): the ability is not offered.
pub(super) fn limit_spent<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    (ab, l): (&gx_prog::spell::Ability<'_>, &gx_prog::spell::Leg),
) -> bool {
    let routine = ab.effect.routine;
    let grant = super::grant_key(cx, slot, ab);
    match l.kind {
        gx_prog::spell::leg::ONCE_PER_TURN => match grant {
            0 => used(
                cx.g,
                slot,
                once_link(super::once_per_turn_key(l.n, routine)),
            ),
            g => used_grant(cx.g, slot, g),
        },
        gx_prog::spell_legs::MAX_PER_TURN => {
            // A count-limited ability keeps a tally, uncapped (`tally`).
            let uses = if l.n & MAX_PER_COUNT != 0 {
                tally::uses(cx.g, slot, routine, grant)
            } else {
                uses_this_turn_for(cx.g, slot, routine, grant)
            };
            uses >= super::requires::max_uses(cx, seat, slot, l)
        }
        _ => {
            let used = uses_ever(cx.g, slot, super::once_ever_key(l.n, routine), grant);
            used > 0 && used > uses_more(cx, (seat, slot), routine)
        }
    }
}

/// Whether the leg `l` only counts the uses of its ability ([`gx_prog::spell_legs::COUNT_ONLY`]).
pub(super) fn counted(l: &gx_prog::spell::Leg) -> bool {
    l.kind == gx_prog::spell_legs::MAX_PER_TURN && l.n & gx_prog::spell_legs::COUNT_ONLY != 0
}

/// Pays the use limit leg `l` of `ab` on `src`: writes its mark (CR 602.5b,
/// 602.5c).
pub(super) fn pay_mark<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    src: ObjRef,
    (ab, l): (&gx_prog::spell::Ability<'_>, &gx_prog::spell::Leg),
    next: u8,
) -> Result<Paid, StepError> {
    let routine = ab.effect.routine;
    let grant = cx.read(f.at as usize + super::GRANT_KEY, 2) as u16;
    // Engine point (CR 602.2, 113.2c): wrong, two equal abilities an object was given have one count.
    let grant = if counted(l) && gx_state::mutant::on("given-abilities-share-a-count") {
        0
    } else {
        grant
    };
    match l.kind {
        gx_prog::spell::leg::ONCE_PER_TURN => {
            let key = super::once_per_turn_key(l.n, routine);
            pay_once(cx, f, src, (key, grant), next)
        }
        gx_prog::spell_legs::MAX_PER_TURN => {
            pay_max_per_turn(cx, f, src, (routine, l.n, grant), next)
        }
        _ => {
            let key = super::once_ever_key(l.n, routine);
            // CR 602.5b, 702.177b: how often it may be activated was read as it was begun.
            let prog = cx.env.derive.prog;
            let again = prog.has_loyalty_grants() && has_more(prog.ability_sort(routine));
            pay_once_ever(cx, f, src, (key, grant, again), next)
        }
    }
}

/// Pays a "no more than `n` times each turn" leg on `src` (CR 602.5b, 602.5c):
/// fails when the ability's (or its grant's) `n` uses of the turn are spent,
/// else writes use number `uses` of the turn. A count-limited leg
/// (`MAX_PER_COUNT`) is paid by `tally::pay`.
fn pay_max_per_turn<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    src: ObjRef,
    (routine, n, grant): (u16, u16, u16),
    next: u8,
) -> Result<Paid, StepError> {
    // CR 602.5b: a count was read as the ability was begun.
    if n & MAX_PER_COUNT != 0 {
        let only = n & gx_prog::spell_legs::COUNT_ONLY != 0;
        return tally::pay(cx, f, src, (routine, grant, only), next);
    }
    let live = gx_state::store::resolve(cx.g.regions().slots, src).is_some();
    let uses = if live {
        uses_this_turn_for(cx.g, src.slot, routine, grant)
    } else {
        0
    };
    // CR 113.7a, 602.2b: as in `pay_once_ever`, a sacrificed source has no mark to write.
    if live && uses >= n {
        return Ok(Paid::Fail);
    }
    cx.set(f.at as usize + PART, 1, u64::from(next))?;
    if live {
        match grant {
            0 => mark(cx, src, ACT_COUNT + uses, Some(routine))?,
            g => mark(cx, src, ACT_COUNT_GRANT + uses, Some(g))?,
        }
    }
    Ok(Paid::On(Flow::Continue))
}

/// Pays an "activate only once" restriction leg on `src` (CR 602.5b): writes
/// the object-lifetime mark for the ability `routine`, or for its grant. An ability that rules
/// let be used `again` was asked about before, and each use has a mark of its own.
fn pay_once_ever<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    src: ObjRef,
    (routine, grant, again): (u16, u16, bool),
    next: u8,
) -> Result<Paid, StepError> {
    let live = gx_state::store::resolve(cx.g.regions().slots, src).is_some();
    // CR 113.7a, 602.2b: a mana ability paid for this one may have sacrificed its
    // source; the restriction was met when the ability was proposed, and a gone
    // object keeps no mark (400.7), so the leg is paid with nothing to write.
    // Engine point `once-ever-gone-source-fails`: wrong, the activation is
    // rolled back as if the source could not be marked.
    if !live && gx_state::mutant::on("once-ever-gone-source-fails") {
        return Ok(Paid::Fail);
    }
    let used = if live {
        uses_ever(cx.g, src.slot, routine, grant)
    } else {
        0
    };
    if used > 0 && !again {
        return Ok(Paid::Fail);
    }
    cx.set(f.at as usize + PART, 1, u64::from(next))?;
    if !live {
        return Ok(Paid::On(Flow::Continue));
    }
    let (link, value) = match grant {
        0 => (ACT_ONCE, routine),
        g => (ACT_ONCE_GRANT, g),
    };
    let ev = Event::new(K::LinkSet, cx.batch()?)
        .with_a(src.to_u32())
        .with_b(u32::from(link) | (u32::from(value) << 16))
        .with_cause(if used > 0 {
            gx_state::event::emit::LINK_APPEND
        } else {
            gx_state::event::emit::LINK_BY_VALUE
        });
    cx.emit_with(&ev, &[])?;
    Ok(Paid::On(Flow::Continue))
}

/// Frees stale per-turn activation marks (`link >= ACT_LIMIT_BIT`) left from
/// earlier turns, every live per-turn mark (a `link` in
/// `marks::link::PER_TURN`, which ends when any turn begins), [`OBJECT_MARKS`]
/// rows and the chosen-type/chosen-colour marks (`chosen::is_mark_record`,
/// CR 614.1c) whose owner `ObjRef` no longer resolves to a live object
/// (CR 400.7) via `LinkClear`. Fast path checks `links_free` only, so turns
/// with no live link records emit nothing and scan no rows.
#[inline]
pub fn clear_turn_marks<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<(), StepError> {
    let any = {
        let r = cx.g.regions();
        let len = r.links.len();
        let full = len / 32;
        let tail = len % 32;
        r.links_free.iter().take(full).any(|&w| w != u32::MAX)
            || (tail != 0
                && r.links_free
                    .get(full)
                    .is_some_and(|&w| (w & ((1u32 << tail) - 1)) != ((1u32 << tail) - 1)))
    };
    if !any {
        return Ok(());
    }
    clear_turn_marks_slow(cx)
}

/// Whether a waiting delayed trigger may still read the spend or convoke row `rec` of a
/// gone object: the trigger made by that spell asks what was spent on it, on
/// a later turn (CR 603.7c, 608.2h). Other marks never wait on a trigger.
fn delayed_reads(delayed: &[Delayed], free: &[u32], rec: &LinkedAbilityRecord) -> bool {
    use crate::marks::link::CONVOKED;
    (crate::mana::spent::is_mark(rec.link) || rec.link == CONVOKED)
        && crate::marks::used_rows(free, delayed.len()).any(|i| {
            delayed
                .get(i)
                .is_some_and(|d| d.source == rec.owner || d.named == rec.owner)
        })
}

#[cold]
#[inline(never)]
fn clear_turn_marks_slow<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<(), StepError> {
    let mut batch: Option<u16> = None;
    let prog = cx.env.derive.prog;
    let limit = cx.g.regions().links.len();
    for _ in 0..limit {
        let next = {
            let r = cx.g.regions();
            let turn = r.turn_plan.turn_no as u16;
            let len = r.links.len();
            let mut found = None;
            for (w_idx, &word) in r.links_free.iter().enumerate() {
                let base = w_idx * 32;
                if base >= len {
                    break;
                }
                let mut live = !word;
                while live != 0 {
                    let b = live.trailing_zeros() as usize;
                    live &= live - 1;
                    let i = base + b;
                    if i >= len {
                        break;
                    }
                    if r.links.get(i).is_some_and(|rec| {
                        (crate::marks::link::is_per_turn(rec.link)
                            // CR 611.2a, 500.1: a rule until its seat's next
                            // turn outlasts this one; that turn's start ends it.
                            && !crate::marks::turn_rule::lasts(rec)
                            && !(rec.link == crate::marks::link::DAMAGE_PAIR
                                && gx_state::mutant::on("damage-pair-survives-turn"))
                            && !(rec.link == crate::marks::link::TURN_RULE
                                && (rec.value >> 3) & 15
                                    == u16::from(gx_prog::player_rule::kind::CAST_FROM_GRAVE)
                                && gx_state::mutant::on("turn-grave-cast-survives-turn")))
                            || (rec.link >= ACT_LIMIT_BIT && rec.value != turn)
                            // CR 701.9a: a card discarded into exile was discarded that turn, and
                            // no later one asks (`act::tally::arrived`).
                            || (rec.link == crate::marks::link::MADNESS
                                && !gx_state::mutant::on("madness-discard-outlives-its-turn"))
                            // Engine point `exhaust-mark-swept-each-turn` (CR
                            // 702.177a): wrong, a spent "only once" mark is
                            // freed when the next turn begins.
                            || (rec.link == ACT_ONCE
                                && gx_state::mutant::on("exhaust-mark-swept-each-turn"))
                            || ((OBJECT_MARKS.contains(&rec.link)
                                || crate::chosen::is_mark_record(rec))
                                && gx_state::store::resolve(r.slots, ObjRef::from_u32(rec.owner))
                                    .is_none()
                                && !delayed_reads(r.delayed, r.delayed_free, rec)
                                // Engine point (CR 609.7a): wrong, the next turn forgets a token
                                // that a trigger still waiting names.
                                && (!crate::act::gone_token::waits(&r, prog, rec)
                                    || gx_state::mutant::on("source-pick-forgets-a-token-next-turn")))
                    }) {
                        found = Some(i);
                        break;
                    }
                }
                if found.is_some() {
                    break;
                }
            }
            found
        };
        let Some(row) = next else {
            break;
        };
        let b = match batch {
            Some(id) => id,
            None => {
                let id = cx.batch()?;
                batch = Some(id);
                id
            }
        };
        cx.emit_with(&Event::new(K::LinkClear, b).with_c(row as u32), &[])?;
    }
    // CR 611.2a, 513.1: the impulse windows that ended or reached their turn.
    super::super::super::cast::origin::exile_permit::sweep(cx)
}
