//! Several prevention shields and several sources of damage dealt at once
//! (CR 615.7, 616.1): which answers for one damage row leave a legal end.
//!
//! Each 1 damage is prevented while a shield that applies to it has something
//! left; the affected player chooses which damage that is. So an end is legal
//! when no damage is left that a shield with something left could prevent, and
//! a shield prevents less of a source than it could only when the rest of it is
//! used up on other sources. An answer is legal when some legal end follows it.
//! That is a matching of shields to damage rows, not a sum: a shield may apply
//! to only some of the sources. Only the shields and damage linked to the open row,
//! directly or through each other, are weighed ([`Contest::gather`]). A board
//! with more than [`SHIELDS`] or [`GROUPS`] of them asks no split: every candidate
//! applies for as much as it can.
//!
//! What earlier answers of the batch promised is read from the staged rows
//! ([`Contest::promises`]), so nothing is stored for it: a shield passed over
//! for damage that stays, or used in part, must be used up by the later rows.
//!
//! Another effect that changes the damage (CR 616.1) counts in the order that
//! helps: what a row can still take is its amount after every increase, what
//! must be prevented of it is its amount after every other reduction.

use super::matching::{Flow, GROUPS, SHIELDS, nth};
use super::{
    Bits, EMPTY, Event, K, NIL, Reads, ReplEntry, ReplIndex, Rows, SHIELD_ALL, View, amount,
    amount_after, probe, repl_index, routine, shield, source,
};
use gx_state::event::EmitStore;
use gx_view::derive::Source;

/// A shield whose amount cannot be used up.
const ENDLESS: u32 = u32::MAX;

/// How candidate `i` may apply to the row.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Apply {
    /// Not at all: no legal end would follow.
    No,
    /// For as much as it can.
    Full,
    /// For an amount of this inclusive range, `1 <= lo <= hi <= 255`.
    Split(u8, u8),
    /// For as much as it can, or for a part in this inclusive range. Its list starts as that of
    /// [`Self::Full`] does, so an index into that list, in a save or a recording, means the same.
    Parts(u8, u8),
}

/// The answers one candidate allows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Offer {
    pub(crate) apply: Apply,
    pub(crate) decline: bool,
}

const FULL: Offer = Offer {
    apply: Apply::Full,
    decline: false,
};

/// Later damage rows the same shields apply to.
#[derive(Clone, Copy)]
struct Group {
    /// The shields that apply, by place in [`Contest::ids`].
    mask: u32,
    /// The damage they can prevent.
    room: u32,
    /// Its source where a "next time" shield applies, which serves one source (CR 615.8).
    source: Option<u32>,
    /// Some of it is dealt by another source than the open row's.
    elsewhere: bool,
    /// Some of it is dealt to another recipient than the open row's: a shield of several
    /// recipients is shared between them too, even of one source.
    beside: bool,
    /// The part of `room` that is dealt unless a shield prevents it: no protection covers it
    /// and it is from another source or to another recipient. Counted only where the open row is `protected`.
    exposed: u32,
}

/// The open damage row and what the batch's shields can still do.
pub(crate) struct Contest {
    ids: [u16; SHIELDS],
    /// What is left of each shield; 1 for an unused "next time" shield.
    left: [u32; SHIELDS],
    /// Bit `k`: a "next time" shield (CR 615.8), which serves one source.
    once: u32,
    n: usize,
    groups: [Group; GROUPS],
    n_groups: usize,
    /// The shields that must be used up (see the module doc).
    owed: u32,
    /// The row's amount and source, its shields not yet applied or passed over,
    /// and every shield that applies to it.
    here: u32,
    source: Option<u32>,
    /// Whom the row's damage is dealt to.
    to: u32,
    open: u32,
    all: u32,
    /// The other effects on the row not yet applied.
    others: Bits,
    /// Protection prevents what the shields leave (CR 702.16e).
    protected: bool,
}

