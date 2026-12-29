//! Shared combat harness for `combat_checks` and `combat_options_legal`
//! (CR 508.1, 509.1; docs/hld/10-combat.md).

#![allow(dead_code)]

use core::marker::PhantomData;
use gx_view::ce::part::features::Features;

use gx_compile::layout::types as ty;
use gx_core::control::combat::operand;
pub use gx_core::control::game::{self, Setup};
pub use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, Outcome, StepError, StoreRng, apply, step,
};
pub use gx_core::legal::{class, code};
use gx_prog::combat::{Check, Kind, Scope, flags};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, GENERIC, Leg, Pips, Spell, mana_bit};
pub use gx_state::event::{Event, EventKind, mana as emana};
pub use gx_state::journal::{Full, FullLog, Journal, Undo};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
pub use gx_state::store::{ObjRef, n4};
pub use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Filter, Op as PartOp, Part, Program, Static, layer};
use gx_view::chars::{ch_flag, kw};

pub type St = n4::Store;
pub type Dv = n4::Derived;
pub type J = Undo;
pub type Rec = gx_log::replay::Record<St>;

/// A `Full` log a game can start into: `()` records nothing, a record starts
/// from the store the game seeds (#437).
pub trait StartLog {
    fn start(g: &St) -> Self;
}

impl StartLog for () {
    fn start(_g: &St) {}
}

impl StartLog for Rec {
    fn start(g: &St) -> Self {
        Rec::new(*g)
    }
}

// Card ids (no card-type words in identifiers).
pub const BEAR: u16 = 101;
pub const DUTY_GUARD: u16 = 102;
pub const LURE_BEAST: u16 = 103;
pub const MENACE_MUST: u16 = 104;
pub const MENACE_PLAIN: u16 = 105;
pub const MUST_PLAIN: u16 = 106;
pub const TOLL_BOAR: u16 = 107;
pub const TOLL_BOAR_W: u16 = 108;
pub const TOLL_MUST_ATK: u16 = 109;
pub const TOLL_GUARD: u16 = 110;
pub const TOLL_GUARD_W: u16 = 111;
pub const TOLL_MUST_BLK: u16 = 112;
pub const TAX_WARD: u16 = 113;
pub const MUST_BOAR: u16 = 114;
pub const SPRING_G: u16 = 115;
pub const DUAL_WR: u16 = 116;
pub const MUST_FREE: u16 = 117;
pub const GATE_WARD: u16 = 118;
pub const GATE_GUARD: u16 = 119;
/// An enchantment whose static forbids small creatures from blocking yours
/// (CR 509.1b).
pub const VEIL: u16 = 120;
/// A 3/3 creature, the blocker the veil does not forbid.
pub const TOWERING_OX: u16 = 121;
/// A land with `{T}: add {W}` and `{T}, pay 1 life: add {R}`: the red
/// ability costs more than `{T}`, so a payment window lists it whatever the
/// locked total needs (the window's "keeps the total payable" test reaches
/// cost-free abilities only).
pub const PAIN_WR: u16 = 122;
/// A 2/2 creature with flying (CR 702.9).
pub const FLYING_BIRD: u16 = 123;
/// A 2/2 creature that all creatures with flying able to block it must block
/// (CR 509.1c).
pub const FLYING_LURE: u16 = 124;
/// An Aura whose static requires all creatures to attack the enchanted
/// permanent's controller each combat if able (CR 508.1d).
pub const HOST_MARK: u16 = 125;
/// An Aura whose static makes the enchanted creature goaded by the Aura's
/// controller (CR 701.15b): it attacks each combat and avoids that player.
pub const GOAD_AURA: u16 = 126;

/// An enchantment whose static gives its controller's creatures flying
/// (CR 702.9, 613.1f).
pub const FLY_GRANTER: u16 = 127;
pub const SOLO_MENACE: u16 = 128;
pub const CAP1_LURE: u16 = 129;
/// A 2/2 creature with banding (CR 702.22a).
pub const BANDER: u16 = 130;
/// A 3/3 creature with trample (CR 702.19a).
pub const TRAMPLER: u16 = 131;
/// An Aura and an Equipment without an ability (CR 303.4, 301.5).
pub const PLAIN_AURA: u16 = 132;
pub const PLAIN_BLADE: u16 = 133;
/// "Creatures you control can't be blocked by enchanted / equipped / modified
/// creatures" (CR 509.1b, 700.9).
pub const VEIL_ENCHANTED: u16 = 134;
pub const VEIL_EQUIPPED: u16 = 135;
pub const VEIL_MODIFIED: u16 = 136;

