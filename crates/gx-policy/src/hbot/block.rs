//! The blocker stage of `hbot` (HB6).
//!
//! Design: `docs/hld/00-overview.md` (module map row `gx-policy`); the rules
//! are gorge's `chooseBlockers` with the bounds guard `legalBlockChoices`
//! around it (`bots/botpolicy/combat.go`, `bots/botpolicy/blocks.go`, the
//! `KBlockers` arm wired at `policy.go`), rendered in the shape dirac's
//! in-walk bot serves one pick at a time (`dirac/search/hbot/combat.go`),
//! against this crate's creature census ([`super::board::Creature`]) and
//! seat view, over the combat math HB5 wrote ([`super::combat`]).
//!
//! # The shape
//!
//! A declaration is posed one `BLOCK` code (blocker, attacker) at a time,
//! then `DONE` (D16). Unlike the attacker stage, the declaration cannot be
//! rebuilt at every pick: the view says which of the seat's creatures are
//! blocking (CR 509.1a, the `BLOCKING` status bit) but not which attacker
//! each one blocks — that link lives in the combat table, which a seat's view
//! does not hand out. So this stage plans the whole assignment once, at the
//! first pick of the combat ([`Plan::plan`], the pick at which no creature of
//! the seat is blocking yet), keeps it in the [`Memory`] keyed by turn and
//! step cursor, and serves it one pick at a time: the first planned pair the
//! list still offers, `DONE` when none is left.
//!
//! The first pick's list is the whole declaration's option set — every
//! untapped, phased-in creature of the seat against every attacker it may
//! block — so the plan is computed over exactly the pairs gorge's
//! `chooseBlockers` reads, and the engine's own enumeration is the bound
//! check: a pair it would refuse is never offered, and so never planned or
//! served. A planned pair the engine stops offering (a block cost the running
//! declaration can no longer pay, a CR 509.1c requirement that cannot be
//! extended) is skipped, never forced.
//!
//! # The rules
//!
//! | Rule | Answer | Reason | CR |
//! |---|---|---|---|
//! | BR1 | block when the blocker kills the attacker and survives, or trades even or up (the attacker's worth is no less than the blocker's), spending the cheapest viable blocker | a block that kills without losing more than it gains costs nothing | 509.1, 510.1, 704.5g |
//! | BR2 | a chump blocks only when the still-unblocked damage this combat would be lethal; against trample it saves only the blocker's remaining toughness | a creature that dies killing nothing is thrown away unless the damage would end the game | 509.1, 702.19b |
//! | BR3 | BR2 also fires when an unblocked commander would bring this seat to 21 commander damage from it | the commander clock is a second losing condition | 903.10a |
//! | BR4 | attackers are handled biggest threat first, a commander closing its clock counting as power 21 | the biggest threat takes the first pick of blockers and the first chump | 509.1 |
//! | BR5 | a block against a menace attacker needs a second unused blocker, or the attacker is left unblocked | a lone block on a menace attacker is a declaration the engine refuses | 702.111b |
//! | BR0 | a pick the engine withholds `DONE` for is answered with the first listed pair | a requirement is not a value judgement, and the engine rejects a declaration that ends below its floor | 509.1c |
//! | DONE | when no rule picks, the declaration ends | blocking is never mandatory | 509.1a |
//!
//! BR0 is this engine's floor, not one of gorge's five: gaussian publishes a
//! declaration's minimum by withholding `DONE` (a CR 509.1c requirement, or
//! the second blocker a menace attacker is owed), where gorge publishes it on
//! each option and `legalBlockChoices` drops or trims the answer. BR5 is the
//! other half of that guard, kept as a rule because the plan must not spend a
//! lone blocker on a menace attacker in the first place. Nothing else blocks,
//! and a blocker is never given to two attackers ([`Plan`]'s used rows).
//!
//! BR2's unblocked damage is the sum of the power of the attackers the list
//! names — the ones this seat may block — less what the plan blocks, as
//! gorge's own bookkeeping has it: an attacker this seat cannot block is not
//! counted, and a blocked attacker's power leaves the sum entirely (a dead
//! attacker deals nothing, trample or not). BR3 and BR4 read the clock
//! [`combat::closes_clock`] does, the commander's tally against this seat.
//!
//! # Rows and overflow
//!
//! A planned row names its three creatures by their census row (their place
//! in the board's creature census, [`super::board::Board`]), not by their
//! position in the seat's object list: one byte each, so the plan holds one
//! row per attacker within the board's creature cap ([`BLOCKS`]) and takes
//! `BLOCKS * 3` bytes of [`Memory`]. The
//! census is the same array at every pick of a declaration (blocking changes
//! no zone), and a served pair is matched against the list by position, so a
//! store that moved a creature would skip a pair, never serve a wrong one.
//!
//! A board of more creatures than the fill holds has already overflowed it,
//! and the frame answers that with [`Heuristic`] before
//! any stage runs; the plan therefore cannot overflow, and this stage counts
//! nothing of its own. No `Vec`, no allocation, no `draw`: every tie goes to
//! the lowest listed index.
//!
//! [`Heuristic`]: crate::Heuristic