/// What an effect other than a shield makes of `n` damage; 0 also when the
/// damage goes elsewhere or something else happens instead.
fn changed(e: &ReplEntry, n: u32) -> u32 {
    if let Some(left) = amount_after(K::DamageDealt, e.routine, n) {
        return left;
    }
    match routine::form(e.routine) {
        routine::DROP
        | routine::PREVENT
        | routine::COUNTER_INSTEAD
        | routine::GAIN_INSTEAD
        | routine::UMBRA_ARMOR => 0,
        _ => n,
    }
}

/// Whether entry `e` is a shield whose use is counted on `ev`: a redirect
/// shield always counts (CR 614.9, 615.12), while a prevention shield counts
/// only when `ev` can be prevented (CR 615.7).
fn counted_for(e: &ReplEntry, ev: &Event) -> bool {
    if e.shield == NIL {
        return false;
    }
    match routine::damage_kind(e.routine) {
        routine::DamageKind::Redirect => true,
        routine::DamageKind::Shield | routine::DamageKind::ShieldRider => {
            !shield::unpreventable(Some(ev))
        }
        _ => false,
    }
}

/// Runs `f` on each entry of `set`.
fn each(set: &Bits, mut f: impl FnMut(usize)) {
    let mut m = *set;
    while let Some(i) = repl_index::first(&m) {
        repl_index::remove(&mut m, i);
        f(i);
    }
}

/// The damage of `n` after the increases among `others`, the additions first.
fn most(idx: &ReplIndex<'_>, others: &Bits, n: u32) -> u32 {
    let mut out = n;
    for form in [routine::ADD, routine::MULTIPLY] {
        each(others, |i| {
            let e = idx.entry(i);
            if routine::form(e.routine) == form && out != 0 {
                out = out.max(changed(&e, out));
            }
        });
    }
    out
}

/// The damage of `n` after the reductions among `others`: the ones that leave a fixed part,
/// the halvings, then the others.
fn least(idx: &ReplIndex<'_>, others: &Bits, n: u32) -> u32 {
    let mut out = n;
    for phase in 0..3u8 {
        each(others, |i| {
            let e = idx.entry(i);
            let form = routine::form(e.routine);
            let half = form == routine::MULTIPLY
                || (form == routine::PREVENT
                    && matches!(
                        routine::arg(e.routine),
                        routine::HALF_UP | routine::HALF_DOWN
                    ));
            let first = match (routine::all_but(e.routine), half) {
                (Some(_), _) => 0,
                (None, true) => 1,
                (None, false) => 2,
            };
            if first == phase {
                out = out.min(changed(&e, out));
            }
        });
    }
    out
}

/// The counted shields of `set` that act on `ev`.
fn shields_of(idx: &ReplIndex<'_>, set: &Bits, ev: &Event) -> Bits {
    let mut out = EMPTY;
    each(set, |i| {
        if counted_for(&idx.entry(i), ev) {
            repl_index::insert(&mut out, i);
        }
    });
    out
}

/// The shield use that stands next after row `j`, past what else a use stages
/// (the life of CR 615.5), with no damage between.
fn next_use(rs: &[Event], j: usize) -> Option<&Event> {
    let kind = |r: &&Event| matches!(r.event_kind(), Some(K::DamageDealt | K::ShieldUse));
    let next = rs.iter().skip(j + 1).find(kind)?;
    (next.event_kind() == Some(K::ShieldUse)).then_some(next)
}

/// Whether damage row `j` is what the redirect shield of row `shield` moved (CR 614.9), maybe with
/// others after it. The damage moved stands right behind the use that moved it.
fn moved_by(rs: &[Event], idx: &ReplIndex<'_>, j: usize, shield: u32) -> bool {
    let from = rs.get(j).and_then(source);
    let mut at = j;
    // A later redirect of a part leaves the rest of what it moved between two uses.
    while let Some(u) = at.checked_sub(1).and_then(|k| rs.get(k))
        && u.event_kind() == Some(K::ShieldUse)
        && Some(u.a) == from
        && moves(idx, u.c())
    {
        // Engine point (CR 614.5): wrong, the damage a shield moved is held against it.
        if u.c() == shield {
            return !gx_state::mutant::on("moved-damage-owes-shield");
        }
        at -= 1;
        let rest = at.checked_sub(1).and_then(|k| rs.get(k));
        at -= usize::from(rest.is_some_and(|r| damage_row(r) && source(r) == from));
    }
    false
}