const FLY_GRANT_ROUTINE: u16 = 0x2014;
const MUST_ATK_ROUTINE: u16 = 0x2010;
/// The routine of a static "is goaded" (CR 701.15b): the requirement on the host.
const GOAD_AURA_ROUTINE: u16 = 0x2013;
/// The routine of an effect's goad (CR 701.15b): `Op::Rule` with the goad marker.
pub const GOAD_ROUTINE: u16 = 0x2011;
/// The routine of "attacks that player if able" (CR 508.1d): the spare bit and marker.
pub const ATTACK_PLAYER_ROUTINE: u16 = 0x2012;
const MANA_ROUTINES: u16 = 200;

const GREEN: [u32; 1] = [emana::word(emana::key(0, 4, emana::GENERIC), 1)];
const WHITE: [u32; 1] = [emana::word(emana::key(0, 0, emana::GENERIC), 1)];
const RED: [u32; 1] = [emana::word(emana::key(0, 3, emana::GENERIC), 1)];
/// "Pay half your life" (CR 119.4).
const LIFE_1: [Leg; 1] = [Leg {
    kind: gx_prog::spell_legs::LIFE_HALF,
    n: 0,
    filter: gx_prog::filter::Filter::ANY,
}];

const fn generic_pips(n: u8) -> Pips {
    let mut p = [0u8; 8];
    p[GENERIC] = n;
    p
}

const fn white_pips(n: u8) -> Pips {
    let mut p = [0u8; 8];
    p[0] = n;
    p
}

