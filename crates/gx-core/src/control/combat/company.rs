//! `gx-core::control::combat::company`: the attackers of a declaration judged as one set
//! (CR 508.1c, 508.1d) while a check says who may attack together ([`Company`]).
//!
//! Attackers are declared one at a time in slot order. So an attack is offered only if creatures
//! after it can complete the declaration to one that disobeys no restriction and obeys as many
//! requirements as any legal declaration does, and the declaration may end only when it is one.
//! Every legal declaration is reached. One has to be taken back only when two creatures that must
//! both pay to attack tap for the same mana ([`attack`]'s `give_up`, CR 734.1).
//!
//! What the best completion obeys is found by cases ([`most`]). A set with a creature that has a
//! limit holds at most two creatures: those sets are tried. A set without one is the largest there
//! is, less the creatures that lack company ([`Company::settled`]), as one more attacker never takes
//! company or a requirement away from another.
//!
//! No player has to pay a cost to obey a requirement (CR 508.1d). A creature that attacks nobody for
//! free counts as company only if its cost can be paid beside the others'.
//!
//! Design: [10-combat.md](../../../../../docs/hld/10-combat.md) ("Company"). A game without such a
//! check never comes here.

use gx_prog::spell::Pips;
use gx_state::event::emit::{combat_flag, combat_role};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::status;

use super::attack::{self, Scan};
use super::checks::company::{Company, NOBODY, count, with, without};
use super::checks::{self, Active, Defending, Due};
use super::require::Pref;
use super::with_one::{Losses, NOBODYS, NOWHERE, SEATS, WithOne};
use super::{SlotSet, TARGET_OBJ, Unit, afford, has_slot, members, require, set_slot};
use crate::control::{Ctx, GameStore, StepError};

/// How many requirements each creature obeys if it attacks where it obeys the most for free.
type Worth = [u8; super::super::activate::SLOT_WORDS * 32];

/// What each creature gives up of those to attack the players whom a rule names.
type Lost = [Losses; super::super::activate::SLOT_WORDS * 32];

/// Creatures with a cost to attack that one offer may count as company.
const PAID: u8 = 2;

fn worth(of: &Worth, slot: usize) -> i32 {
    of.get(slot).copied().map_or(0, i32::from)
}

/// What a declaration is worth: the requirements of each creature, and those of its player.
struct Value {
    worth: Worth,
    lost: Lost,
    one: WithOne,
}

impl Value {
    /// The most that the creatures `more` obey beside `fixed`, which attack the players in `on`, with
    /// the requirements of the player that all of them obey.
    fn of(&self, fixed: &SlotSet, on: u8, more: &SlotSet) -> i32 {
        let own: i32 = members(more, 0).map(|s| worth(&self.worth, s)).sum();
        if !self.one.any() {
            return own;
        }
        let some = *fixed != NOBODY || *more != NOBODY;
        own + self.one.obeyed(some, on) + self.one.gain(more, on, &self.lost)
    }
}

/// The most requirements that creatures of `free` obey beside `fixed`, which attack the players in `on`, and
/// those of the player that all of them obey, if they are chosen so that the two together may be declared;
/// `None` if they can't be.
fn most(co: &Company, (fixed, on): (&SlotSet, u8), free: &SlotSet, of: &Value) -> Option<i32> {
    let free = without(free, fixed);
    let limited = with(&co.one, &co.two);
    let mut best: Option<i32> = None;
    let mut keep = |v: i32| best = Some(best.map_or(v, |b| b.max(v)));
    let set = co.settled(&with(fixed, &free));
    if without(fixed, &set) == NOBODY {
        keep(of.of(fixed, on, &without(&set, fixed)));
    }
    if without(&with(fixed, &free), &limited) != with(fixed, &free) {
        if co.legal(fixed) {
            keep(of.of(fixed, on, &NOBODY));
        }
        // Two attack together only if neither attacks alone.
        let pairs = without(&free, &co.one);
        for a in members(&free, 0).filter(|_| count(fixed) < 2) {
            let mut one = *fixed;
            set_slot(&mut one, a as u16);
            if co.legal(&one) {
                keep(of.of(fixed, on, &without(&one, fixed)));
            }
            for b in
                members(&pairs, a + 1).filter(|_| *fixed == NOBODY && has_slot(&pairs, a as u16))
            {
                let mut two = one;
                set_slot(&mut two, b as u16);
                if co.legal(&two) {
                    keep(of.of(fixed, on, &two));
                }
            }
        }
    }
    best
}