use gx_core::legal::class;
use gx_encode::view::{Named, Options};
use gx_encode::{Pending, SeatView};
use gx_state::zone::status;
use gx_view::chars::kw;

use super::board::{Board, CREATURES, Creature};
use super::{Memory, NEVER, combat};

/// The blocks one declaration plans: one row per attacker, and the board
/// holds no more creatures than [`CREATURES`].
pub(super) const BLOCKS: usize = CREATURES;

/// No blocker: a row's second slot for an attacker that is not a menace
/// threat.
pub(super) const NOBODY: u8 = u8::MAX;

/// One planned block: an attacker and the blocker that takes it, plus the
/// second blocker a menace attacker is owed (BR5), by census row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Block {
    /// The attacker's census row.
    atk: u8,
    /// The blocker's census row.
    first: u8,
    /// The second blocker's census row, [`NOBODY`] when the attacker is not a
    /// menace threat.
    second: u8,
}

impl Block {
    /// The empty row.
    const NONE: Block = Block {
        atk: 0,
        first: NOBODY,
        second: NOBODY,
    };
}

/// The block plan of one combat: fixed-size, `Copy`, and the blocker stage's
/// whole memory (HB6). A clone mid-walk carries it, and the view's blocking
/// bits then tell the clone which of the plan's pairs are already declared.
#[derive(Clone, Copy, Debug)]
pub(super) struct Plan {
    /// The combat it belongs to: the turn and the step cursor.
    key: (u32, u8),
    /// How many of [`Plan::rows`] are set.
    n: u8,
    /// The planned blocks, in the order they are served (BR4's order).
    rows: [Block; BLOCKS],
}

impl Plan {
    /// The empty plan.
    pub(super) const NEW: Plan = Plan {
        key: (NEVER, 0),
        n: 0,
        rows: [Block::NONE; BLOCKS],
    };

    /// Copies only the live prefix `..src.n` of the block plan.
    #[inline]
    pub(super) fn fork_from(&mut self, src: &Self) {
        self.key = src.key;
        self.n = src.n;
        let n = usize::from(src.n);
        if n != 0 {
            self.rows[..n].copy_from_slice(&src.rows[..n]);
        }
    }

    /// The combat this plan was made for.
    fn key(&self) -> (u32, u8) {
        self.key
    }

    /// Append one row. A row past the table cannot happen (the board caps
    /// creatures at [`BLOCKS`]) and is dropped rather than panicking.
    fn push(&mut self, row: Block) {
        if let Some(slot) = self.rows.get_mut(usize::from(self.n)) {
            *slot = row;
            self.n += 1;
        }
    }