const CHK_MUST_BLK: [Check; 1] = [Check {
    kind: Kind::BlockRequire,
    scope: Scope::SelfOnly,
    flags: 0,
    pips: [0; 8],
    who: gx_prog::filter::Filter::ANY,
    by: gx_prog::filter::Filter::ANY,
    ..Check::NONE
}];
const CHK_LURE: [Check; 1] = [Check {
    kind: Kind::LureRequire,
    scope: Scope::SelfOnly,
    flags: 0,
    pips: [0; 8],
    who: gx_prog::filter::Filter::ANY,
    by: gx_prog::filter::Filter::ANY,
    ..Check::NONE
}];
const CHK_BE_BLOCKED: [Check; 1] = [Check {
    kind: Kind::BeBlockedRequire,
    scope: Scope::SelfOnly,
    flags: 0,
    pips: [0; 8],
    who: gx_prog::filter::Filter::ANY,
    by: gx_prog::filter::Filter::ANY,
    ..Check::NONE
}];
const CHK_ATK_1: [Check; 1] = [Check {
    kind: Kind::AttackCost,
    scope: Scope::SelfOnly,
    flags: 0,
    pips: generic_pips(1),
    who: gx_prog::filter::Filter::ANY,
    by: gx_prog::filter::Filter::ANY,
    ..Check::NONE
}];
const CHK_ATK_W: [Check; 1] = [Check {
    kind: Kind::AttackCost,
    scope: Scope::SelfOnly,
    flags: 0,
    pips: white_pips(1),
    who: gx_prog::filter::Filter::ANY,
    by: gx_prog::filter::Filter::ANY,
    ..Check::NONE
}];
const CHK_BLK_1: [Check; 1] = [Check {
    kind: Kind::BlockCost,
    scope: Scope::SelfOnly,
    flags: 0,
    pips: generic_pips(1),
    who: gx_prog::filter::Filter::ANY,
    by: gx_prog::filter::Filter::ANY,
    ..Check::NONE
}];
const CHK_BLK_W: [Check; 1] = [Check {
    kind: Kind::BlockCost,
    scope: Scope::SelfOnly,
    flags: 0,
    pips: white_pips(1),
    who: gx_prog::filter::Filter::ANY,
    by: gx_prog::filter::Filter::ANY,
    ..Check::NONE
}];
const CHK_MUST_BLK_COST_1: [Check; 2] = [
    Check {
        kind: Kind::BlockRequire,
        scope: Scope::SelfOnly,
        flags: 0,
        pips: [0; 8],
        who: gx_prog::filter::Filter::ANY,
        by: gx_prog::filter::Filter::ANY,
        ..Check::NONE
    },
    Check {
        kind: Kind::BlockCost,
        scope: Scope::SelfOnly,
        flags: 0,
        pips: generic_pips(1),
        who: gx_prog::filter::Filter::ANY,
        by: gx_prog::filter::Filter::ANY,
        ..Check::NONE
    },
];
const CHK_TAX_YOU_2: [Check; 1] = [Check {
    kind: Kind::AttackCost,
    scope: Scope::AttackingYou,
    flags: 0,
    pips: generic_pips(2),
    who: gx_prog::filter::Filter::ANY,
    by: gx_prog::filter::Filter::ANY,
    ..Check::NONE
}];
/// An attack tax that applies only while its source is untapped (CR 611.3a).
const CHK_GATED_ATK_1: [Check; 1] = [Check {
    kind: Kind::AttackCost,
    scope: Scope::AttackingYou,
    flags: flags::SOURCE_UNTAPPED,
    pips: generic_pips(1),
    who: gx_prog::filter::Filter::ANY,
    by: gx_prog::filter::Filter::ANY,
    ..Check::NONE
}];
/// A block tax that applies only while its source is attacking (CR 611.3a).
const CHK_GATED_BLK_1: [Check; 1] = [Check {
    kind: Kind::BlockCost,
    scope: Scope::AllCreatures,
    flags: flags::SOURCE_ATTACKING,
    pips: generic_pips(1),
    who: gx_prog::filter::Filter::ANY,
    by: gx_prog::filter::Filter::ANY,
    ..Check::NONE
}];
/// The empty atom cell of a filter constant.
const NO_ATOM: gx_prog::filter::Atom = gx_prog::filter::Atom {
    kind: 0,
    cmp: 0,
    value: 0,
    clauses: 0,
};
/// Power 2 or less, the only atom the veil's `by` filter reads (CR 208.1).
const SMALL_BLOCKER: gx_prog::filter::Filter = gx_prog::filter::Filter {
    atoms: [
        gx_prog::filter::Atom {
            kind: gx_prog::filter::atom::POWER,
            cmp: gx_prog::filter::cmp::LE,
            value: 2,
            clauses: 0xff,
        },
        NO_ATOM,
        NO_ATOM,
        NO_ATOM,
    ],
    atoms_n: 1,
    ..gx_prog::filter::Filter::ANY
};
/// "Creatures you control can't be blocked by creatures with power 2 or less"
/// (CR 509.1b).
const CHK_BLOCKED_BY_SMALL: [Check; 1] = [Check {
    kind: Kind::CantBeBlockedBy,
    scope: Scope::YourCreatures,
    flags: 0,
    pips: [0; 8],
    who: gx_prog::filter::Filter::ANY,
    by: SMALL_BLOCKER,
    ..Check::NONE
}];
/// The veil's check for a blocker that has the [`atom::worn`] bit `mask`.
const fn blocked_by_worn(mask: u8) -> [Check; 1] {
    use gx_prog::filter::{Atom, Filter, atom};
    let mut by = Filter::ANY;
    by.atoms[0] = Atom {
        kind: atom::WORN,
        cmp: gx_prog::filter::cmp::EQ,
        value: mask as i16,
        clauses: 0xff,
    };
    by.atoms_n = 1;
    let mut c = CHK_BLOCKED_BY_SMALL[0];
    c.by = by.with_needs();
    [c]
}
const CHK_BLOCKED_BY_ENCHANTED: [Check; 1] = blocked_by_worn(gx_prog::filter::atom::worn::ENCHANTED);
const CHK_BLOCKED_BY_EQUIPPED: [Check; 1] = blocked_by_worn(gx_prog::filter::atom::worn::EQUIPPED);
const CHK_BLOCKED_BY_MODIFIED: [Check; 1] = blocked_by_worn(gx_prog::filter::atom::worn::MODIFIED);
/// Creature with flying, tested on the blocker's signature (CR 509.1c, 702.9).
const FLYING_BLOCKER: gx_prog::filter::Filter = {
    let bits = (ty::CREATURE as u128) | ((kw::FLYING as u128) << gx_prog::filter::sig::KEYWORDS);
    let mut f = gx_prog::filter::Filter::ANY;
    f.clauses[0] = gx_prog::filter::Clause { mask: bits, want: bits, patch: 0 };
    f.n = 1;
    f
};
const CHK_FLYING_LURE: [Check; 1] = [Check {
    kind: Kind::LureRequire,
    by: FLYING_BLOCKER,
    ..Check::NONE
}];
const CHK_ATTACK_HOST_CTL: [Check; 1] = [Check {
    kind: Kind::AttackHostController,
    scope: Scope::AllCreatures,
    ..Check::NONE
}];
const CHK_GOADED_ATTACHED: [Check; 1] = [Check {
    kind: Kind::GoadedBySource,
    scope: Scope::Attached,
    ..Check::NONE
}];
const fn cap1_req(kind: Kind) -> [Check; 2] {
    let mut pips = [0u8; 8];
    pips[0] = 1;
    [Check { kind, ..Check::NONE }, Check { kind: Kind::MaxBlockers, pips, ..Check::NONE }]
}
const CHK_SOLO_MENACE: [Check; 2] = cap1_req(Kind::BeBlockedRequire);
const CHK_CAP1_LURE: [Check; 2] = cap1_req(Kind::LureRequire);
const GOAD_AURA_STATIC: [Static; 1] = [Static {
    routine: GOAD_AURA_ROUTINE,
    parts: 1,
    zones: 0,
}];
const FLY_GRANT_STATIC: [Static; 1] = [Static {
    routine: FLY_GRANT_ROUTINE,
    parts: 1,
    zones: 0,
}];
const MUST_ATK_STATIC: [Static; 1] = [Static {
    routine: MUST_ATK_ROUTINE,
    parts: 1,
    zones: 0,
}];