/// Whether shield row `shield` moves damage (CR 614.9).
fn moves(idx: &ReplIndex<'_>, shield: u32) -> bool {
    let mut found = false;
    each(&idx.live(), |i| {
        let e = idx.entry(i);
        found |= u32::from(e.shield) == shield
            && routine::damage_kind(e.routine) == routine::DamageKind::Redirect;
    });
    found
}

/// Whether `ev` is a non-zero `DamageDealt` row.
fn damage_row(ev: &Event) -> bool {
    ev.event_kind() == Some(K::DamageDealt) && amount(ev) != 0
}

impl Contest {
    /// The contest of damage row `at`, whose candidates are `cand`. `None` when
    /// there is nothing to weigh: no counted shield applies here and none is
    /// owed, or the board is past [`SHIELDS`] or [`GROUPS`].
    fn of<G: EmitStore + Source + ?Sized>(
        reads: &mut Reads<'_, G>,
        idx: &ReplIndex<'_>,
        ch: &View<'_>,
        rows: &Rows<'_>,
        at: usize,
        cand: &Bits,
    ) -> Option<Self> {
        let ev = rows.rows().get(at).filter(|ev| damage_row(ev))?;
        let f = reads.g.facts();
        if crate::control::step::none_used(f.shields_free, f.shields.len()) {
            return None;
        }
        let mut c = Self {
            ids: [0; SHIELDS],
            left: [0; SHIELDS],
            once: 0,
            n: 0,
            groups: [Group {
                mask: 0,
                room: 0,
                source: None,
                elsewhere: false,
                beside: false,
                exposed: 0,
            }; GROUPS],
            n_groups: 0,
            owed: 0,
            here: amount(ev),
            source: source(ev),
            to: ev.b,
            open: 0,
            all: 0,
            others: EMPTY,
            protected: super::protection::contests(reads.g, reads.prog, ch, rows.rows(), at),
        };
        let rs = rows.rows();
        (c.open, c.others) = c.shields(reads.g, idx, rs, cand, ev)?;
        let all = probe(reads.g, reads.prog, idx, ch, ev, &EMPTY, rs);
        c.all = c.shields(reads.g, idx, rs, &all, ev)?.0;
        if c.all == 0 {
            return None;
        }
        c.gather(reads, (idx, ch), rows, at, shields_of(idx, &all, ev))?;
        c.promises(reads, idx, ch, rows, at);
        (c.open != 0 || c.owed != 0).then_some(c)
    }

    /// Counts the later damage that is linked to the open row: a shield of `linked`
    /// applies to it, and so do all its other shields then. A row passed over is
    /// looked at again when a later one links more shields.
    fn gather<G: EmitStore + Source + ?Sized>(
        &mut self,
        reads: &mut Reads<'_, G>,
        (idx, ch): (&ReplIndex<'_>, &View<'_>),
        rows: &Rows<'_>,
        at: usize,
        mut linked: Bits,
    ) -> Option<()> {
        let rs = rows.rows();
        loop {
            self.n_groups = 0;
            let (mut passed, mut again) = (false, false);
            for (j, r) in rs.iter().enumerate().skip(at + 1) {
                if !damage_row(r) {
                    continue;
                }
                let set = probe(reads.g, reads.prog, idx, ch, r, &rows.applied_of(j), rs);
                let own = shields_of(idx, &set, r);
                if own.iter().zip(&linked).all(|(o, l)| o & l == 0) {
                    passed |= !repl_index::is_empty(&own);
                    continue;
                }
                again |= passed && own.iter().zip(&linked).any(|(o, l)| o & !l != 0);
                linked.iter_mut().zip(&own).for_each(|(l, o)| *l |= *o);
                let (mask, others) = self.shields(reads.g, idx, rs, &set, r)?;
                let beside = r.b != self.to;
                let exposed = self.protected
                    && (source(r) != self.source || beside)
                    && !super::protection::contests(reads.g, reads.prog, ch, rs, j);
                let exposed = u32::from(exposed) * least(idx, &others, amount(r));
                let from = (source(r), beside);
                self.add(mask, (most(idx, &others, amount(r)), exposed), from)?;
            }
            if !again {
                return Some(());
            }
        }
    }

