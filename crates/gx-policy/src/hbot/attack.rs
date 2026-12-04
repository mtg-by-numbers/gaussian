//! The attacker stage of `hbot` (HB5).
//!
//! Design: `docs/hld/00-overview.md` (module map row `gx-policy`); the rules
//! are gorge's `chooseAttackersMode` with its lethal-pressure arm on and its
//! combined-attacker arm off (`bots/botpolicy/combat.go:1257`, wired at
//! `policy.go:638-651`), rendered in the shape dirac's in-walk bot serves one
//! pick at a time (`dirac/search/hbot/combat.go`), against this crate's
//! creature census ([`super::board::Creature`]) and seat view.
//!
//! # The shape
//!
//! A declaration is posed one `ATTACK` code (attacker, defender) at a time,
//! then `DONE` (D16). Each pick rebuilds the declaration's option set — the
//! pairs still offered plus the pairs of the creatures already declared,
//! read from the combat status in the view — runs the whole rule set over it,
//! and answers the first chosen pair that is offered. When none is left it
//! answers `DONE`. The answer is therefore a pure function of the view, the
//! pending list and what the policy remembers, and a clone mid-walk
//! recomputes the same declaration.
//!
//! # The rules
//!
//! | Rule | Answer | Reason | CR |
//! |---|---|---|---|
//! | AR1 | an attacker the engine requires (it is listed alone with no `DONE`) always attacks | a requirement is not a value judgement, and the engine rejects a declaration that omits it | 508.1d |
//! | AR2 | an attacker no untapped creature of a defender can block attacks that defender | a swing nothing stops costs nothing and forces the defender's hand | 509.1b |
//! | AR3 | an attacker the defender can kill for less than it is worth stays home; one that survives the best block or trades even or up attacks | a free attack is worth making, a losing one is not | 509.1, 510.1 |
//! | AR4 | hold back the best blockable attacker when the attack leaves no untapped creature and an opponent still has a creature with power | an undefended board loses the race back | 508.1a |
//! | AR5 | a commander whose unblocked swing would take a defender to 21 commander damage from it attacks that defender | that swing wins on a track life cannot stop | 903.10a |
//! | AR6 | each attacker names at most one defender | one creature attacks one player or permanent | 506.2 |
//! | AR7 | an attacker whose unblocked power reaches a defender's life attacks even into a cheaper block | a block that leaves it alive still loses the game | 508.1 |
//! | AR9 | force the smallest set, by power descending, whose damage reaches a defender's life after that defender blocks its k biggest attackers with its k untapped creatures | a swarm wins where every single attacker is vetoed | 508.1 |
//!
//! AR8 (gorge's opt-in combined-attacker lethal pressure) is off, as the walk
//! the port follows runs it. AR2, AR3 and AR7 read the defender's board for
//! every offered defender, so an attacker's options are ranked per defender,
//! never with one defender's board for all of them. Ties go to the lower
//! defender's life (gorge's own tie-break), then to the first listed pair:
//! nothing here draws, so the lowest canonical index wins (CR 508.1).
//!
//! A planeswalker or battle target is not ranked: every rule here reads a
//! defending seat's life, commander tally and creatures, and the combat fill
//! is the creature census. These decks have none, and `heuristic-v0` names a
//! player too.
//!
//! The hold-back (AR4) is not released for an armed aggro posture: this port
//! has no posture stage, so the release has nothing to read.
//!
//! # Overflow
//!
//! The option set is fixed arrays sized by [`PAIRS`], [`TARGETS`] and
//! [`GROUPS`]. A declaration that does not fit is counted in the [`Note`]
//! ([`Note::OVERFLOW`]) and answered by [`Heuristic`] instead, never a panic.
//!
//! [`Note`]: crate::obs::Note
//! [`Note::OVERFLOW`]: crate::obs::Note::OVERFLOW
//! [`Heuristic`]: crate::Heuristic

use gx_core::legal::class;
use gx_encode::view::{MAX_SEATS, Named, Options};
use gx_encode::{Pending, SeatView};
use gx_state::zone::status;
use gx_view::chars::kw;