    /// Plan the whole declaration from the pairs the first pick lists.
    fn plan(&mut self, v: &SeatView<'_>, b: &Board, o: &Options<'_, '_>) {
        self.key = (v.turn(), v.step());
        self.n = 0;
        let me = v.seat_facts(0);
        let mut atts = [Att::NONE; BLOCKS];
        let mut n = 0usize;
        for (i, a) in o.iter().enumerate() {
            if a.class != class::BLOCK {
                continue;
            }
            let (Named::Object(_), Named::Object(at)) = (a.subject, a.attacker) else {
                continue;
            };
            let Some(ci) = b.creature_index(at) else {
                continue;
            };
            if atts[..n].iter().any(|g| usize::from(g.ci) == ci) {
                continue;
            }
            let (Some(slot), Ok(row)) = (atts.get_mut(n), u8::try_from(ci)) else {
                break;
            };
            let cre = b.cre[ci];
            *slot = Att {
                ci: row,
                cre,
                pos: u16::try_from(i).unwrap_or(u16::MAX),
                clock: combat::closes_clock(&cre, &me),
            };
            n += 1;
        }
        sort_threats(&mut atts[..n]);
        self.assign(v, b, o, &atts[..n]);
    }

    /// BR1 to BR5 over the attackers, biggest threat first, filling the plan.
    fn assign(&mut self, v: &SeatView<'_>, b: &Board, o: &Options<'_, '_>, atts: &[Att]) {
        let life = v.seat_facts(0).life;
        let mut unblocked: i32 = atts.iter().map(|g| combat::power(&g.cre)).sum();
        let mut used = [false; CREATURES];
        for g in atts {
            // An attacker with no power to stop and no damage to save is
            // passed over: BR1 and BR2 both exist to change damage.
            if combat::power(&g.cre) <= 0 || combat::rem_tough(&g.cre) <= 0 {
                continue;
            }
            if let Some(row) = kill_block(o, b, &used, g) {
                used[usize::from(row.first)] = true;
                if row.second != NOBODY {
                    used[usize::from(row.second)] = true;
                }
                self.push(row);
                unblocked -= combat::power(&g.cre);
                continue;
            }
            // BR2, and BR3 for the clock.
            if (life.saturating_sub(unblocked) <= 0 || g.clock)
                && let Some(row) = chump_block(o, b, &used, g)
            {
                let saved = combat::power(&g.cre) - trample_saved(b, &row);
                used[usize::from(row.first)] = true;
                if row.second != NOBODY {
                    used[usize::from(row.second)] = true;
                }
                self.push(row);
                unblocked -= saved;
            }
        }
    }

    /// The next planned pair the list still offers, else `DONE` (else the
    /// first listed pair, so a declaration the engine requires never ends).
    fn serve(&self, b: &Board, o: &Options<'_, '_>) -> Option<usize> {
        for row in &self.rows[..usize::from(self.n)] {
            // The row's first blocker, until it is declared.
            if !blocking(b, row.first) {
                if let Some(i) = offered(b, o, row.atk, row.first) {
                    return Some(i);
                }
                continue;
            }
            // BR5's second blocker, once the first is declared.
            if !blocking(b, row.second)
                && let Some(i) = offered(b, o, row.atk, row.second)
            {
                return Some(i);
            }
        }
        o.iter()
            .position(|a| a.class == class::DONE)
            .or_else(|| o.iter().position(|a| a.class == class::BLOCK))
    }
}

/// One attacker of the declaration, with the facts the rules read.
#[derive(Clone, Copy, Debug)]
struct Att {
    /// Its census row.
    ci: u8,
    /// Its facts, copied from the census.
    cre: Creature,
    /// The index of its first pair in the decision's list, the tie-break.
    pos: u16,
    /// BR3 and BR4: its unblocked swing closes this seat's commander clock.
    clock: bool,
}

impl Att {
    const NONE: Att = Att {
        ci: 0,
        cre: Creature {
            at: 0,
            controller: 0,
            status: 0,
            power: 0,
            toughness: 0,
            damage: 0,
            keywords: 0,
            commander: false,
            by_toughness: false,
        },
        pos: 0,
        clock: false,
    };
}

/// One offered pair, read for the blocker it names.
#[derive(Clone, Copy, Debug)]
struct Pair {
    /// The blocker's census row.
    ci: u8,
    /// Its index in the decision's list, the tie-break.
    oi: usize,
}