pub struct Book {
    add_mana: [Op; 3],
    /// How many times the engine asked for a card's combat checks.
    pub check_calls: core::cell::Cell<u32>,
}

impl Book {
    pub fn new() -> Self {
        let mut add_mana = [Op::ZERO; 3];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add_mana).unwrap();
        Self {
            add_mana,
            check_calls: core::cell::Cell::new(0),
        }
    }

    fn mana_ab(&self, card: u16, i: u8) -> Option<Ability<'_>> {
        let consts: &'static [u32] = match (card, i) {
            (SPRING_G, 0) => &GREEN,
            (DUAL_WR | PAIN_WR, 0) => &WHITE,
            (DUAL_WR | PAIN_WR, 1) => &RED,
            _ => return None,
        };
        let costs: &'static [Leg] = if (card, i) == (PAIN_WR, 1) {
            &LIFE_1
        } else {
            &[]
        };
        let routine = MANA_ROUTINES + (card - SPRING_G) * 4 + u16::from(i);
        Some(Ability {
            any_player: false,
            cost: [0; 8],
            tap: true,
            mana: mana_bit(false, true, false, false),
            effect: Spell {
                ops: &self.add_mana,
                consts,
                routine,
                ..Spell::EMPTY
            },
            costs,
            identity: 0,
            zone: 0,
        })
    }
}

impl Program for Book {
    fn face(&self, card: u16, _face: u8) -> Face {
        match card {
            SPRING_G | DUAL_WR | PAIN_WR => Face {
                types: ty::LAND,
                name: u32::from(card),
                ..Face::default()
            },
            TAX_WARD | GATE_WARD => Face {
                types: ty::ENCHANTMENT,
                name: u32::from(card),
                ..Face::default()
            },
            PLAIN_BLADE => Face {
                types: ty::ARTIFACT,
                attach: gx_view::ce::part::attach::EQUIPMENT,
                name: u32::from(card),
                ..Face::default()
            },
            VEIL | FLY_GRANTER | VEIL_ENCHANTED | VEIL_EQUIPPED | VEIL_MODIFIED => Face {
                types: ty::ENCHANTMENT,
                name: u32::from(card),
                ..Face::default()
            },
            HOST_MARK | GOAD_AURA | PLAIN_AURA => Face {
                types: ty::ENCHANTMENT,
                attach: gx_view::ce::part::attach::AURA,
                name: u32::from(card),
                ..Face::default()
            },
            TOWERING_OX | TRAMPLER => Face {
                types: ty::CREATURE,
                power: 3,
                toughness: 3,
                keywords: if card == TRAMPLER { kw::TRAMPLE } else { 0 },
                name: u32::from(card),
                ..Face::default()
            },
            FLYING_BIRD | FLYING_LURE => Face {
                types: ty::CREATURE,
                power: 2,
                toughness: 2,
                keywords: if card == FLYING_BIRD { kw::FLYING } else { 0 },
                name: u32::from(card),
                ..Face::default()
            },
            BEAR | DUTY_GUARD | LURE_BEAST | MENACE_MUST | MENACE_PLAIN | MUST_PLAIN
            | TOLL_BOAR | TOLL_BOAR_W | TOLL_MUST_ATK | TOLL_GUARD | TOLL_GUARD_W
            | TOLL_MUST_BLK | MUST_BOAR | MUST_FREE | GATE_GUARD
            | SOLO_MENACE | CAP1_LURE | BANDER => Face {
                types: ty::CREATURE,
                power: 2,
                toughness: 2,
                keywords: match card {
                    MENACE_MUST | MENACE_PLAIN | SOLO_MENACE => kw::MENACE,
                    BANDER => kw::BANDING,
                    _ => 0,
                },
                name: u32::from(card),
                ..Face::default()
            },
            _ => Face::default(),
        }
    }