use super::Memory;
use super::board::{Board, CREATURES, Creature};
use super::combat;

/// The attack pairs one declaration holds: the creatures on the battlefield
/// (at most the board's [`CREATURES`]) times the defenders each may attack.
const PAIRS: usize = 512;

/// The targets one attacker may list. A four-seat table offers three players
/// and any planeswalkers or battles; past this the declaration overflows.
const TARGETS: usize = 16;

/// The attackers one declaration names (the creature census cap).
const GROUPS: usize = CREATURES;

/// No option in the decision's list (a pair of an already-declared creature).
const NO_OPT: u16 = u16::MAX;

/// One pair of a declaration: an attacker and one defender it may attack.
#[derive(Clone, Copy, Debug)]
struct Opt {
    /// The attacker's position in [`SeatView::objects`].
    at: u16,
    /// The defending seat, for a player or the controller of a permanent.
    def: u8,
    /// The target the pair names.
    tgt: Named,
    /// Its index in the decision's list, or [`NO_OPT`] for a declared
    /// creature's rebuilt pair.
    oi: u16,
    /// Whether the decision lists it now (a declared creature's pair does
    /// not need to be listed).
    listed: bool,
}

impl Opt {
    const NONE: Opt = Opt {
        at: 0,
        def: 0,
        tgt: Named::None,
        oi: NO_OPT,
        listed: false,
    };
}

/// One attacking creature and the pairs it holds in the declaration.
#[derive(Clone, Copy, Debug)]
struct Group {
    /// Its position in [`SeatView::objects`].
    at: u16,
    /// The bit of its census row in the declared mask.
    bit: u64,
    /// Its facts, copied from the census.
    cre: Creature,
    /// Its first pair in the declaration's option list.
    first: u16,
    /// How many pairs it holds.
    n: u16,
    /// AR1: the engine requires it to attack.
    required: bool,
    /// AR5: one of its swings closes some defender's commander clock.
    clock: bool,
    /// It is already declared this combat.
    declared: bool,
}

impl Group {
    const NONE: Group = Group {
        at: 0,
        bit: 0,
        cre: Creature {
            at: 0,
            controller: 0,
            status: 0,
            power: 0,
            toughness: 0,
            damage: 0,
            keywords: 0,
            commander: false,
        },
        first: 0,
        n: 0,
        required: false,
        clock: false,
        declared: false,
    };
}

/// One declaration's option set, rebuilt from the listed pairs plus the
/// already-declared creatures' pairs.
struct Plan {
    opts: [Opt; PAIRS],
    n_opts: usize,
    atts: [Group; GROUPS],
    n_atts: usize,
    /// The decision lists `DONE`.
    done: bool,
    /// AR1: the engine withholds `DONE` for a listed attacker.
    required: bool,
}

/// The ranged rule arrays one declaration computes.
type Forced = [Option<u16>; GROUPS];
/// The already-taken groups, one bit per group.
type Taken = [bool; GROUPS];

impl Plan {
    /// The empty plan.
    fn new() -> Plan {
        Plan {
            opts: [Opt::NONE; PAIRS],
            n_opts: 0,
            atts: [Group::NONE; GROUPS],
            n_atts: 0,
            done: false,
            required: false,
        }
    }

    /// Rebuild the option set. Returns `false` when a table is full.
    fn build(&mut self, v: &SeatView<'_>, b: &Board, o: &Options<'_, '_>, declared: u64) -> bool {
        if !self.listed(b, o) {
            return false;
        }
        let listed = self.atts[..self.n_atts]
            .iter()
            .filter(|g| !g.declared)
            .count();
        self.required = !self.done && listed == 1;
        if !self.rebuild(v, b, declared) {
            return false;
        }
        for gi in 0..self.n_atts {
            self.atts[gi].required = self.required && !self.atts[gi].declared;
            self.atts[gi].clock = self.closes_any(v, &self.atts[gi]);
        }
        true
    }

