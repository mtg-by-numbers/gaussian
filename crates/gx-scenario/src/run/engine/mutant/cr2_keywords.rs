//! `gx-scenario::run::engine::mutant::cr2_keywords`: the wrong engines of the
//! wave-2 `keywords` lane (keyword actions over ops the executor runs).
//! Only this group's hooks run while one of its mutations is active.

use super::{Before, hooks::Hooks};
use crate::run::Refusal;
use crate::run::engine::refused;
use crate::run::engine::{Game, Layout};
use gx_core::control::combat::require::EXERT_LINK;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Arg, Instr, Opcode};
use gx_prog::spell::Timing;
use gx_state::event::facet;
use gx_state::store::d05_cast_resolve::LinkedAbilityRecord;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::{self, ObjRef};
use gx_state::zone::{self, Pos};
use gx_view::ce::BUILTIN_CONTROL_ROUTINE;
use gx_view::ce::part::{Face, Program, attach};
use gx_view::derive::Buffer;
use std::any::Any;

group! {
    Cr2Keywords;
    /// Exchanging life totals exchanges nothing (CR 701.12c).
    ExchangeLifeIgnored,
    /// Exchanging control of permanents exchanges nothing (CR 701.12b).
    ExchangeControlIgnored,
    /// Exchanging control when one permanent left the battlefield still hands
    /// away the surviving permanent (CR 701.12a).
    ExchangeControlPartial,
    /// A life gain from a resolving spell is half what it should be: a
    /// doubled life total gains too little (CR 701.10d).
    GainsHalved,
    /// An Aura attaches to any permanent: its enchant restriction is lost
    /// (CR 701.3b).
    AuraAttachesAnywhere,
    /// A creature dies of lethal damage no more: the state-based action
    /// leaves it on the battlefield (CR 701.8b).
    LethalDamageSurvives,
    /// A milled card goes to exile, where nothing looking in the graveyard
    /// finds it (CR 701.17c).
    MilledCardLost,
    /// A shuffle shuffles nothing: the library keeps its order (CR 701.24a).
    ShuffleIgnored,
    /// Damage a spell marks on a permanent is erased as it resolves, so a
    /// fight leaves nothing on either creature (CR 701.14a, 701.14c).
    FightLeavesNoDamage,
    /// A creature with power 0 or less still deals 1 damage when it fights
    /// (CR 701.14d).
    FightZeroPowerDeals,
    /// A fight creature that left the battlefield still deals 2 damage to the
    /// surviving creature (CR 701.14b).
    FightDepartedDeals,
    /// Doubling or tripling sets power and toughness (layer 7b) to the new
    /// value instead of modifying them (CR 701.10a, 701.11a).
    PtSetNotModified,
    /// The doubled amounts go to the wrong characteristic: power's to
    /// toughness and back (CR 701.10b, 701.11b).
    PtSwapped,
    /// Tripling gives as much as doubling does (CR 701.11b).
    TripleAsDouble,
    /// A negative power or toughness is read as 0 when scaled (CR 701.10c,
    /// 701.11c).
    ScaledNegativeClamped,
    /// Doubling counters adds three times what is there (CR 701.10e).
    CountersAddedTripled,
    /// Doubling the mana in a pool doubles one type of mana only (CR 701.10f).
    ManaOneTypeOnly,
    /// Doubling mana adds colourless mana, not mana of the type doubled
    /// (CR 701.10f).
    ManaAddedColourless,
    /// Doubling mana adds twice what the pool holds (CR 701.10f).
    ManaAddedTwice,
    /// A clash reveals nothing (CR 701.30a, 701.30c).
    ClashNotRevealed,
    /// A clash never puts a card on the bottom (CR 701.30a).
    ClashBottomIgnored,
    /// A clash puts every card on the bottom without asking (CR 701.30a).
    ClashAlwaysBottoms,
    /// The caster answers for every clashing player (CR 701.30c).
    ClashCasterDecides,
    /// The caster decides before the other players, not in turn order from the
    /// active player (CR 701.30c, 101.4).
    ClashControllerFirst,
    /// Each card moves as soon as its player has decided, not together
    /// (CR 701.30c).
    ClashMovesEarly,
    /// A tie in mana value wins the clash (CR 701.30d).
    ClashWinsTies,
    /// Every player clashes, not the caster and one chosen opponent
    /// (CR 701.30b).
    ClashEveryone,
    /// The caster's opponent is the first other seat, not the one they choose
    /// (CR 701.30b).
    ClashOpponentNotChosen,
    /// The highest card wins nothing (CR 701.30d).
    ClashWinIgnored,
    /// Proliferate adds only the first counter kind on each chosen permanent
    /// or player (CR 701.34a).
    ProliferateOnlyOneKind,
    /// Proliferate adds counters to unchosen counter-holding permanents and
    /// players too (CR 701.34a).
    ProliferateUnchosenToo,
    /// Proliferate adds counters to the chosen permanents but never to a
    /// chosen player (CR 701.34a).
    ProliferateSkipsPlayers,
    /// Bolster puts its counters on the creature with the greatest toughness
    /// instead of the least (CR 701.39, 701.39a).
    BolsterWrongCreature,
    /// Support skips its second target creature (CR 701.41, 701.41a).
    SupportSkipsOne,
    /// Adapt puts +1/+1 counters on the creature even when it already has
    /// +1/+1 counters (CR 701.46, 701.46a).
    AdaptAlways,
    /// Explore puts a +1/+1 counter on the creature when a land is revealed
    /// instead of when a nonland is revealed (CR 701.44, 701.44a).
    ExploreLandGetsCounter,
    /// Connive puts a +1/+1 counter on the creature even when a land card is
    /// discarded (CR 701.50, 701.50a).
    ConniveCountsLand,
    /// An exerted creature untaps during its controller's next untap step
    /// anyway (CR 701.43, 701.43a).
    ExertUntapsAnyway,
    /// A cycling ability works nowhere: no hand ability is listed (CR 702.29a).
    CyclingHandIgnored,
    /// Amass creates an Army token even when you already control an Army (CR 701.47a).
    AmassAlwaysCreates,
    /// Amass adds no +1/+1 counters to the chosen Army (CR 701.47, 701.47a).
    AmassNoCounters,
    /// Amass counts an opponent's Army creature as one you control (CR 701.47a).
    AmassCountsOpponentsArmy,
    /// A "ward - pay N life" code carries no life: the ward is paid for
    /// nothing (CR 702.21a, 119.4).
    WardLifeFree,
    /// A face's protection from a quality its filters name is never read: the
    /// `PROTECTION_FILTERED` bit stays clear (CR 702.16a).
    ProtectionFiltersIgnored,
    /// A face's protection from a quality that reads its own entry choice is
    /// never read: the `PROTECTION_CHOSEN` bit stays clear (CR 702.16a, 607.2).
    ProtectionChosenIgnored,
    /// An echo trigger's "echo is due" test is dropped: every upkeep of the
    /// controller triggers it (CR 702.30a, 603.4).
    EchoDueIgnored,
    /// Putting an echo trigger does not record that the question was asked:
    /// a countered trigger leaves the echo due at the next upkeep (CR 702.30a).
    EchoAskedNotRecorded,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::EchoAskedNotRecorded, &["702.30a"]),
    (M::AuraAttachesAnywhere, &["702.5a"]),
    (M::ExchangeLifeIgnored, &["701.12", "701.12c"]),
    (M::ExchangeControlIgnored, &["701.12b"]),
    (M::ExchangeControlPartial, &["701.12a"]),
    (M::GainsHalved, &["701.10d"]),
    (M::AuraAttachesAnywhere, &["701.3b", "702.5", "702.5a"]),
    (M::LethalDamageSurvives, &["701.8b"]),
    (M::MilledCardLost, &["701.17c"]),
    (M::FightLeavesNoDamage, &["701.14", "701.14a", "701.14c"]),
    (M::FightZeroPowerDeals, &["701.14d"]),
    (M::FightDepartedDeals, &["701.14b"]),
    (M::PtSetNotModified, &["701.10", "701.10a", "701.11a"]),
    (M::PtSwapped, &["701.10b", "701.11b"]),
    (M::TripleAsDouble, &["701.11"]),
    (M::ScaledNegativeClamped, &["701.10c", "701.11c"]),
    (M::CountersAddedTripled, &["701.10e"]),
    (M::ManaOneTypeOnly, &["701.10f"]),
    (M::ManaAddedColourless, &["701.10f"]),
    (M::ManaAddedTwice, &["701.10f"]),
    (M::ClashNotRevealed, &["701.30a"]),
    (M::ClashBottomIgnored, &["701.30", "701.30a"]),
    (M::ClashAlwaysBottoms, &["701.30a"]),
    (M::ClashCasterDecides, &["701.30c"]),
    (M::ClashControllerFirst, &["701.30c"]),
    (M::ClashMovesEarly, &["701.30c"]),
    (M::ClashWinsTies, &["701.30d"]),
    (M::ClashEveryone, &["701.30b"]),
    (M::ClashOpponentNotChosen, &["701.30b"]),
    (M::ClashWinIgnored, &["701.30d"]),
    (M::ProliferateOnlyOneKind, &["701.34"]),
    (M::ProliferateUnchosenToo, &["701.34", "701.34a"]),
    (M::BolsterWrongCreature, &["701.39", "701.39a"]),
    (M::BolsterWrongCreature, &["701.39a"]),
    (M::SupportSkipsOne, &["701.41", "701.41a"]),
    (M::SupportSkipsOne, &["701.41a"]),
    (M::AdaptAlways, &["701.46", "701.46a"]),
    (M::AdaptAlways, &["701.46a"]),
    (M::ConniveCountsLand, &["701.50", "701.50a"]),
    (M::ExertUntapsAnyway, &["701.43", "701.43a"]),
    (M::EchoAskedNotRecorded, &["702.30", "702.30a"]),
];