    fn statics(&self, card: u16, _: u8) -> &[Static] {
        match card {
            TOLL_MUST_ATK | MUST_BOAR | MUST_FREE => &MUST_ATK_STATIC,
            GOAD_AURA => &GOAD_AURA_STATIC,
            FLY_GRANTER => &FLY_GRANT_STATIC,
            _ => &[],
        }
    }

    fn part(&self, routine: u16, part: u8) -> Option<Part> {
        if routine == FLY_GRANT_ROUTINE && part == 0 {
            return Some(Part {
                ext: 0,
                layer: layer::L6,
                op: PartOp::AddKeywords,
                arg: kw::FLYING,
                p: 0,
                t: 0,
                from_regs: false,
                cda: false,
                filter: Filter {
                    types_any: ty::CREATURE,
                    ctl: gx_view::ce::part::Rel::You,
                    ..Filter::default()
                },
            });
        }
        if routine == ATTACK_PLAYER_ROUTINE && part == 0 {
            return Some(Part {
                ext: 0,
                layer: layer::RULES,
                op: PartOp::Rule,
                arg: u64::from(ch_flag::spare::ATTACK_PLAYER) << ch_flag::RULE_SPARE_SHIFT,
                p: gx_core::control::combat::require::ATTACK_PLAYER,
                t: 0,
                from_regs: false,
                cda: false,
                filter: Filter::default(),
            });
        }
        let goad = routine == GOAD_ROUTINE;
        ((routine == MUST_ATK_ROUTINE || goad || routine == GOAD_AURA_ROUTINE) && part == 0).then_some(Part {
            ext: 0,
            layer: layer::RULES,
            op: PartOp::Rule,
            arg: u64::from(ch_flag::MUST_ATTACK >> ch_flag::RULE_SHIFT),
            p: if goad { gx_core::control::combat::require::GOAD } else { 0 },
            t: 0,
            from_regs: false,
            cda: false,
            filter: match routine {
                GOAD_AURA_ROUTINE => Filter::ATTACHED,
                MUST_ATK_ROUTINE => Filter::SELF,
                _ => Filter::default(),
            },
        })
    }

    fn has_rules(&self) -> bool {
        true
    }

    fn features(&self) -> Features {
        Features {
            flex_mana: true,
            ..Features::NONE
        }
    }

    /// Subtype 1 is Equipment, subtype 2 Aura.
    fn attachment_subtypes(&self) -> [u16; 2] {
        [1, 2]
    }

    fn subtypes(&self, card: u16, _face: u8) -> gx_prog::filter::Subtypes {
        let mut s = [0; gx_prog::filter::SUBTYPE_CELLS];
        s[0] = match card {
            PLAIN_BLADE => 1,
            PLAIN_AURA => 2,
            _ => 0,
        };
        s
    }

    fn has_combat_checks(&self) -> bool {
        true
    }