    /// The listed pairs, in the decision's canonical order (attacker, then
    /// target), so the lowest listed option keeps every tie.
    fn listed(&mut self, b: &Board, o: &Options<'_, '_>) -> bool {
        for (i, a) in o.iter().enumerate() {
            if a.class == class::DONE {
                self.done = true;
                continue;
            }
            if a.class != class::ATTACK {
                continue;
            }
            let Named::Object(at) = a.subject else {
                continue;
            };
            let Named::Seat(def) = a.target else {
                continue;
            };
            if def == 0 {
                continue;
            }
            let Some(ci) = b.creature_index(at) else {
                continue;
            };
            let Ok(oi) = u16::try_from(i) else {
                return false;
            };
            if !self.push(at, ci, b.cre[ci], a.target, oi, true) {
                return false;
            }
        }
        true
    }

    /// The already-declared creatures, each with a pair against every live
    /// opponent, so the declaration AR9 and AR4 read is whole. A pair one was
    /// never offered never matters: serving skips declared creatures.
    fn rebuild(&mut self, v: &SeatView<'_>, b: &Board, declared: u64) -> bool {
        for (ci, c) in b.cre[..b.n_cre].iter().enumerate() {
            if ci >= 64 || c.controller != 0 || declared >> ci & 1 == 0 {
                continue;
            }
            for def in 1..v.seats() as u8 {
                if v.seat_facts(def).left {
                    continue;
                }
                if !self.push(c.at, ci, *c, Named::Seat(def), NO_OPT, false) {
                    return false;
                }
            }
        }
        true
    }

    /// Whether one of the group's swings closes a defender's commander clock.
    fn closes_any(&self, v: &SeatView<'_>, g: &Group) -> bool {
        for pi in g.first..g.first + g.n {
            let def = self.opts[usize::from(pi)].def;
            if combat::closes_clock(&g.cre, &v.seat_facts(def)) {
                return true;
            }
        }
        false
    }

    /// The value tiers of every attacker's every pair (AR5, AR7, AR2, AR3).
    fn tiers(&self, v: &SeatView<'_>, b: &Board, forced: &Forced) -> Forced {
        let mut chosen: Forced = [None; GROUPS];
        for gi in 0..self.n_atts {
            let g = self.atts[gi];
            chosen[gi] = if let Some(pi) = forced[gi] {
                Some(pi)
            } else if g.declared {
                Some(g.first)
            } else if combat::power(&g.cre) <= 0 && !g.required {
                None
            } else {
                self.best(v, b, &g)
            };
        }
        chosen
    }

    /// One attacker's best pair, or the first when AR1 requires it.
    fn best(&self, v: &SeatView<'_>, b: &Board, g: &Group) -> Option<u16> {
        let (mut best, mut best_tier, mut best_life) = (None, -1i32, 0i32);
        for pi in g.first..g.first + g.n {
            let def = self.opts[usize::from(pi)].def;
            let tier = tier(v, b, &g.cre, def);
            if tier <= 0 {
                continue;
            }
            let life = v.seat_facts(def).life;
            if tier > best_tier || (tier == best_tier && life < best_life) {
                best = Some(pi);
                best_tier = tier;
                best_life = life;
            }
        }
        if best.is_none() && g.required {
            Some(g.first)
        } else {
            best
        }
    }

    /// AR9: per defender, in the order the pairs list it, the smallest set by
    /// power descending whose damage reaches its life after it blocks the k
    /// biggest attackers with its k untapped creatures.
    fn swarm(&self, v: &SeatView<'_>, b: &Board) -> Forced {
        let mut forced: Forced = [None; GROUPS];
        let mut taken: Taken = [false; GROUPS];
        let (order, n) = self.defenders();
        for &def in &order[..n] {
            self.swarm_one(v, b, def, &mut forced, &mut taken);
        }
        forced
    }

    /// The defenders, in first-seen pair order.
    fn defenders(&self) -> ([u8; MAX_SEATS], usize) {
        let mut order = [0u8; MAX_SEATS];
        let mut n = 0usize;
        for opt in &self.opts[..self.n_opts] {
            if !order[..n].contains(&opt.def) && n < MAX_SEATS {
                order[n] = opt.def;
                n += 1;
            }
        }
        (order, n)
    }