/// The blocker option `i` names against attacker `g`, when it is one.
fn pair(b: &Board, o: &Options<'_, '_>, i: usize, g: &Att) -> Option<Pair> {
    let a = o.get(i)?;
    if a.class != class::BLOCK || a.attacker != Named::Object(g.cre.at) {
        return None;
    }
    let Named::Object(bl) = a.subject else {
        return None;
    };
    let ci = u8::try_from(b.creature_index(bl)?).ok()?;
    Some(Pair { ci, oi: i })
}

/// BR1: the cheapest unused blocker whose lone block kills `g` and either
/// survives or trades even or up, as its planned row; `None` when no offered
/// block does. A menace attacker also takes BR5's second blocker, and one
/// with none is left unblocked rather than planned with a lone blocker
/// (CR 702.111b).
fn kill_block(o: &Options<'_, '_>, b: &Board, used: &[bool; CREATURES], g: &Att) -> Option<Block> {
    let mut best: Option<(i32, Pair)> = None;
    for i in 0..o.len() {
        let Some(p) = pair(b, o, i, g) else {
            continue;
        };
        if used[usize::from(p.ci)] {
            continue;
        }
        let bl = b.cre[usize::from(p.ci)];
        let (dead, mask) = combat::block_combat(&g.cre, core::slice::from_ref(&bl));
        if !dead {
            continue;
        }
        let worth = combat::worth(&bl);
        // BR1: it dies trading down, worth more than the attacker it kills.
        if mask & 1 != 0 && combat::worth(&g.cre) < worth {
            continue;
        }
        if best.is_none_or(|(w, q)| worth < w || (worth == w && p.oi < q.oi)) {
            best = Some((worth, p));
        }
    }
    let (_, first) = best?;
    let second = if combat::has(&g.cre, kw::MENACE) {
        support(o, b, used, g, first.ci)?.ci
    } else {
        NOBODY
    };
    Some(Block {
        atk: g.ci,
        first: first.ci,
        second,
    })
}

/// BR5: the cheapest unused second blocker for a menace attacker besides
/// `first` (CR 702.111b).
fn support(
    o: &Options<'_, '_>,
    b: &Board,
    used: &[bool; CREATURES],
    g: &Att,
    first: u8,
) -> Option<Pair> {
    let mut best: Option<(i32, Pair)> = None;
    for i in 0..o.len() {
        let Some(p) = pair(b, o, i, g) else {
            continue;
        };
        if p.ci == first || used[usize::from(p.ci)] {
            continue;
        }
        let worth = combat::worth(&b.cre[usize::from(p.ci)]);
        if best.is_none_or(|(w, q)| worth < w || (worth == w && p.oi < q.oi)) {
            best = Some((worth, p));
        }
    }
    best.map(|(_, p)| p)
}

/// BR2: the cheapest unused blocker for `g` as a chump (the first cheapest
/// wins a tie), with BR5's second blocker when the attacker is a menace
/// threat; `None` when BR5 refuses the pair.
fn chump_block(o: &Options<'_, '_>, b: &Board, used: &[bool; CREATURES], g: &Att) -> Option<Block> {
    let mut best: Option<Pair> = None;
    for i in 0..o.len() {
        let Some(p) = pair(b, o, i, g) else {
            continue;
        };
        if used[usize::from(p.ci)] {
            continue;
        }
        let worth = combat::worth(&b.cre[usize::from(p.ci)]);
        if best.is_none_or(|q| worth < combat::worth(&b.cre[usize::from(q.ci)])) {
            best = Some(p);
        }
    }
    let first = best?;
    let second = if combat::has(&g.cre, kw::MENACE) {
        support(o, b, used, g, first.ci)?.ci
    } else {
        NOBODY
    };
    Some(Block {
        atk: g.ci,
        first: first.ci,
        second,
    })
}

/// The damage a trampling attacker loses to its chump block (BR2): the
/// blockers' remaining toughness, never more than its power, and its whole
/// power when it has no trample (CR 702.19b).
fn trample_saved(b: &Board, row: &Block) -> i32 {
    let at = |ci: u8| b.cre[usize::from(ci)];
    let mut team = [Creature::default(); 2];
    let mut n = 0usize;
    for ci in [row.first, row.second] {
        if ci == NOBODY {
            continue;
        }
        if let Some(slot) = team.get_mut(n) {
            *slot = at(ci);
            n += 1;
        }
    }
    let attacker = at(row.atk);
    combat::power(&attacker) - combat::trample_overflow(&attacker, &team[..n])
}