/// This group's claim-scoped wrong engines, each with its CR ids and the
/// scenario file stems it must kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    // The hook drops a DSL program's hand abilities only, not a real card's.
    (
        M::CyclingHandIgnored,
        &["702.29", "702.29a"],
        &["cycling-works-only-from-a-hand"],
    ),
    // The hook intercepts only a scenario-level `op SHUFFLE`; a real card's
    // batched shuffle is compiled (`cr_compile_b` `BatchedShuffleDropped`).
    (
        M::ShuffleIgnored,
        &["701.24", "701.24a"],
        &["shuffle-randomizes-the-library"],
    ),
    // The hook rewrites only a hand-written explore routine; a real explore
    // card's routine is compiled (`cr_compile_r8` `ExploreLandCounted`).
    (
        M::ExploreLandGetsCounter,
        &["701.44", "701.44a"],
        &["explore-a-land-goes-to-hand", "a-map-token-makes-a-creature-explore"],
    ),
    // The hook drops the test only in a stand-in program (`echo-due`); a
    // real echo card's row is the compiled `cond::ECHO` (`cr_compile_r8`).
    (
        M::EchoDueIgnored,
        &["702.30", "702.30a"],
        &[
            "echo-triggers-after-control-is-gained",
            "a-countered-echo-trigger-does-not-ask-again",
        ],
    ),
    (
        M::ProliferateSkipsPlayers,
        &["701.34a"],
        &["proliferate-chooses-any-number-at-once"],
    ),
    // The hook rewrites only a hand-written amass routine; a real amass
    // card's routine is compiled (`cr_compile_r8` `AmassCountersDropped`).
    (
        M::AmassNoCounters,
        &["701.47", "701.47a"],
        &[
            "amass-creates-an-army-then-adds-counters",
            "amass-adds-to-an-army-you-already-control",
            "amass-chooses-among-armies-you-control",
            "amass-ignores-an-opponents-army",
        ],
    ),
    (
        M::AmassAlwaysCreates,
        &["701.47a"],
        &[
            "amass-adds-to-an-army-you-already-control",
            "amass-chooses-among-armies-you-control",
        ],
    ),
    (
        M::AmassCountsOpponentsArmy,
        &["701.47a"],
        &["amass-ignores-an-opponents-army"],
    ),
    (
        M::WardLifeFree,
        &["702.21a", "119.4"],
        &["ward-pay-life-counters-unless-paid"],
    ),
    (
        M::ProtectionFiltersIgnored,
        &["702.16a"],
        &["protection-from-a-creature-type"],
    ),
    (
        M::ProtectionChosenIgnored,
        &["702.16a", "607.2"],
        &["protection-from-the-chosen-type"],
    ),
];