    /// AR9 for one defender: force its prefix and mark its groups taken, so a
    /// later defender cannot reuse them.
    fn swarm_one(
        &self,
        v: &SeatView<'_>,
        b: &Board,
        def: u8,
        forced: &mut Forced,
        taken: &mut Taken,
    ) {
        let life = v.seat_facts(def).life;
        if life <= 0 {
            return;
        }
        let (list, n_list) = self.ordered(def);
        let k = b.cre[..b.n_cre]
            .iter()
            .filter(|c| {
                c.controller == def && c.status & (status::TAPPED | status::PHASED_OUT) == 0
            })
            .count();
        let mut prefix = [0u16; PAIRS];
        let mut n_prefix = 0usize;
        let (mut out, mut through) = (0usize, 0i64);
        for &pair in &list[..n_list] {
            let at = self.opts[usize::from(pair)].at;
            let Some(gi) = self.atts[..self.n_atts].iter().position(|g| g.at == at) else {
                continue;
            };
            let g = self.atts[gi];
            if i32::from(g.cre.power) <= 0 {
                break;
            }
            if taken[gi] || g.clock {
                continue;
            }
            prefix[n_prefix] = pair;
            n_prefix += 1;
            out += 1;
            if out > k {
                through += i64::from(g.cre.power);
                if through >= i64::from(life) {
                    for &pair in &prefix[..n_prefix] {
                        let at = self.opts[usize::from(pair)].at;
                        if let Some(j) = self.atts[..self.n_atts].iter().position(|g| g.at == at) {
                            forced[j] = Some(pair);
                            taken[j] = true;
                        }
                    }
                    return;
                }
            }
        }
    }

    /// The defender's pairs, power descending then attacker position
    /// ascending (a stable insertion sort over the declaration's list).
    fn ordered(&self, def: u8) -> ([u16; PAIRS], usize) {
        let mut list = [0u16; PAIRS];
        let mut n = 0usize;
        for (i, opt) in self.opts[..self.n_opts].iter().enumerate() {
            if opt.def == def && n < PAIRS {
                list[n] = i as u16;
                n += 1;
            }
        }
        for i in 1..n {
            let mut j = i;
            while j > 0 {
                let (x, y) = (list[j - 1], list[j]);
                let (xa, ya) = (self.opts[usize::from(x)].at, self.opts[usize::from(y)].at);
                let (xp, yp) = (self.power_at(xa), self.power_at(ya));
                if xp > yp || (xp == yp && xa <= ya) {
                    break;
                }
                list.swap(j - 1, j);
                j -= 1;
            }
        }
        (list, n)
    }

    /// The power the pair's attacker deals, 0 when its census row is gone.
    fn power_at(&self, at: u16) -> i32 {
        self.atts[..self.n_atts]
            .iter()
            .find(|g| g.at == at)
            .map_or(0, |g| i32::from(g.cre.power))
    }

    /// AR4: hold back the best blocker when the attack leaves nobody home and
    /// an opponent still has a creature with power. Returns whether it did.
    fn hold(&self, v: &SeatView<'_>, b: &Board, chosen: &mut Forced, forced: &Forced) -> bool {
        if !self.leaves_nobody_home(b, chosen) {
            return false;
        }
        let mut hold: Option<(i32, u16, usize)> = None;
        for (gi, slot) in chosen.iter().enumerate().take(self.n_atts) {
            let Some(pi) = *slot else {
                continue;
            };
            let g = self.atts[gi];
            let pair = self.opts[usize::from(pi)];
            if g.declared || g.required || forced[gi].is_some() {
                continue;
            }
            let p = combat::power(&g.cre);
            let f = v.seat_facts(pair.def);
            if combat::closes_clock(&g.cre, &f) || (p > 0 && p >= f.life) {
                continue;
            }
            if !blockable_by_any_opponent(v, b, &g.cre) {
                continue;
            }
            let worth = combat::worth(&g.cre);
            if hold.is_none_or(|(w, at, _)| worth > w || (worth == w && g.at < at)) {
                hold = Some((worth, g.at, gi));
            }
        }
        match hold {
            Some((_, _, gi)) => {
                chosen[gi] = None;
                true
            }
            None => false,
        }
    }