    fn combat_checks(&self, card: u16, _: u8) -> &[Check] {
        self.check_calls.set(self.check_calls.get() + 1);
        match card {
            DUTY_GUARD => &CHK_MUST_BLK,
            LURE_BEAST => &CHK_LURE,
            MENACE_MUST | MUST_PLAIN => &CHK_BE_BLOCKED,
            TOLL_BOAR | TOLL_MUST_ATK => &CHK_ATK_1,
            TOLL_BOAR_W => &CHK_ATK_W,
            TOLL_GUARD => &CHK_BLK_1,
            TOLL_GUARD_W => &CHK_BLK_W,
            TOLL_MUST_BLK => &CHK_MUST_BLK_COST_1,
            TAX_WARD => &CHK_TAX_YOU_2,
            GATE_WARD => &CHK_GATED_ATK_1,
            GATE_GUARD => &CHK_GATED_BLK_1,
            VEIL => &CHK_BLOCKED_BY_SMALL,
            VEIL_ENCHANTED => &CHK_BLOCKED_BY_ENCHANTED,
            VEIL_EQUIPPED => &CHK_BLOCKED_BY_EQUIPPED,
            VEIL_MODIFIED => &CHK_BLOCKED_BY_MODIFIED,
            FLYING_LURE => &CHK_FLYING_LURE,
            HOST_MARK => &CHK_ATTACK_HOST_CTL,
            GOAD_AURA => &CHK_GOADED_ATTACHED,
            SOLO_MENACE => &CHK_SOLO_MENACE,
            CAP1_LURE => &CHK_CAP1_LURE,
            _ => &[],
        }
    }

    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        self.mana_ab(card, i)
    }

    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        let k = r.checked_sub(MANA_ROUTINES)?;
        self.mana_ab(SPRING_G + k / 4, (k % 4) as u8)
    }
}

const DECK: [u16; 12] = [1; 12];

impl Default for Book {
    fn default() -> Self {
        Self::new()
    }
}
pub struct W<J = Undo, L = (), P = Book> {
    pub g: Box<St>,
    pub d: Box<Dv>,
    pub x: Box<Scratch>,
    pub book: P,
    /// The `Full` log: `()` under `Undo`, a replayable record under `Full`.
    pub log: L,
    next: u16,
    j: PhantomData<J>,
}
impl W {
    pub fn new(seed: u64) -> Self {
        Self::start(seed)
    }
}
/// The ATTACK code for `o` against `target` (a seat or an object).
pub fn attack_code(o: ObjRef, target: u32) -> u32 {
    code(class::ATTACK, operand(o.slot, target))
}
/// The BLOCK code for `blocker` on `attacker`'s combatant row.
pub fn block_code(g: &St, blocker: ObjRef, attacker: ObjRef) -> u32 {
    let n = u16::from_le_bytes([g.combat[4], g.combat[5]]) as usize;
    let row = (0..n)
        .find(|&i| g.combatants[i].obj == attacker.to_u32())
        .expect("attacker row");
    code(class::BLOCK, operand(blocker.slot, row as u32))
}
impl W {
    pub fn attack_code(o: ObjRef, target: u32) -> u32 {
        attack_code(o, target)
    }
}
impl<J, L, P> W<J, L, P> {
    pub fn block_code(&self, blocker: ObjRef, attacker: ObjRef) -> u32 {
        block_code(&self.g, blocker, attacker)
    }
}

impl W<Full, Rec> {
    /// A game whose `Full` log is a `gx-log` record, so every step replays
    /// (#437): the record starts from the store `game::start` seeds.
    pub fn logged(seed: u64) -> Self {
        Self::start(seed)
    }

    /// The next free slot the harness hands out (a logged game puts a card
    /// in it through a `ZoneMove` row, never a bare store write).
    pub fn next_slot(&mut self) -> u16 {
        let s = self.next;
        self.next += 1;
        s
    }

    /// Replays the record and compares it with the live store (#437).
    pub fn verify(&self) -> Result<u32, gx_log::replay::ReplayError> {
        gx_log::replay::verify(&self.log, &self.g).map(|r| r.events)
    }

    /// The rows of the record holding kind `k`.
    pub fn count(&self, k: EventKind) -> usize {
        (0..self.log.log.len())
            .filter(|&i| self.log.log.event(i).and_then(|e| e.event_kind()) == Some(k))
            .count()
    }
}