impl M {
    /// Puts back (`LethalDamageSurvives`) or sends to exile (`MilledCardLost`)
    /// the cards the action moved to a graveyard.
    fn moved_back<G: Layout>(self, g: &mut Game<G>, b: &Before) -> Result<(), Refusal> {
        let n = g.n();
        let yard = |z: u8| (0..n).any(|s| zone::graveyard(s) == z);
        for (i, old) in b.slots.iter().enumerate() {
            let Some(now) = g.g.regions().slots.get(i).copied() else {
                continue;
            };
            if now.zone == old.zone || !yard(now.zone) {
                continue;
            }
            let to = match self {
                M::LethalDamageSurvives if old.zone == zone::battlefield(n) => old.zone,
                M::MilledCardLost if (0..n).any(|s| zone::library(s) == old.zone) => {
                    zone::exile(n)
                }
                _ => continue,
            };
            g.move_slot_dirty(i, now.zone, to, Pos::Top)?;
        }
        Ok(())
    }

    /// Undoes any built-in `EXCHANGE_CONTROL` records and restores the swapped
    /// battlefield controllers (CR 701.12b broken).
    fn undo_exchange_control<G: Layout>(g: &mut Game<G>, b: &Before) {
        let mut cleared = false;
        {
            let r = g.g.regions();
            for k in 0..r.ce.len() {
                let is_free = r
                    .ce_free
                    .get(k / 32)
                    .is_some_and(|w| w & (1 << (k % 32)) != 0);
                if !is_free && r.ce[k].routine == BUILTIN_CONTROL_ROUTINE {
                    r.ce[k] = CeRecord::ZERO;
                    if let Some(w) = r.ce_free.get_mut(k / 32) {
                        *w |= 1 << (k % 32);
                    }
                    cleared = true;
                }
            }
        }
        if !cleared {
            return;
        }
        let bf = zone::battlefield(g.n());
        for (i, old) in b.slots.iter().enumerate() {
            let Some(now) = g.g.regions().slots.get(i).copied() else {
                continue;
            };
            if now.zone == bf
                && old.zone == bf
                && now.incarnation == old.incarnation
                && now.controller() != old.controller()
            {
                g.write_slot(i, |s| {
                    s.set_controller(old.controller());
                    s.ctl_base = old.ctl_base;
                });
            }
        }
        g.touched(None, None, facet::CE);
    }