    /// Whether the attack leaves no untapped creature of the seat's own and
    /// an opponent still has a creature with power (AR4's trigger).
    fn leaves_nobody_home(&self, b: &Board, chosen: &Forced) -> bool {
        let mut can_still_block = 0usize;
        for (ci, c) in b.cre[..b.n_cre].iter().enumerate() {
            if c.controller != 0 || c.status & (status::TAPPED | status::PHASED_OUT) != 0 {
                continue;
            }
            let atk = self.atts[..self.n_atts]
                .iter()
                .position(|g| g.bit == 1u64 << ci)
                .is_some_and(|gi| chosen[gi].is_some() || self.atts[gi].declared);
            if !atk || combat::has(c, kw::VIGILANCE) {
                can_still_block += 1;
            }
        }
        let threat = b.cre[..b.n_cre]
            .iter()
            .any(|c| c.controller != 0 && i32::from(c.power) > 0);
        let attacking = chosen
            .iter()
            .take(self.n_atts)
            .enumerate()
            .filter(|&(gi, slot)| slot.is_some() || self.atts[gi].declared)
            .count();
        can_still_block == 0 && threat && attacking > 0
    }

    /// Answer the first chosen pair still offered, else `DONE` (else the first
    /// listed attacker, which keeps a required declaration legal).
    fn serve(&self, o: &Options<'_, '_>, chosen: &Forced, m: &mut Memory) -> Option<usize> {
        for (gi, slot) in chosen.iter().enumerate().take(self.n_atts) {
            if self.atts[gi].declared {
                continue;
            }
            let Some(pi) = *slot else {
                continue;
            };
            let opt = self.opts[usize::from(pi)];
            if !opt.listed || opt.oi == NO_OPT {
                continue;
            }
            let i = usize::from(opt.oi);
            let matches = o.get(i).is_some_and(|a| {
                a.class == class::ATTACK
                    && a.subject == Named::Object(opt.at)
                    && a.target == opt.tgt
            });
            if matches {
                m.declared |= self.atts[gi].bit;
                return Some(i);
            }
        }
        if let Some(i) = o.iter().position(|a| a.class == class::DONE) {
            return Some(i);
        }
        o.iter().position(|a| a.class == class::ATTACK)
    }

    /// Append one pair, creating its attacker's group on the first. Returns
    /// `false` when a table is full.
    fn push(
        &mut self,
        at: u16,
        ci: usize,
        cre: Creature,
        tgt: Named,
        oi: u16,
        listed: bool,
    ) -> bool {
        if self.n_opts >= PAIRS {
            return false;
        }
        let Named::Seat(def) = tgt else {
            return false;
        };
        let gi = match self.atts[..self.n_atts].iter().position(|g| g.at == at) {
            Some(i) => i,
            None => {
                if self.n_atts >= GROUPS {
                    return false;
                }
                self.atts[self.n_atts] = Group {
                    at,
                    bit: 1u64 << (ci & 63),
                    cre,
                    first: self.n_opts as u16,
                    n: 0,
                    required: false,
                    clock: false,
                    declared: !listed,
                };
                self.n_atts += 1;
                self.n_atts - 1
            }
        };
        if usize::from(self.atts[gi].n) >= TARGETS {
            return false;
        }
        self.opts[self.n_opts] = Opt {
            at,
            def,
            tgt,
            oi,
            listed,
        };
        self.atts[gi].n += 1;
        self.n_opts += 1;
        true
    }
}