    /// [`Self::of`] when the candidates `sub` have an answer by it. Where none has
    /// (an effect this module reads wrongly), each applies as if alone.
    pub(crate) fn weigh<G: EmitStore + Source + ?Sized>(
        reads: &mut Reads<'_, G>,
        idx: &ReplIndex<'_>,
        ch: &View<'_>,
        rows: &Rows<'_>,
        at: usize,
        sub: &Bits,
    ) -> Option<Self> {
        Self::of(reads, idx, ch, rows, at, sub).filter(|c| c.any(idx, sub))
    }

    /// The counted shields of `set` as a mask, each given a place, and the rest
    /// of `set`. `None` when there is no place left.
    fn shields<G: Source + ?Sized>(
        &mut self,
        g: &G,
        idx: &ReplIndex<'_>,
        staged: &[Event],
        set: &Bits,
        ev: &Event,
    ) -> Option<(u32, Bits)> {
        // A later row is not settled yet: what will say that its damage can't be prevented is in `set`.
        let marked = shield::made_unpreventable(ev);
        let ev = if shield::says_so(idx, set) {
            &marked
        } else {
            ev
        };
        let unprev = shield::unpreventable(Some(ev));
        let (mut mask, mut others, mut fits) = (0u32, EMPTY, true);
        each(set, |i| {
            let e = idx.entry(i);
            if !counted_for(&e, ev) {
                let spent = e.flags() & super::flags::PREVENTION != 0 || shield::not_prevented(&e);
                if !(unprev && spent) {
                    repl_index::insert(&mut others, i);
                }
                return;
            }
            match self.place(g, i, &e, staged) {
                Some(k) => mask |= 1 << k,
                None => fits = false,
            }
        });
        fits.then_some((mask, others))
    }

    /// The place of shield entry `i`, new when it has none.
    fn place<G: Source + ?Sized>(
        &mut self,
        g: &G,
        i: usize,
        e: &ReplEntry,
        staged: &[Event],
    ) -> Option<usize> {
        if let Some(k) = self.known(i) {
            return Some(k);
        }
        let k = self.n;
        *self.ids.get_mut(k)? = i as u16;
        let once = shield::shield_once(g, e);
        let used = staged
            .iter()
            .any(|r| r.event_kind() == Some(K::ShieldUse) && r.c() == u32::from(e.shield));
        let left = shield::shield_left(g, e, staged).unwrap_or(0);
        *self.left.get_mut(k)? = match (once, used) {
            // Used on this source: it serves the source's other rows too.
            (true, true) => ENDLESS,
            (true, false) => {
                self.once |= 1 << k;
                1
            }
            _ if left == SHIELD_ALL => ENDLESS,
            _ => u32::from(left),
        };
        self.n += 1;
        Some(k)
    }

    fn known(&self, i: usize) -> Option<usize> {
        self.ids
            .get(..self.n)?
            .iter()
            .position(|&x| usize::from(x) == i)
    }

