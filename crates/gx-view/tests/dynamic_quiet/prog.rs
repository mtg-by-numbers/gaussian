//! The cards of `dynamic_quiet`: one for each kind of dynamic static condition,
//! and their program.

use super::*;
use gx_prog::cond_tree::{Group, Node, Tree};
use gx_prog::static_cond::{Compound, Leaf};
use gx_view::ce::part::linked as link_code;
use gx_view::ce::part::{COUNT_HAND, COUNT_YARD};

/// A 2/2 creature: a host.
pub const HOST: u16 = 1;
/// A 2/2 creature nothing ever touches: the rebuild witness.
pub const BYSTANDER: u16 = 2;
/// A 2/2 creature that taps: the unrelated event.
pub const TAPPER: u16 = 3;
/// An Aura: +2/+2 to its host unless the host's controller is the monarch.
pub const UNLESS: u16 = 20;
/// An Aura: +2/+2 to its host while the host's controller is the monarch.
pub const WHILE: u16 = 21;
/// A 1/1 with "+2/+2 to this" while untapped.
pub const SENTRY: u16 = 30;
/// A 1/1 with "+2/+2 to this" while attacking.
pub const RAIDER: u16 = 31;
/// A 1/1 whose other face (face 1) has the sentry's static.
pub const TURNCOAT: u16 = 32;
/// A 1/1 that gets +1/+1 for each creature its controller controls: a
/// counted part, so `chars` walks the battlefield for it (CR 604.3, 613.4c).
pub const CROWD: u16 = 33;
/// A 1/1 with "+2/+2 to this" while its controller has 5 or more life: a
/// condition the layer walk decides (CR 119.1).
pub const LIFER: u16 = 34;
/// A 1/1 with "+2/+2 to this" during its controller's turn (CR 102.1).
pub const TURNER: u16 = 35;
/// A 1/1 with "+2/+2 to this" while its controller gained 3 or more life this
/// turn (CR 500.1).
pub const HISTORIAN: u16 = 36;
/// A 1/1 with "creatures that attacked this turn get +2/+2": a scope that reads
/// the per-object this-turn history flags (CR 508.6).
pub const VETERAN: u16 = 37;
/// The same for creatures that were dealt damage this turn (CR 120.3).
pub const MEDIC: u16 = 38;
/// A 1/1 with "creatures get +1/+1 for each creature you control": a counted
/// size whose members are the whole board (CR 604.3, 613.4c).
pub const LEGION: u16 = 39;
/// A 1/1 with "creatures get +2/+2 while you control three or more creatures":
/// a condition that reads the board (CR 611.3a).
pub const BANNER: u16 = 41;
/// The copy effect's routine (part 0: sublayer 1a).
pub const COPY: u16 = 105;
/// A creature card whose size is the number of creatures its controller
/// controls, in every zone (CR 604.3).
pub const SWARM: u16 = 42;
/// A 1/1 with "+2/+2 to this" while a creature card is exiled with it.
pub const KEEPER: u16 = 43;
/// A 1/1 that, while a creature card is exiled with it, has that card's base size (a
/// linked part, CR 607.2a, 613.4b).
pub const LINKER: u16 = 44;
/// A 1/1 with "+2/+2 to this" while a card type is in its controller's graveyard.
pub const DELIRIOUS: u16 = 45;
/// A 1/1 with "+2/+2 to this" unless its controller has a card in hand
/// (CR 402.1): the negated hand gate.
pub const EMPTY_HANDED: u16 = 46;
/// A 1/1 with "creatures get +1/+1 for each card in your hand" (CR 604.3).
pub const HOARDER: u16 = 47;
/// The same for each creature card in your graveyard.
pub const MOURNER: u16 = 48;
/// A 1/1 with "+2/+2 to this" while its controller has a card in hand and no card type in their
/// graveyard, or an opponent has 22 or more life: a tree of conditions (CR 611.3a).
pub const PLANNER: u16 = 49;
/// The same while some player controls three or more creatures and it is not its controller's turn.
pub const RIVAL: u16 = 50;
/// A 1/1 with "+2/+2 to this" under a condition code nothing classifies.
pub const ODD: u16 = 40;

/// A dynamic condition code no `dyn_code` bit names.
pub const UNKNOWN_COND: u8 = 200;