/// The listed attacker HB5's rules pick, or `None` when the list has no
/// attacker to answer.
pub(super) fn choose(
    v: &SeatView<'_>,
    p: &Pending<'_>,
    b: &Board,
    m: &mut Memory,
) -> Option<usize> {
    let o = v.options(p).ok()?;
    let mut plan = Plan::new();
    if !plan.build(v, b, &o, declared_bits(v, b, m)) {
        m.overflow = true;
        return None;
    }
    if plan.n_atts == 0 {
        return o.iter().position(|a| a.class == class::DONE);
    }
    let forced = plan.swarm(v, b);
    let mut chosen = plan.tiers(v, b, &forced);
    plan.hold(v, b, &mut chosen, &forced);
    plan.serve(&o, &chosen, m)
}

/// The declared set: every own creature already attacking this combat, read
/// from the public status, one bit per creature-census row. A view with none
/// starts a combat, so the memory from the last one is dropped.
fn declared_bits(v: &SeatView<'_>, b: &Board, m: &mut Memory) -> u64 {
    let key = (v.turn(), v.step());
    if m.combat != key {
        m.combat = key;
        m.declared = 0;
    }
    let mut view = 0u64;
    for (i, c) in b.cre[..b.n_cre].iter().enumerate() {
        if i < 64 && c.controller == 0 && c.status & status::ATTACKING != 0 {
            view |= 1 << i;
        }
    }
    if view == 0 {
        m.declared = 0;
    }
    m.declared |= view;
    m.declared
}

/// AR5's, AR7's, AR2's and AR3's tier for attacker `a` against `def`: 4 when
/// the swing closes the commander clock, 3 when it is lethal, 2 when nothing
/// can block it, 1 when a block trades even or worse, 0 when it is vetoed.
fn tier(v: &SeatView<'_>, b: &Board, a: &Creature, def: u8) -> i32 {
    let f = v.seat_facts(def);
    if combat::closes_clock(a, &f) {
        return 4;
    }
    let p = combat::power(a);
    if p > 0 && p >= f.life {
        return 3;
    }
    block_risk(b, a, def)
}

/// gorge's `blockRisk`: 2 when nothing of `def`'s can block `a`, 0 when the
/// cheapest block kills it for less than it is worth (AR3), else 1.
fn block_risk(b: &Board, a: &Creature, def: u8) -> i32 {
    let mut n = 0usize;
    for bl in &b.cre[..b.n_cre] {
        if bl.controller == def && combat::can_block(a, bl) {
            n += 1;
        }
    }
    if n == 0 || (combat::has(a, kw::MENACE) && n < 2) {
        return 2;
    }
    let mut team = [Creature::default(); CREATURES];
    let mut tn = 0usize;
    for bl in &b.cre[..b.n_cre] {
        if bl.controller == def && tn < CREATURES {
            team[tn] = *bl;
            tn += 1;
        }
    }
    match combat::kill_block_cost(&team[..tn], a) {
        Some(cost) if cost < combat::worth(a) => 0,
        _ => 1,
    }
}

/// Whether any live opponent has a creature that can block `a` (AR4's
/// "blockable" test; two are needed against menace, CR 702.110b).
fn blockable_by_any_opponent(v: &SeatView<'_>, b: &Board, a: &Creature) -> bool {
    for def in 1..v.seats() as u8 {
        if v.seat_facts(def).left {
            continue;
        }
        let mut n = 0usize;
        for bl in &b.cre[..b.n_cre] {
            if bl.controller == def && combat::can_block(a, bl) {
                n += 1;
            }
        }
        if n > 0 && (!combat::has(a, kw::MENACE) || n >= 2) {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::{Group, Opt, Plan};

    /// A pair names its attacker's census power, and an attacker whose facts
    /// the declaration does not hold deals 0.
    #[test]
    fn a_pair_reads_its_attacker() {
        let mut plan = Plan::new();
        plan.atts[0] = Group {
            at: 7,
            ..Group::NONE
        };
        plan.n_atts = 1;
        let opt = Opt { at: 7, ..Opt::NONE };
        assert_eq!(plan.power_at(opt.at), 0);
        plan.atts[0].cre.power = 4;
        assert_eq!(plan.power_at(opt.at), 4);
        assert_eq!(plan.power_at(9), 0, "an attacker not in the declaration");
    }
}