/// The declaration of one listing: what is declared, and who could be.
pub(super) struct Whole {
    co: Company,
    declared: SlotSet,
    /// Who could attack for free as the declaration began, and who is declared.
    free: SlotSet,
    /// Who could attack, but only for a cost.
    taxed: SlotSet,
    value: Value,
    /// The players the declared creatures attack, of those whom a rule names.
    on: u8,
    /// The requirements of their own that the declared creatures obey where they attack.
    have: i32,
    /// The requirements a declaration must obey.
    need: i32,
}

/// What an attack of one creature does to the declaration.
pub(super) struct Fit {
    /// For an attack on each player whom a rule names, and last for one on nobody that a rule names: the
    /// requirements obeyed by the declared creatures and the best completion, `None` if the creature can't be
    /// declared; and the most that any declaration with this creature obeys beside it.
    others: [(Option<i32>, i32); SEATS + 1],
    need: i32,
}

/// Engine point (CR 508.1d): wrong, a requirement does not count while there is a check.
fn unread() -> bool {
    gx_state::mutant::on("company-requirements-unread")
}

impl Fit {
    /// Whether the creature may attack where it obeys `n` requirements. A cost that is paid by choice
    /// counts for what it obeys, in every declaration it is compared with. `on` is whom it attacks
    /// ([`WithOne::place`]).
    pub(super) fn allows(&self, n: u8, on: u8) -> bool {
        let n = i32::from(n);
        let free = unread();
        let (others, beside) = (self.others.get(usize::from(on)).copied()).unwrap_or((None, 0));
        others.is_some_and(|o| free || o + n >= self.need.max(beside + n))
    }
}

/// The least a creature pays to attack, if it may attack at all, no cost before one of {0} (CR 508.1b, 508.1c,
/// 508.1h).
fn cheapest<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    scan: &Scan,
    u: &Unit,
) -> Option<Due> {
    let total = |d: &Due| (d.pips.iter().map(|&x| u32::from(x)).sum::<u32>(), !d.free());
    let mut least: Option<Due> = None;
    let mut to = |cx: &mut Ctx<'_, '_, J, L, G, C>, d: Defending| {
        if scan.active.may_attack(cx, u, d) {
            let cost = scan.active.attack_cost(cx, u, d);
            if least.is_none_or(|l| total(&cost) < total(&l)) {
                least = Some(cost);
            }
        }
    };
    let live = cx.live_mask();
    for s in (0..cx.seats() as u8).filter(|&s| s != scan.seat && live & (1 << s) != 0) {
        to(cx, Defending::Player(s));
    }
    for p in members(&scan.walkers, 0) {
        if let Some(d) = super::unit(cx, p).and_then(|w| Active::of_walker(&w)) {
            to(cx, d);
        }
    }
    least
}

/// The target of `u`, if it is a declared attacker and was not put onto the battlefield attacking
/// (CR 508.4).
fn declared<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    u: &Unit,
) -> Option<u32> {
    if u.status & status::ATTACKING == 0 {
        return None;
    }
    let me = u.obj.to_u32();
    let row = (0..super::n_rows(cx.g)).find_map(|i| super::row(cx.g, i).filter(|c| c.obj == me))?;
    (row.flags & combat_flag::ENTERED == 0 && super::is(cx.g, &row, combat_role::ATTACKER))
        .then_some(row.target)
}