pub const fn one(routine: u16) -> [Static; 1] {
    [Static {
        routine,
        parts: 1,
        zones: 0,
    }]
}
pub const S_UNLESS: [Static; 1] = one(20);
pub const S_WHILE: [Static; 1] = one(21);
pub const S_SENTRY: [Static; 1] = one(30);
pub const S_RAIDER: [Static; 1] = one(31);
pub const S_TURNCOAT: [Static; 1] = one(32);
pub const S_CROWD: [Static; 1] = one(33);
pub const S_LIFER: [Static; 1] = one(34);
pub const S_TURNER: [Static; 1] = one(35);
pub const S_HISTORIAN: [Static; 1] = one(36);
pub const S_VETERAN: [Static; 1] = one(37);
pub const S_HOARDER: [Static; 1] = one(47);
pub const S_MOURNER: [Static; 1] = one(48);
pub const S_MEDIC: [Static; 1] = one(38);
pub const S_ODD: [Static; 1] = one(40);
pub const S_LEGION: [Static; 1] = one(39);
pub const S_BANNER: [Static; 1] = one(41);
pub const S_SWARM: [Static; 1] = [Static {
    routine: 42,
    parts: 1,
    zones: ce::part::zone_bit::ALL,
}];
pub const S_KEEPER: [Static; 1] = one(43);
pub const S_LINKER: [Static; 1] = one(44);
pub const S_DELIRIOUS: [Static; 1] = one(45);
pub const S_EMPTY_HANDED: [Static; 1] = one(46);
pub const S_PLANNER: [Static; 1] = one(49);
pub const S_RIVAL: [Static; 1] = one(50);

/// A leaf with no filter.
const fn leaf(code: u8, arg: (u16, u8)) -> Leaf {
    Leaf {
        code,
        arg,
        filter: None,
    }
}
const PLANNED: [Leaf; 3] = [
    leaf(static_cond::HAND_AT_LEAST, (0, 1)),
    leaf(static_cond::YARD_TYPES_AT_LEAST, (0, 1 | static_cond::NOT)),
    leaf(static_cond::LIFE_AT_LEAST, (0, 22)),
];
const RIVALLED: [Leaf; 2] = [
    leaf(static_cond::CONTROLS_AT_LEAST, (CREATURE, 3)),
    leaf(static_cond::DURING_YOUR_TURN, (0, 0)),
];

/// Passes an object with history flag `kind` set this turn.
pub fn flagged(kind: u8) -> ProgFilter {
    let mut f = ProgFilter::ANY;
    f.atoms[0] = Atom {
        kind,
        cmp: cmp::EQ,
        value: 1,
        clauses: 0,
    };
    f.atoms_n = 1;
    f.with_reads()
}

/// The cards, counting how often `ce` asked for the bystander's statics.
pub struct Prog {
    pub asked: Cell<u32>,
    /// How often a condition's argument was asked.
    pub args: Cell<u32>,
    pub attacked: ProgFilter,
    pub hurt: ProgFilter,
    /// The trees of [`PLANNER`] and [`RIVAL`].
    pub trees: [Tree; 2],
}

impl Default for Prog {
    fn default() -> Self {
        Self {
            asked: Cell::new(0),
            args: Cell::new(0),
            attacked: flagged(atom::ATTACKED_THIS_TURN),
            hurt: flagged(atom::WAS_DEALT_DAMAGE_THIS_TURN),
            trees: [
                &[
                    Node::Any(2),
                    Node::All(2),
                    Node::Leaf(0),
                    Node::Leaf(1),
                    Node::SomePlayer(Group::Opponents),
                    Node::Leaf(2),
                ][..],
                &[
                    Node::All(2),
                    Node::SomePlayer(Group::Everyone),
                    Node::Leaf(0),
                    Node::Not,
                    Node::Leaf(1),
                ][..],
            ]
            .map(|n| Tree::new(n).expect("a tree")),
        }
    }
}