    /// Counts a later row in the group of its kind. Where no "next time" shield
    /// applies, a kind is the shields that do. A "next time" shield serves one source,
    /// so the sources count apart: this row's own, and of the others as many as there
    /// are such shields, since no more are needed.
    fn add(
        &mut self,
        mask: u32,
        (room, exposed): (u32, u32),
        (source, beside): (Option<u32>, bool),
    ) -> Option<()> {
        if mask == 0 {
            return Some(());
        }
        let key = source.filter(|_| mask & self.once != 0);
        let n = self.n_groups;
        let old = self.groups.get_mut(..n)?;
        let alike = |q: &Group| q.mask == mask && q.source != self.source;
        let enough =
            old.iter().filter(|q| alike(q)).count() >= (mask & self.once).count_ones() as usize;
        let own = source == self.source;
        let same = old.iter().position(|q| q.mask == mask && q.source == key);
        let shared = || old.iter().rposition(alike).filter(|_| enough && !own);
        if let Some(q) = same.or_else(shared).and_then(|q| old.get_mut(q)) {
            q.room = q.room.saturating_add(room);
            q.exposed = q.exposed.saturating_add(exposed);
            q.elsewhere |= !own;
            q.beside |= beside;
            return Some(());
        }
        *self.groups.get_mut(n)? = Group {
            mask,
            room,
            source: key,
            elsewhere: !own,
            beside,
            exposed,
        };
        self.n_groups += 1;
        Some(())
    }

    /// Notes the linked shields the answers so far promise to use up:
    /// - an earlier damage row still deals something, and the shield applies to it: it was
    ///   passed over, or used on it in part. The row itself tells it, at a later question too.
    ///   Not so the damage a shield moved: it has met that shield (CR 614.5, [`moved_by`]);
    /// - the shield was used on a row in part and another prevented more of that
    ///   row afterwards. The later use stands before the earlier one ([`next_use`])
    ///   and carries the shield in its applied set (`Rows::insert_child`). A `Replace` frame
    ///   keeps that set only from the open row on, so a question on a later row does not know it:
    ///   the shield may then keep something, though no damage it could prevent is dealt;
    /// - it was used in part on the open row itself.
    fn promises<G: EmitStore + Source + ?Sized>(
        &mut self,
        reads: &mut Reads<'_, G>,
        idx: &ReplIndex<'_>,
        ch: &View<'_>,
        rows: &Rows<'_>,
        at: usize,
    ) {
        let rs = rows.rows();
        for (j, r) in rs.iter().enumerate() {
            let applied = rows.applied_of(j);
            if j < at && damage_row(r) {
                let mut set = probe(reads.g, reads.prog, idx, ch, r, &EMPTY, rs);
                // Engine point (CR 615.7): wrong, the applied set of the row is asked, which a
                // `Replace` frame does not keep for a row before the open one.
                if gx_state::mutant::on("shield-passed-over-forgotten") {
                    set.iter_mut().zip(&applied).for_each(|(s, a)| *s &= *a);
                }
                let set = shields_of(idx, &set, r);
                self.owe(idx, &set, |row| !moved_by(rs, idx, j, row));
            }
            if r.event_kind() == Some(K::ShieldUse)
                && let Some(u) = next_use(rs, j)
                && u.a == r.a
                && u.c() != r.c()
                && u.b != 0
            {
                self.owe(idx, &applied, |row| row == u.c());
            }
        }
        if let Some(u) = next_use(rs, at).filter(|u| Some(u.a) == self.source) {
            let used = |row: u32| {
                rs.iter().skip(at + 1).any(|r| {
                    r.event_kind() == Some(K::ShieldUse) && (r.a, r.c()) == (u.a, row) && r.b != 0
                })
            };
            self.owe(idx, &rows.applied_of(at), used);
        }
    }

    /// Notes the shields of `set` whose row passes `is` as owed: those with
    /// something left that are weighed here.
    fn owe(&mut self, idx: &ReplIndex<'_>, set: &Bits, is: impl Fn(u32) -> bool) {
        each(set, |i| {
            if let Some(k) = self.known(i).filter(|&k| nth(&self.left, k) != 0)
                && is(u32::from(idx.entry(i).shield))
            {
                self.owed |= 1 << k;
            }
        });
    }