    /// When a spell containing `EXCHANGE_CONTROL` resolves without adding any
    /// built-in control record (e.g. one target left the battlefield), hands
    /// the caster's surviving permanent to the next seat (CR 701.12a broken).
    fn partial_exchange_control<G: Layout>(g: &mut Game<G>, b: &Before) {
        let n = g.n();
        let (stack, bf) = (zone::stack(n), zone::battlefield(n));
        let has_builtin = {
            let r = g.g.regions();
            (0..r.ce.len()).any(|k| {
                let is_free = r
                    .ce_free
                    .get(k / 32)
                    .is_some_and(|w| w & (1 << (k % 32)) != 0);
                !is_free && r.ce[k].routine == BUILTIN_CONTROL_ROUTINE
            })
        };
        if has_builtin {
            return;
        }
        let mut caster = None;
        for (i, old) in b.slots.iter().enumerate() {
            let Some(now) = g.g.regions().slots.get(i).copied() else {
                continue;
            };
            if old.zone != stack || now.zone == stack {
                continue;
            }
            let is_exchange = g.prog.spell(old.card, old.face).is_some_and(|sp| {
                sp.ops
                    .iter()
                    .any(|&w| Instr::decode(w).is_ok_and(|ins| ins.op == Opcode::ExchangeControl))
            });
            if is_exchange {
                caster = Some(old.controller());
                break;
            }
        }
        let Some(ctl) = caster else {
            return;
        };
        let to = (ctl + 1) % g.seats;
        let victim = g
            .g
            .regions()
            .slots
            .iter()
            .enumerate()
            .find(|(_, s)| s.zone == bf && s.controller() == ctl)
            .map(|(i, _)| i);
        if let Some(si) = victim {
            g.write_slot(si, |s| s.set_controller(to));
        }
    }

    /// Clears the asked fact of every slot, as if putting the echo trigger
    /// recorded nothing (CR 702.30a broken).
    fn unask_echo<G: Layout>(g: &mut Game<G>) {
        for w in g.g.regions().facts.iter_mut() {
            *w = gx_state::facts::put(*w, gx_state::facts::ECHO_ASKED, 0);
        }
    }