/// The most requirements that `u` can obey by attacking, and how many it does with the target it has
/// (CR 508.1d); then what it gives up of those to attack each player whom a rule names, and whom it attacks.
fn obeys<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    scan: &Scan,
    u: &Unit,
    target: Option<u32>,
) -> (u8, u8, Losses, u8) {
    let at = target.map(|t| match (t as usize) < cx.seats() {
        true => t,
        false => TARGET_OBJ + u32::from(ObjRef::from_u32(t).slot),
    });
    let on = at.map_or(NOBODYS, |t| scan.one.place(cx, t));
    let p = (require::required(cx, u) || scan.active.has_attack_reqs())
        .then(|| require::pref(cx, u, scan.seat, &scan.walkers, &scan.active));
    let got = p.as_ref().zip(at).map_or(0, |(p, t)| p.obeyed(t));
    let best = p.as_ref().map_or(0, Pref::best).max(got);
    let losses = scan.one.losses(cx, scan, u, (best, p.as_ref()));
    (best, got, losses, on)
}

impl Whole {
    /// Reads the declaration of `scan`'s seat. `None` while no check says who may attack together.
    #[inline]
    pub(super) fn of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        field: &SlotSet,
        scan: &Scan,
        unless: &mut super::rule::UnlessCache,
    ) -> Option<Self> {
        (scan.active.has_attack_company() || scan.one.any())
            .then(|| Self::read(cx, field, scan, unless))
    }

    #[cold]
    #[inline(never)]
    fn read<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        field: &SlotSet,
        scan: &Scan,
        unless: &mut super::rule::UnlessCache,
    ) -> Self {
        let asked = attack::possible(cx, scan.seat, &scan.active) || scan.one.any();
        let mut out = Self {
            co: Company::NONE,
            declared: NOBODY,
            free: NOBODY,
            taxed: NOBODY,
            value: Value {
                worth: [0; _],
                lost: [NOWHERE; _],
                one: scan.one,
            },
            on: 0,
            have: 0,
            need: 0,
        };
        for slot in members(field, 0) {
            let Some(u) = super::unit(cx, slot) else {
                continue;
            };
            let target = declared(cx, &u);
            if target.is_none() && !attack::candidate(cx, &scan.active, &u, scan.seat, unless) {
                continue;
            }
            let (n, got, losses, on) = if asked {
                obeys(cx, scan, &u, target)
            } else {
                (0, 0, NOWHERE, NOBODYS)
            };
            out.have += i32::from(got);
            out.on |= place(on);
            if let Some(w) = out.value.worth.get_mut(slot) {
                *w = n;
            }
            if let Some(w) = out.value.lost.get_mut(slot) {
                *w = losses;
            }
            let at = u.obj.slot;
            if target.is_some() {
                set_slot(&mut out.declared, at);
                set_slot(&mut out.free, at);
            } else if let Some(cost) = cheapest(cx, scan, &u) {
                let to = if cost.free() {
                    &mut out.free
                } else {
                    &mut out.taxed
                };
                set_slot(to, at);
            }
        }
        out.co = scan.active.company(cx, false, &with(&out.free, &out.taxed));
        out.need = most(&out.co, (&NOBODY, 0), &out.free, &out.value).unwrap_or(0);
        out
    }

    /// Whether the declaration may end as it is.
    pub(super) fn done(&self) -> bool {
        let obeyed = self.have + self.value.of(&self.declared, self.on, &NOBODY);
        self.co.legal(&self.declared) && (obeyed >= self.need || unread())
    }

    /// Whether it may still end well with creatures from slot `from` on that are not in `out`.
    pub(super) fn goes_on(&self, from: usize, out: &SlotSet) -> bool {
        let later = without(&after(&self.free, from), out);
        most(&self.co, (&self.declared, self.on), &later, &self.value)
            .is_some_and(|n| self.have + n >= self.need)
    }

    /// What an attack of `u` does, if creatures from slot `from` on that are not in `out` may follow.
    pub(super) fn fit<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        scan: &Scan,
        u: &Unit,
        rest: (usize, &SlotSet),
    ) -> Result<Fit, StepError> {
        let mut fit = Fit {
            others: [(None, 0); SEATS + 1],
            need: self.need,
        };
        for on in self.value.one.named().chain([NOBODYS]) {
            let one = self.fit_on(cx, scan, u, rest, on)?;
            if let Some(o) = fit.others.get_mut(usize::from(on)) {
                *o = one;
            }
        }
        Ok(fit)
    }

    /// [`Fit::others`] for an attack on `on`.
    fn fit_on<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        scan: &Scan,
        u: &Unit,
        (from, out): (usize, &SlotSet),
        on: u8,
    ) -> Result<(Option<i32>, i32), StepError> {
        let all = self.on | place(on);
        let mut me = NOBODY;
        set_slot(&mut me, u.obj.slot);
        let set = with(&self.declared, &me);
        let later = without(&after(&self.free, from), out);
        let mut paid = NOBODY;
        let mut others = most(&self.co, (&set, all), &later, &self.value);
        if others.is_none() && scan.active.has_attack_costs() && attack::counts_paid(cx) {
            let taxed = without(&after(&self.taxed, from), out);
            let mut base = scan.base_cost;
            if let Some(cost) = cheapest(cx, scan, u) {
                checks::add_pips(&mut base, &cost.pips);
            }
            let first = Paid {
                set,
                on: all,
                base,
                u: *u,
                left: PAID,
            };
            if let Some((n, by)) = self.paid(cx, scan, (&taxed, &later), first)? {
                (others, paid) = (Some(n), by);
            }
        }
        let me = (&with(&me, &paid), place(on));
        let beside = most(&self.co, me, &self.free, &self.value);
        Ok((others.map(|n| n + self.have), beside.unwrap_or(0)))
    }

    /// The best completion with company that has a cost, and who that is.
    #[cold]
    fn paid<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        scan: &Scan,
        (taxed, later): (&SlotSet, &SlotSet),
        by: Paid,
    ) -> Result<Option<(i32, SlotSet)>, StepError> {
        let mut best: Option<(i32, SlotSet)> = None;
        for slot in members(taxed, 0) {
            let Some(u) = super::unit(cx, slot) else {
                continue;
            };
            let Some(Due { pips: cost, .. }) = cheapest(cx, scan, &u) else {
                continue;
            };
            let mut base = by.base;
            checks::add_pips(&mut base, &cost);
            let seat = scan.seat;
            // Both are tapped before the cost is paid (CR 508.1f): each is asked with the total.
            if !afford::can_afford_once(cx, (seat, &u), (&by.base, &cost))?
                || !afford::can_afford_once(cx, (seat, &by.u), (&Pips::default(), &base))?
            {
                continue;
            }
            let mut me = NOBODY;
            set_slot(&mut me, u.obj.slot);
            let set = with(&by.set, &me);
            let mut found = most(&self.co, (&set, by.on), later, &self.value).map(|n| (n, me));
            if found.is_none() && by.left > 1 {
                let next = Paid {
                    set,
                    on: by.on,
                    base,
                    u,
                    left: by.left - 1,
                };
                let rest = after(taxed, slot + 1);
                found = self
                    .paid(cx, scan, (&rest, later), next)?
                    .map(|(n, more)| (n, with(&me, &more)));
            }
            if let Some(f) = found
                && best.is_none_or(|b| f.0 > b.0)
            {
                best = found;
            }
        }
        Ok(best)
    }
}