impl Program for Prog {
    fn face(&self, card: u16, _face: u8) -> Face {
        match card {
            UNLESS | WHILE => Face {
                types: ENCHANTMENT,
                attach: attach::AURA,
                name: u32::from(card),
                ..Face::default()
            },
            _ => {
                let small = card >= SENTRY;
                Face {
                    types: CREATURE,
                    power: if small { 1 } else { 2 },
                    toughness: if small { 1 } else { 2 },
                    name: u32::from(card),
                    ..Face::default()
                }
            }
        }
    }
    fn statics(&self, card: u16, face: u8) -> &[Static] {
        if card == BYSTANDER {
            self.asked.set(self.asked.get() + 1);
        }
        match (card, face) {
            (UNLESS, _) => &S_UNLESS,
            (WHILE, _) => &S_WHILE,
            (SENTRY, _) => &S_SENTRY,
            (RAIDER, _) => &S_RAIDER,
            (TURNCOAT, 1) => &S_TURNCOAT,
            (CROWD, _) => &S_CROWD,
            (LIFER, _) => &S_LIFER,
            (TURNER, _) => &S_TURNER,
            (HISTORIAN, _) => &S_HISTORIAN,
            (VETERAN, _) => &S_VETERAN,
            (MEDIC, _) => &S_MEDIC,
            (ODD, _) => &S_ODD,
            (KEEPER, _) => &S_KEEPER,
            (LINKER, _) => &S_LINKER,
            (DELIRIOUS, _) => &S_DELIRIOUS,
            (EMPTY_HANDED, _) => &S_EMPTY_HANDED,
            (PLANNER, _) => &S_PLANNER,
            (RIVAL, _) => &S_RIVAL,
            (LEGION, _) => &S_LEGION,
            (BANNER, _) => &S_BANNER,
            (SWARM, _) => &S_SWARM,
            (HOARDER, _) => &S_HOARDER,
            (MOURNER, _) => &S_MOURNER,
            _ => &[],
        }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        let filter = match routine {
            20 | 21 => Filter::ATTACHED,
            30..=36 | 40 | 42..=46 | 49 | 50 => Filter::SELF,
            37..=39 | 41 | 47 | 48 => Filter {
                types_any: CREATURE,
                ..Filter::default()
            },
            _ => return None,
        };
        let pump = Part {
            ext: 0,
            layer: layer::L7C,
            op: Op::ModPt,
            arg: 0,
            p: 2,
            t: 2,
            from_regs: false,
            cda: false,
            filter,
        };
        let counted = Part {
            op: Op::ModPtCount,
            arg: u64::from(CREATURE) | (1 << 16),
            p: 1,
            t: 1,
            ..pump
        };
        (i == 0).then_some(match routine {
            33 | 39 => counted,
            47 => Part {
                arg: COUNT_HAND,
                ..counted
            },
            48 => Part {
                arg: counted.arg | COUNT_YARD,
                ..counted
            },
            44 => Part {
                layer: layer::L7B,
                op: Op::SetPt,
                arg: link_code::arg(link_code::SET_PT, 1),
                ..pump
            },
            42 => Part {
                layer: layer::L7A,
                op: Op::SetPtCount,
                cda: true,
                ..counted
            },
            // Sublayer 1a: the slot becomes a copy of the card its record names.
            COPY => Part {
                layer: layer::L1A,
                op: Op::Copy,
                p: 0,
                t: 0,
                filter: Filter::SELF,
                ..pump
            },
            _ => pump,
        })
    }
    fn has_part_filters(&self) -> bool {
        true
    }
    fn part_filter(&self, routine: u16, part: u8) -> Option<&ProgFilter> {
        match (routine, part) {
            (37, 0) => Some(&self.attacked),
            (38, 0) => Some(&self.hurt),
            _ => None,
        }
    }
    fn has_static_conds(&self) -> bool {
        true
    }
    fn has_dynamic_static_conds(&self) -> bool {
        true
    }
    fn static_cond(&self, card: u16, face: u8, _i: u8) -> u8 {
        match (card, face) {
            (UNLESS, _) => static_cond::HOST_CONTROLLER_NOT_MONARCH,
            (WHILE, _) => static_cond::HOST_CONTROLLER_MONARCH,
            (SENTRY, _) | (TURNCOAT, 1) => static_cond::SOURCE_UNTAPPED,
            (RAIDER, _) => static_cond::SOURCE_ATTACKING,
            (LIFER, _) => static_cond::LIFE_AT_LEAST,
            (TURNER, _) => static_cond::DURING_YOUR_TURN,
            (HISTORIAN, _) => static_cond::TURN_HISTORY,
            (BANNER, _) => static_cond::CONTROLS_AT_LEAST,
            (KEEPER | LINKER, _) => static_cond::LINKED_CREATURE_CARD,
            (DELIRIOUS, _) => static_cond::YARD_TYPES_AT_LEAST,
            (EMPTY_HANDED, _) => static_cond::HAND_AT_LEAST,
            (PLANNER | RIVAL, _) => static_cond::COMPOUND,
            (ODD, _) => UNKNOWN_COND,
            _ => static_cond::NONE,
        }
    }
    fn static_cond_tree(&self, card: u16, _face: u8, _i: u8) -> Option<Compound<'_>> {
        let (tree, leaves) = match card {
            PLANNER => (&self.trees[0], &PLANNED[..]),
            RIVAL => (&self.trees[1], &RIVALLED[..]),
            _ => return None,
        };
        Some(Compound { tree, leaves })
    }
    fn static_cond_arg(&self, card: u16, _face: u8, _i: u8) -> (u16, u8) {
        self.args.set(self.args.get() + 1);
        match card {
            LIFER => (0, 5),
            BANNER => (CREATURE, 3),
            KEEPER | LINKER => (0, 1),
            DELIRIOUS => (0, 1),
            EMPTY_HANDED => (0, 1 | static_cond::NOT),
            HISTORIAN => (tally::LIFE_GAINED as u16, 3),
            _ => (0, 0),
        }
    }
}