    /// Clears any live [`EXERT_LINK`] records so exerted permanents untap
    /// normally at their controller's next untap step (CR 701.43a broken).
    fn clear_exert<G: Layout>(g: &mut Game<G>) {
        let r = g.g.regions();
        for k in 0..r.links.len() {
            let is_free = r
                .links_free
                .get(k / 32)
                .is_some_and(|w| w & (1 << (k % 32)) != 0);
            if !is_free && r.links[k].link == EXERT_LINK {
                r.links[k] = LinkedAbilityRecord::ZERO;
                if let Some(w) = r.links_free.get_mut(k / 32) {
                    *w |= 1 << (k % 32);
                }
            }
        }
    }
}

/// One fight spell (at least two `DEAL_DAMAGE` ops and two targets) on the
/// stack before a decision action (`FightZeroPowerDeals`, `FightDepartedDeals`).
struct FightOnStack {
    slot: u16,
    incarnation: u16,
    seat: u8,
    targets: [u32; 2],
    /// `Some(power)` if the target resolved on the battlefield before the
    /// action, else `None` (departed).
    powers: [Option<i16>; 2],
}

/// Whether `obj` resolves to a permanent currently on the battlefield.
fn on_battlefield<G: Layout>(g: &mut Game<G>, obj: u32) -> bool {
    let bf = zone::battlefield(g.n());
    let r = g.g.regions();
    store::resolve(r.slots, ObjRef::from_u32(obj))
        .is_some_and(|si| r.slots.get(usize::from(si)).is_some_and(|s| s.zone == bf))
}

/// Runs a single `DEAL_DAMAGE` op from `src` to `to` for `amount`.
fn deal_wrong<G: Layout>(
    g: &mut Game<G>,
    seat: u8,
    src: u32,
    to: u32,
    amount: u32,
) -> Result<(), Refusal> {
    let op = Instr::new(Opcode::DealDamage, Arg::Reg(0), Arg::Reg(1), Arg::Reg(2))
        .encode()
        .map_err(|e| refused(format!("DEAL_DAMAGE: {e:?}")))?;
    let mut regs = [0u32; 8];
    regs[0] = src;
    regs[1] = to;
    regs[2] = amount;
    let _ = g.exec(seat, regs, &[op, Op::ZERO])?;
    Ok(())
}

/// Saves every fight spell on the stack with its targets and their battlefield
/// power before a decision action.
fn fight_spells_before<G: Layout>(g: &mut Game<G>) -> Option<Box<dyn Any>> {
    let n = g.n();
    let (stack, bf) = (zone::stack(n), zone::battlefield(n));
    let on_stack: Vec<u16> = {
        let r = g.g.regions();
        zone::segment(r.order, r.zones, r.index, stack).to_vec()
    };
    if on_stack.is_empty() {
        return None;
    }
    let mut out = Vec::new();
    let mut pulled = false;
    for sl in on_stack {
        let Some(s) = g.g.regions().slots.get(usize::from(sl)).copied() else {
            continue;
        };
        let Some(spell) = g.prog.spell(s.card, s.face) else {
            continue;
        };
        let dmg_ops = spell
            .ops
            .iter()
            .filter(|&&w| Instr::decode(w).is_ok_and(|ins| ins.op == Opcode::DealDamage))
            .count();
        if dmg_ops < 2 || spell.targets.len() < 2 {
            continue;
        }
        if !pulled {
            let _ = gx_view::chars::pull(&*g.g, &mut *g.d, &g.prog, &mut *g.walk);
            pulled = true;
        }
        let obj = ObjRef {
            slot: sl,
            incarnation: s.incarnation,
        };
        let t = gx_core::control::cast::targets_of(&mut *g.g, obj, 2);
        let mut powers = [None; 2];
        {
            let r = g.g.regions();
            let v = g.d.view();
            for (k, &tk) in t.iter().take(2).enumerate() {
                powers[k] = store::resolve(r.slots, ObjRef::from_u32(tk))
                    .filter(|&si| r.slots.get(usize::from(si)).is_some_and(|x| x.zone == bf))
                    .and_then(|si| gx_view::chars::get(&v, usize::from(si)).map(|e| e.power));
            }
        }
        out.push(FightOnStack {
            slot: sl,
            incarnation: s.incarnation,
            seat: s.controller(),
            targets: [t[0], t[1]],
            powers,
        });
    }
    (!out.is_empty()).then(|| Box::new(out) as Box<dyn Any>)
}