/// BR4: order the attackers by threat descending — a commander closing this
/// seat's clock counts as power 21 — then by first listed pair ascending.
fn sort_threats(atts: &mut [Att]) {
    for i in 1..atts.len() {
        let mut j = i;
        while j > 0 {
            let (x, y) = (atts[j - 1], atts[j]);
            let (kx, ky) = (threat(&x), threat(&y));
            if kx > ky || (kx == ky && x.pos <= y.pos) {
                break;
            }
            atts.swap(j - 1, j);
            j -= 1;
        }
    }
}

/// BR4's threat number: the attacker's power, plus 21 when its unblocked
/// swing would close this seat's commander clock (CR 903.10a).
fn threat(g: &Att) -> i32 {
    let power = combat::power(&g.cre);
    if g.clock {
        power.saturating_add(combat::COMMANDER_LOSS)
    } else {
        power
    }
}

/// Whether the creature at census row `ci` is blocking already this combat:
/// its status carries `BLOCKING` (CR 509.1a). [`NOBODY`] never is.
fn blocking(b: &Board, ci: u8) -> bool {
    ci != NOBODY && b.cre[usize::from(ci)].status & status::BLOCKING != 0
}

/// The index of the pair declaring the creature at raw `bl`'s position
/// blocking the attacker at `atk`'s, if the list offers it now.
fn offered(b: &Board, o: &Options<'_, '_>, atk: u8, bl: u8) -> Option<usize> {
    if bl == NOBODY {
        return None;
    }
    let (atk, bl) = (
        Named::Object(b.cre[usize::from(atk)].at),
        Named::Object(b.cre[usize::from(bl)].at),
    );
    o.iter()
        .position(|a| a.class == class::BLOCK && a.attacker == atk && a.subject == bl)
}

/// Whether a creature of this seat is blocking yet: the declaration has
/// started, so the plan is live (CR 509.1a).
fn started(b: &Board) -> bool {
    b.cre[..b.n_cre]
        .iter()
        .any(|c| c.controller == 0 && c.status & status::BLOCKING != 0)
}

/// The listed pair HB6's rules pick, or `None` when the list has nothing to
/// answer.
pub(super) fn choose(
    v: &SeatView<'_>,
    p: &Pending<'_>,
    b: &Board,
    m: &mut Memory,
) -> Option<usize> {
    let o = v.options(p).ok()?;
    if m.plan.key() != (v.turn(), v.step()) || !started(b) {
        m.plan.plan(v, b, &o);
    }
    m.plan.serve(b, &o)
}

#[cfg(test)]
mod tests {
    use super::{Att, Block, NOBODY, Plan, threat};
    use crate::hbot::board::Creature;
    use crate::hbot::combat::COMMANDER_LOSS;

    /// BR4 counts a commander closing the seat's clock as power 21, so it
    /// outranks an attacker of any plain power.
    #[test]
    fn a_closing_commander_outranks_every_plain_attacker() {
        let mut g = Att {
            cre: Creature {
                power: 3,
                toughness: 3,
                commander: true,
                ..Creature::default()
            },
            ..Att::NONE
        };
        assert_eq!(threat(&g), 3, "a commander that does not close the clock");
        g.clock = true;
        assert_eq!(threat(&g), 3 + COMMANDER_LOSS);
        assert!(
            threat(&g)
                > threat(&Att {
                    cre: Creature {
                        power: 20,
                        toughness: 20,
                        ..Creature::default()
                    },
                    ..Att::NONE
                })
        );
    }

    /// An empty plan has no rows, and a row's second slot is `NOBODY` for an
    /// attacker that is not a menace threat.
    #[test]
    fn an_empty_plan_has_no_rows() {
        let plan = Plan::NEW;
        assert_eq!(plan.n, 0);
        assert_eq!(Block::NONE.first, NOBODY);
        assert_eq!(Block::NONE.second, NOBODY);
    }
}