impl<J: Journal, L: FullLog + StartLog, P: Program + Default> W<J, L, P> {
    /// Seeds the store, starts the four-seat game into `log` (`Rec::new` for
    /// the logged games, `()` otherwise) and steps to the first priority.
    pub fn start(seed: u64) -> Self {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let log = L::start(&g);
        let mut w = Self {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: P::default(),
            log,
            next: 400,
            j: PhantomData,
        };
        let decks: [&[u16]; 4] = [&DECK; 4];
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &w.book, &mut *w.x);
        let mut cx = Ctx::<J, L, St, StoreRng>::new(&mut w.g, &mut w.d, &mut w.log, &mut env);
        game::start(
            &mut cx,
            &Setup {
                decks: &decks,
                life: 20,
                format: 0,
            },
        )
        .unwrap();
        let o = w.step();
        w.until(o, |_, d| d.kind == DecisionKind::Priority);
        w
    }

    pub fn active(&mut self) -> u8 {
        gx_core::control::step::active(&mut *self.g)
    }

    pub fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let armed = gx_alloc::check::arm();
        let r =
            step::<J, L, St, StoreRng>(&mut self.g, &mut self.d, &mut self.log, &mut env).unwrap();
        assert_eq!(armed.disarm(), 0, "step allocated");
        r
    }

    pub fn try_apply(&mut self, d: &Decision, i: u16) -> Result<Outcome, StepError> {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let armed = gx_alloc::check::arm();
        let r = apply::<J, L, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut env,
            d.tag,
            i,
        );
        assert_eq!(armed.disarm(), 0, "apply allocated");
        r
    }

    pub fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        self.try_apply(d, i).unwrap()
    }

    pub fn until(
        &mut self,
        mut o: Outcome,
        mut stop: impl FnMut(&mut Self, &Decision) -> bool,
    ) -> Outcome {
        for _ in 0..2000 {
            let Outcome::Decision(d) = o else {
                return o;
            };
            if stop(self, &d) {
                return o;
            }
            o = self.apply(&d, 0);
        }
        panic!("no stop");
    }

    pub fn to(&mut self, kind: DecisionKind) -> Decision {
        let o = self.step();
        match self.until(o, |_, d| d.kind == kind) {
            Outcome::Decision(d) => d,
            o => panic!("no {kind:?}: {o:?}"),
        }
    }

    pub fn create(&mut self, card: u16, owner: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(
            0,
            u32::from(slot),
            pack_dest(zone::battlefield(n4::N), Pos::Bottom),
            Cause::Create,
        )
        .with_b(u32::from(card) | u32::from(owner) << 24);
        let r =
            gx_state::event::emit::<J, L, St>(&mut self.g, &mut self.d, &mut self.log, &ev, &[])
                .unwrap();
        self.g.slots[r.slot as usize].set_controller(owner);
        self.g.slots[r.slot as usize].status &= !status::SICK;
        r
    }

    /// Attaches `x` to `host` (CR 701.3a).
    pub fn attach(&mut self, x: ObjRef, host: ObjRef) {
        let ev = Event::new(EventKind::Attach, 0)
            .with_a(x.to_u32())
            .with_b(host.to_u32());
        gx_state::event::emit::<J, L, St>(&mut self.g, &mut self.d, &mut self.log, &ev, &[])
            .unwrap();
    }

    pub fn codes(&mut self, d: &Decision) -> Vec<u32> {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut cx =
            Ctx::<J, L, St, StoreRng>::new(&mut self.g, &mut self.d, &mut self.log, &mut env);
        let f = cx.frame(d.frame).unwrap();
        (0..d.count)
            .map(|i| gx_core::legal::nth(&mut cx, f, d.kind, u32::from(i)).unwrap())
            .collect()
    }

    pub fn pick(&mut self, d: &Decision, want: u32) -> Outcome {
        let codes = self.codes(d);
        let i = codes
            .iter()
            .position(|&c| c == want)
            .unwrap_or_else(|| panic!("code {want:#x} not in {codes:#x?}"));
        self.apply(d, i as u16)
    }

    pub fn declare_attackers(&mut self, pairs: &[(ObjRef, u8)]) -> Outcome {
        let mut d = self.to(DecisionKind::DeclareAttackers);
        for &(o, t) in pairs {
            match self.pick(&d, attack_code(o, u32::from(t))) {
                Outcome::Decision(next) if next.kind == DecisionKind::DeclareAttackers => d = next,
                other => return other,
            }
        }
        let done = code(class::DONE, 0);
        if self.codes(&d).contains(&done) {
            self.pick(&d, done)
        } else {
            Outcome::Decision(d)
        }
    }
}

pub fn next_seat(a: u8) -> u8 {
    (a + 1) % 4
}