impl Hooks for M {
    fn op<G: Layout>(self, g: &mut Game<G>, code: Opcode, regs: &[u32; 8]) -> Option<u32> {
        match self {
            M::ExchangeLifeIgnored => (code == Opcode::ExchangeLife).then_some(1),
            M::ShuffleIgnored => (code == Opcode::Shuffle).then_some(1),
            M::FightZeroPowerDeals if code == Opcode::DealDamage && (regs[2] as i32) <= 0 => {
                let mut r = *regs;
                r[2] = 1;
                let op = Instr::new(code, Arg::Reg(0), Arg::Reg(1), Arg::Reg(2))
                    .encode()
                    .ok()?;
                g.exec(0, r, &[op, Op::ZERO]).ok()?.ok()?;
                Some(1)
            }
            M::FightDepartedDeals
                if code == Opcode::DealDamage
                    && !on_battlefield(g, regs[0])
                    && on_battlefield(g, regs[1]) =>
            {
                let mut r = *regs;
                r[2] = 2;
                let op = Instr::new(code, Arg::Reg(0), Arg::Reg(1), Arg::Reg(2))
                    .encode()
                    .ok()?;
                g.exec(0, r, &[op, Op::ZERO]).ok()?.ok()?;
                Some(1)
            }
            _ => None,
        }
    }

    fn before<G: Layout>(
        self,
        g: &mut Game<G>,
        code: Option<Opcode>,
        _regs: &[u32; 8],
    ) -> Option<Box<dyn Any>> {
        if code.is_none() && matches!(self, M::FightZeroPowerDeals | M::FightDepartedDeals) {
            fight_spells_before(g)
        } else {
            None
        }
    }

    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        b: &Before,
        saved: Option<&dyn Any>,
    ) -> Result<(), Refusal> {
        match self {
            M::GainsHalved => {
                let r = g.g.regions();
                for (s, &old) in r.seats.iter_mut().zip(&b.lives) {
                    if s.life > old {
                        s.life = old + (s.life - old) / 2;
                    }
                }
            }
            M::FightLeavesNoDamage => {
                for (i, old) in b.slots.iter().enumerate() {
                    let marked = g.g.regions().slots.get(i).is_some_and(|s| s.damage > old.damage);
                    if marked {
                        g.write_slot(i, |s| s.damage = old.damage);
                    }
                }
            }
            M::FightZeroPowerDeals | M::FightDepartedDeals => {
                let Some(fights) = saved.and_then(|a| a.downcast_ref::<Vec<FightOnStack>>()) else {
                    return Ok(());
                };
                let stack = zone::stack(g.n());
                for f in fights {
                    let left_stack = {
                        let now = g.g.regions().slots.get(usize::from(f.slot)).copied();
                        b.slots.get(usize::from(f.slot)).is_some_and(|old| {
                            old.zone == stack && old.incarnation == f.incarnation
                        }) && now.is_none_or(|s| s.zone != stack || s.incarnation != f.incarnation)
                    };
                    if !left_stack {
                        continue;
                    }
                    for (k, other) in [(0usize, 1usize), (1, 0)] {
                        if !on_battlefield(g, f.targets[other]) {
                            continue;
                        }
                        match self {
                            M::FightZeroPowerDeals if f.powers[k].is_some_and(|p| p <= 0) => {
                                deal_wrong(g, f.seat, f.targets[k], f.targets[other], 1)?;
                            }
                            M::FightDepartedDeals if f.powers[k].is_none() => {
                                deal_wrong(g, f.seat, f.targets[k], f.targets[other], 2)?;
                            }
                            _ => {}
                        }
                    }
                }
            }
            M::LethalDamageSurvives | M::MilledCardLost => self.moved_back(g, b)?,
            M::ExchangeControlIgnored => Self::undo_exchange_control(g, b),
            M::ExchangeControlPartial => Self::partial_exchange_control(g, b),
            M::ExertUntapsAnyway => Self::clear_exert(g),
            M::EchoAskedNotRecorded => Self::unask_echo(g),
            _ => {}
        }
        Ok(())
    }

    fn row(self, _ctx: &super::hooks::FaceCtx<'_>, face: &mut Face, _timing: &mut Timing) {
        if self == M::AuraAttachesAnywhere && face.attach == attach::AURA {
            face.enchant = 0;
        }
    }
}