    /// What candidate `i` with entry `e` may do.
    pub(crate) fn offer(&self, idx: &ReplIndex<'_>, i: usize, e: &ReplEntry) -> Offer {
        let Some(k) = self.known(i).filter(|&k| self.open & (1 << k) != 0) else {
            let mut others = self.others;
            repl_index::remove(&mut others, i);
            let ends = self.ends(
                idx,
                (changed(e, self.here), self.open),
                &others,
                self.left,
                0,
            );
            return Offer {
                apply: whole(ends),
                decline: self.protected
                    && super::protection::static_matters(e)
                    && self.used_up(idx, (0, 0, 0), &EMPTY, self.left, self.owed),
            };
        };
        let bit = 1u32 << k;
        let open = self.open & !bit;
        let after = |a: u32, must: u32| {
            let mut left = self.left;
            if let Some(l) = left.get_mut(k)
                && *l != ENDLESS
            {
                *l = if self.once & bit != 0 { 0 } else { *l - a };
            }
            self.ends(idx, (self.here - a, open), &self.others, left, must)
        };
        let left = nth(&self.left, k);
        let once = self.once & bit != 0;
        let full = if once { self.here } else { self.here.min(left) };
        let elsewhere = left != ENDLESS && self.shared(bit);
        let decline = self.passes(idx, open, elsewhere);
        if once || self.protected || full > u32::from(u8::MAX) {
            let apply = whole(after(full, 0));
            let part = apply == Apply::Full
                && self.protected
                && !once
                && full <= u32::from(u8::MAX)
                && elsewhere
                && routine::form(e.routine) != routine::SHIELD;
            // CR 615.5, 615.7, 616.1: protection prevents what a part leaves, so only a shield
            // that does something with the damage asks for the amount. Its rest is used up on
            // damage that no other effect can take from it: nothing tells a later question that
            // the shield was used here in part, since the protected damage is gone.
            let sure = self.exposed_to(bit);
            let lo = (1..full).find(|&a| part && left - a <= sure && after(a, bit));
            let apply = lo.map_or(apply, |lo| Apply::Parts(lo as u8, full as u8 - 1));
            return Offer { apply, decline };
        }
        let fits = |a: u32| {
            if a == full {
                after(a, 0)
            } else {
                elsewhere && after(a, bit)
            }
        };
        let lo = (1..=full).find(|&a| fits(a));
        let hi = (1..=full).rev().find(|&a| fits(a));
        let apply = match (lo, hi) {
            (Some(lo), Some(hi)) if lo == full && !decline && hi == full => Apply::Full,
            (Some(lo), Some(hi)) => Apply::Split(lo as u8, hi as u8),
            _ => Apply::No,
        };
        Offer { apply, decline }
    }

    /// Whether an open shield can be passed over, with `open` the others and `elsewhere`
    /// whether it can be used on a later source or recipient.
    fn passes(&self, idx: &ReplIndex<'_>, open: u32, elsewhere: bool) -> bool {
        if self.protected {
            return self.used_up(idx, (0, 0, 0), &EMPTY, self.left, self.owed);
        }
        // Passed over, it is never used on damage of this row that stays, so the others
        // leave 1 or more. Where they prevent all of it no answer is needed: they are
        // chosen before it.
        elsewhere
            && self.used_up(
                idx,
                (self.here, open, 1),
                &self.others,
                self.left,
                self.owed | self.all,
            )
    }

    /// Whether shield `bit` can be used on other later damage than what the open row's source deals the same
    /// recipient. A "next time" shield serves its source whole (CR 615.8), whoever that damages.
    fn shared(&self, bit: u32) -> bool {
        let once = self.once & bit != 0;
        (self.later()).any(|q| q.mask & bit != 0 && (q.elsewhere || !once && q.beside))
    }

    /// The later damage of other sources or to other recipients that only shield `bit` can prevent.
    fn exposed_to(&self, bit: u32) -> u32 {
        let own = self.later().filter(|q| q.mask == bit);
        own.fold(0, |n, q| n.saturating_add(q.exposed))
    }

    fn later(&self) -> impl Iterator<Item = &Group> {
        self.groups.iter().take(self.n_groups)
    }