/// The attackers an offer counts on so far: the set, what they cost together, the last of them, and
/// how many more with a cost may join.
struct Paid {
    set: SlotSet,
    /// The players they attack, of those whom a rule names.
    on: u8,
    base: Pips,
    u: Unit,
    left: u8,
}

/// The bit of a place that [`WithOne::place`] gives, none for the last.
fn place(on: u8) -> u8 {
    1u8.checked_shl(on.into()).unwrap_or(0)
}

/// The creatures of `set` from slot `from` on.
fn after(set: &SlotSet, from: usize) -> SlotSet {
    let mut out = NOBODY;
    members(set, from).for_each(|s| set_slot(&mut out, s as u16));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every subset of the creatures that may still attack, judged as one set.
    fn every(co: &Company, fixed: &SlotSet, free: &SlotSet, of: &Worth) -> Option<i32> {
        let slots = || members(free, 0).filter(|&s| !has_slot(fixed, s as u16));
        let n = slots().count();
        (0u32..1 << n)
            .filter_map(|m| {
                let mut set = *fixed;
                let mut v = 0;
                for (_, s) in slots().enumerate().filter(|(i, _)| m >> i & 1 != 0) {
                    set_slot(&mut set, s as u16);
                    v += worth(of, s);
                }
                co.legal(&set).then_some(v)
            })
            .max()
    }

    #[test]
    fn the_best_attack_matches_every_declaration() {
        let mut x = 0x9e37_79b9_7f4a_7c15u64;
        let mut rng = |n: u64| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x % n
        };
        let (mut limits, mut never) = (0, 0);
        for board in 0..20_000 {
            let mut co = Company::NONE;
            let (mut fixed, mut free, mut of) = (NOBODY, NOBODY, [0u8; _]);
            for s in 0..8u16 {
                let to = match rng(8) {
                    0 => &mut fixed,
                    7 => continue,
                    _ => &mut free,
                };
                set_slot(to, s);
                of[usize::from(s)] = rng(3) as u8;
                match rng(9) {
                    0 => set_slot(&mut co.one, s),
                    1 => set_slot(&mut co.two, s),
                    2..=4 => {
                        let mut others = NOBODY;
                        (0..8)
                            .filter(|_| rng(2) == 0)
                            .for_each(|o| set_slot(&mut others, o));
                        assert!(co.need(s, 1 + rng(2) as u8, others));
                    }
                    _ => {}
                }
            }
            let want = every(&co, &fixed, &free, &of);
            let value = Value {
                worth: of,
                lost: [NOWHERE; _],
                one: WithOne::default(),
            };
            let got = most(&co, (&fixed, 0), &free, &value);
            assert_eq!(got, want, "board {board}");
            limits += u32::from(co.crowded(&with(&fixed, &free)).is_some());
            never += u32::from(want.is_none());
        }
        assert!(limits > 1000 && never > 1000, "{limits} {never}");
    }

    /// CR 508.1d: the requirements of the player are weighed against those of the creatures, over every way that
    /// four creatures can attack three players or stay at home.
    #[test]
    fn the_best_attack_with_one_matches_every_declaration() {
        let mut x = 0x2545_f491_4f6c_dd1du64;
        let mut rng = |n: u64| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x % n) as u8
        };
        let mut given_up = 0;
        for board in 0..4_000 {
            let mut on = [0u8; SEATS];
            on.iter_mut().take(3).for_each(|n| *n = rng(3));
            let one = WithOne::made(rng(2), on);
            let named = (0..3).fold(0u8, |m, s| m | u8::from(on[s] > 0) << s);
            // What each creature obeys of its own at each player.
            let (mut own, mut free) = ([[0u8; 3]; 4], NOBODY);
            let mut value = Value {
                worth: [0; _],
                lost: [NOWHERE; _],
                one,
            };
            for (c, at) in own.iter_mut().enumerate() {
                set_slot(&mut free, c as u16);
                at.iter_mut().for_each(|n| *n = rng(3));
                let best = at.iter().copied().max().unwrap_or(0);
                value.worth[c] = best;
                for (s, n) in at.iter().enumerate().filter(|(s, _)| on[*s] > 0) {
                    value.lost[c][s] = best - n;
                }
            }
            let (mut want, mut selfish) = (0, 0);
            for way in 0u32..256 {
                let to = |c: usize| (way >> (2 * c) & 3) as usize;
                let (mut n, mut hit, mut best) = (0, 0u8, true);
                for (c, at) in own.iter().enumerate().filter(|(c, _)| to(*c) < 3) {
                    n += i32::from(at[to(c)]);
                    hit |= 1 << to(c);
                    best &= at[to(c)] == value.worth[c];
                }
                n += one.obeyed(hit != 0, hit & named);
                want = want.max(n);
                if best {
                    selfish = selfish.max(n);
                }
            }
            let got = most(&Company::NONE, (&NOBODY, 0), &free, &value);
            assert_eq!(got, Some(want), "board {board}");
            given_up += u32::from(selfish < want);
        }
        assert!(given_up > 100, "{given_up}");
    }
}