    /// Whether a legal end follows once the row stands at `here` damage with the
    /// shields `open` still to come: either the rest is prevented, or it stays
    /// and every shield that applies to it is used up. `must` is used up anyway.
    ///
    /// That the rest can be prevented and that the owed shields can be used up
    /// is asked one after the other: where each has a matching, one matching
    /// does both (Mendelsohn and Dulmage).
    fn ends(
        &self,
        idx: &ReplIndex<'_>,
        (here, open): (u32, u32),
        others: &Bits,
        left: [u32; SHIELDS],
        must: u32,
    ) -> bool {
        let owed = self.owed | must;
        let rest = if self.protected {
            0
        } else {
            least(idx, others, here)
        };
        let covers = (0..self.n)
            .filter(|&k| open & (1 << k) != 0)
            .map(|k| {
                if self.once & (1 << k) != 0 {
                    ENDLESS
                } else {
                    nth(&left, k)
                }
            })
            .fold(0u32, u32::saturating_add);
        (rest <= covers && self.used_up(idx, (here, open, 0), others, left, owed))
            || self.used_up(idx, (here, open, 0), others, left, owed | self.all)
    }

    /// Whether the shields of `must` can all be used up on the open row, at
    /// `here` with the shields `open`, and the later rows. `stay` of the row's
    /// damage is kept from them.
    fn used_up(
        &self,
        idx: &ReplIndex<'_>,
        (here, open, stay): (u32, u32, u32),
        others: &Bits,
        left: [u32; SHIELDS],
        must: u32,
    ) -> bool {
        let mut flow = Flow::new(self.once);
        for q in self.later() {
            flow.group(q.mask, q.room);
        }
        flow.group(open, most(idx, others, here).saturating_sub(stay));
        let empty = flow.clone();
        (0..self.n).filter(|&k| must & (1 << k) != 0).all(|k| {
            // Engine point (CR 615.7): wrong, no shield counts what another needs.
            if gx_state::mutant::on("shield-weighed-alone") {
                flow = empty.clone();
            }
            nth(&left, k) != ENDLESS && flow.fill(k, nth(&left, k))
        })
    }

    /// The one answer the candidates `sub` leave, an entry and its amount (0 for
    /// as much as it can), when nothing is to be chosen: one answer in all, or
    /// equal shields that each apply for as much as they can (CR 615.7).
    pub(crate) fn forced<G: EmitStore + ?Sized>(
        &self,
        g: &mut G,
        idx: &ReplIndex<'_>,
        sub: &Bits,
    ) -> Option<(usize, u8)> {
        let (mut one, mut answers, mut twins) = (None, 0u32, true);
        let mut row = None;
        each(sub, |i| {
            let e = idx.entry(i);
            let o = self.offer(idx, i, &e);
            let optional = e.flags() & super::flags::OPTIONAL != 0;
            answers += u32::from(o.decline || optional);
            let shield = g.regions().shields.get(usize::from(e.shield)).copied();
            twins &= o == FULL
                && routine::form(e.routine) == routine::SHIELD
                && shield.is_some_and(|s| s.flags == 0)
                && *row.get_or_insert(shield) == shield;
            let (count, a) = match o.apply {
                Apply::No => return,
                Apply::Full => (1, 0),
                Apply::Split(lo, hi) => (u32::from(hi - lo) + 1, lo),
                Apply::Parts(lo, hi) => (u32::from(hi - lo) + 2, 0),
            };
            answers += count;
            one = one.or(Some((i, a)));
        });
        one.filter(|_| answers == 1 || twins)
    }

    /// Whether any candidate of `sub` has an answer.
    fn any(&self, idx: &ReplIndex<'_>, sub: &Bits) -> bool {
        let mut any = false;
        each(sub, |i| {
            any = any || self.offer(idx, i, &idx.entry(i)) != NONE;
        });
        any
    }
}

/// [`Apply::Full`] when a legal end follows it.
fn whole(ends: bool) -> Apply {
    match ends {
        true => Apply::Full,
        false => Apply::No,
    }
}

const NONE: Offer = Offer {
    apply: Apply::No,
    decline: false,
};
