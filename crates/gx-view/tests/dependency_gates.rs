//! The dependency gates of `ce`'s header lose no edge (CR 613.8, 613.8a, 613.7):
//! `chars` orders a layer by dependency only when `ce` sets one of five bits
//! (`CONTROL_REACHED`, `TYPES_REACHED`, `COLOUR_REACHED`, `ABILITY_REACHED`,
//! `PT_REACHED`); a pair `ce` misses silently keeps timestamp order. Seeded
//! random boards are derived from a zeroed `derived` three ways: as `ce` sets
//! the bits, with all five forced open (every layer through `dep::order`,
//! which tries every pair), and with one set bit cleared. The first two must
//! agree on every `ChEntry`; the third shows the order mattered for that gate.
//! A board with no dependency must give the same with the bits forced.

gx_alloc::install!();

use gx_compile::layout::types::{ARTIFACT, CREATURE, ENCHANTMENT, LAND};
use gx_prog::filter::{self as pf, Atom, Clause, atom, cmp, sig};
use gx_state::event::{Event, EventKind as K, SEAT_NONE, counter, emit};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::ChEntry;
use gx_state::store::n4::{Derived as Dv, N, S, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{
    Face, Filter, GrantedStatic, Op, Part, Program, Rel, Static, attach, layer, static_cond,
};
use gx_view::chars::{self, kw};
use gx_view::derive::{self, Buffer, ViewId};

/// `ce_orders` header `SPECIAL` offset (06 "Header bits").
const SPECIAL_AT: usize = 8;
const SP_CONTROL: u32 = 16;
const SP_TYPES: u32 = 128;
const SP_ABILITY: u32 = 1 << 16;
const SP_PT: u32 = 1 << 18;
const SP_COLOUR: u32 = 1 << 19;
const GATES: [(&str, u32); 5] = [
    ("control", SP_CONTROL),
    ("types", SP_TYPES),
    ("colour", SP_COLOUR),
    ("ability", SP_ABILITY),
    ("pt", SP_PT),
];
const ALL_GATES: u32 = SP_CONTROL | SP_TYPES | SP_ABILITY | SP_PT | SP_COLOUR;

const WHITE: u8 = 1;
const BLUE: u8 = 1 << 1;
const RED: u8 = 1 << 2;

/// Invented cards. Each gate has a writer and a reader of what the other's
/// scope tests; the rest are plain.
const C_PLAIN: u16 = 1; // red 2/2
const C_WHITE: u16 = 2; // white 2/2
const C_LAND: u16 = 3; // land
const C_AURA: u16 = 4; // L2: you control enchanted (reads its source's controller)
const C_THIEF: u16 = 5; // L2: enchantments go to seat 2
const C_SPINE: u16 = 6; // L4: creatures are also artifacts
const C_FIELD: u16 = 7; // L4: lands are also creatures
const C_TINT: u16 = 8; // L5: white creatures are also blue (reads colours)
const C_BLEACH: u16 = 9; // L5: creatures become white
const C_HUSH: u16 = 10; // L6: creatures you control lose all abilities
const C_GRANT: u16 = 11; // L6: other creatures gain flying
const C_BANNER: u16 = 12; // L7c: creatures with power 3 or more get +0/+1
const C_CHANT: u16 = 13; // L7c: creatures get +2/+0
const C_ANTHEM: u16 = 14; // L7c: creatures get +1/+1 (no reads)
const C_SHIELD: u16 = 15; // L6: other creatures with flying have indestructible (reads flying)
const C_GRANT_FLY: u16 = 16; // Aura L6: enchanted creature has "this creature has flying"
const C_GRANT_LOSE_FLY: u16 = 17; // Aura L6: grants itself "enchanted creature loses flying"
const C_GRANT_PUMP: u16 = 18; // Aura L6: enchanted creature has "this creature gets +2/+0" (L7c)
const C_GRANT_HUSH: u16 = 19; // Aura L6: enchanted creature has "other creatures lose all abilities"
const CARDS: u16 = 19;
const R_GRANTED_FLY: u16 = 100;
const R_GRANTED_LOSE_FLY: u16 = 101;
const R_GRANTED_PUMP: u16 = 102;
const R_GRANTED_HUSH: u16 = 103;

const fn one(routine: u16) -> [Static; 1] {
    [Static {
        routine,
        parts: 1,
        zones: 0,
    }]
}
const STATICS: [[Static; 1]; 16] = [
    one(C_AURA),
    one(C_THIEF),
    one(C_SPINE),
    one(C_FIELD),
    one(C_TINT),
    one(C_BLEACH),
    one(C_HUSH),
    one(C_GRANT),
    one(C_BANNER),
    one(C_CHANT),
    one(C_ANTHEM),
    one(C_SHIELD),
    one(C_GRANT_FLY),
    one(C_GRANT_LOSE_FLY),
    one(C_GRANT_PUMP),
    one(C_GRANT_HUSH),
];

const fn scope(types_any: u16, other: bool) -> Filter {
    Filter {
        self_only: false,
        types_any,
        ctl: Rel::Any,
        other,
        attached: false,
    }
}

const fn part(lay: u8, op: Op, arg: u64, p: i16, t: i16, filter: Filter) -> Part {
    Part {
        ext: 0,
        layer: lay,
        op,
        arg,
        p,
        t,
        from_regs: false,
        cda: false,
        filter,
    }
}

struct Prog {
    white: pf::Filter,
    flying: pf::Filter,
    power3: pf::Filter,
}

impl Prog {
    fn new() -> Self {
        let mut white = pf::Filter::ANY;
        let bits = u128::from(WHITE) << sig::COLOURS;
        white.clauses[0] = Clause {
            mask: bits,
            want: bits,
            patch: pf::patch::NONE,
        };
        white.n = 1;
        let mut flying = pf::Filter::ANY;
        let fbit = 1u128 << (sig::KEYWORDS + kw::FLYING.trailing_zeros());
        flying.clauses[0] = Clause {
            mask: fbit,
            want: fbit,
            patch: pf::patch::NONE,
        };
        flying.n = 1;
        let mut power3 = pf::Filter::ANY;
        power3.atoms[0] = Atom {
            kind: atom::POWER,
            cmp: cmp::GE,
            value: 3,
            clauses: 0xff,
        };
        power3.atoms_n = 1;
        Self {
            white: white.with_reads(),
            flying: flying.with_reads(),
            power3: power3.with_reads(),
        }
    }
}

impl Program for Prog {
    fn face(&self, card: u16, _face: u8) -> Face {
        let name = u32::from(card);
        match card {
            C_LAND => Face {
                types: LAND,
                name,
                ..Face::default()
            },
            C_AURA | C_GRANT_FLY | C_GRANT_LOSE_FLY | C_GRANT_PUMP | C_GRANT_HUSH => Face {
                types: ENCHANTMENT,
                attach: attach::AURA,
                enchant: CREATURE,
                name,
                ..Face::default()
            },
            _ => Face {
                types: CREATURE,
                power: 2,
                toughness: 2,
                colours: if card == C_WHITE { WHITE } else { RED },
                name,
                ..Face::default()
            },
        }
    }

    fn statics(&self, card: u16, face: u8) -> &[Static] {
        match card {
            C_AURA..=C_GRANT_HUSH if face == 0 => &STATICS[usize::from(card - C_AURA)],
            _ => &[],
        }
    }

    fn granted_static(&self, routine: u16) -> Option<GrantedStatic<'_>> {
        matches!(
            routine,
            R_GRANTED_FLY | R_GRANTED_LOSE_FLY | R_GRANTED_PUMP | R_GRANTED_HUSH
        )
        .then_some(GrantedStatic::new(1, static_cond::NONE))
    }

    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        if i != 0 {
            return None;
        }
        Some(match routine {
            C_AURA => part(
                layer::L2,
                Op::Control,
                Part::EFFECT_CONTROLLER,
                0,
                0,
                Filter::ATTACHED,
            ),
            C_THIEF => part(layer::L2, Op::Control, 2, 0, 0, scope(ENCHANTMENT, false)),
            C_SPINE => part(layer::L4, Op::AddTypes, u64::from(ARTIFACT), 0, 0, scope(CREATURE, false)),
            C_FIELD => part(layer::L4, Op::AddTypes, u64::from(CREATURE), 0, 0, scope(LAND, false)),
            C_TINT => part(layer::L5, Op::AddColors, u64::from(BLUE), 0, 0, scope(CREATURE, false)),
            C_BLEACH => part(layer::L5, Op::SetColors, u64::from(WHITE), 0, 0, scope(CREATURE, false)),
            C_HUSH => part(
                layer::L6,
                Op::RemoveAll,
                0,
                0,
                0,
                Filter {
                    ctl: Rel::You,
                    ..scope(CREATURE, false)
                },
            ),
            C_GRANT => part(layer::L6, Op::AddKeywords, kw::FLYING, 0, 0, scope(CREATURE, true)),
            C_BANNER => part(layer::L7C, Op::ModPt, 0, 0, 1, scope(CREATURE, false)),
            C_CHANT => part(layer::L7C, Op::ModPt, 0, 2, 0, scope(CREATURE, false)),
            C_ANTHEM => part(layer::L7C, Op::ModPt, 0, 1, 1, scope(CREATURE, false)),
            C_SHIELD => part(
                layer::L6,
                Op::AddKeywords,
                kw::INDESTRUCTIBLE,
                0,
                0,
                scope(CREATURE, true),
            ),
            C_GRANT_FLY => part(
                layer::L6,
                Op::GrantStatic,
                u64::from(R_GRANTED_FLY),
                0,
                0,
                Filter::ATTACHED,
            ),
            C_GRANT_LOSE_FLY => part(
                layer::L6,
                Op::GrantStatic,
                u64::from(R_GRANTED_LOSE_FLY),
                0,
                0,
                Filter::SELF,
            ),
            C_GRANT_PUMP => part(
                layer::L6,
                Op::GrantStatic,
                u64::from(R_GRANTED_PUMP),
                0,
                0,
                Filter::ATTACHED,
            ),
            C_GRANT_HUSH => part(
                layer::L6,
                Op::GrantStatic,
                u64::from(R_GRANTED_HUSH),
                0,
                0,
                Filter::ATTACHED,
            ),
            R_GRANTED_FLY => part(layer::L6, Op::AddKeywords, kw::FLYING, 0, 0, Filter::SELF),
            R_GRANTED_LOSE_FLY => {
                part(layer::L6, Op::RemoveKeywords, kw::FLYING, 0, 0, Filter::ATTACHED)
            }
            R_GRANTED_PUMP => part(layer::L7C, Op::ModPt, 0, 2, 0, Filter::SELF),
            R_GRANTED_HUSH => part(layer::L6, Op::RemoveAll, 0, 0, 0, scope(CREATURE, true)),
            _ => return None,
        })
    }

    fn has_part_filters(&self) -> bool {
        true
    }

    fn part_filter(&self, routine: u16, part: u8) -> Option<&pf::Filter> {
        match (routine, part) {
            (C_TINT, 0) => Some(&self.white),
            (C_SHIELD, 0) => Some(&self.flying),
            (C_BANNER, 0) => Some(&self.power3),
            _ => None,
        }
    }
}

fn special(d: &Dv) -> u32 {
    u32::from_le_bytes([
        d.ce_orders[SPECIAL_AT],
        d.ce_orders[SPECIAL_AT + 1],
        d.ce_orders[SPECIAL_AT + 2],
        d.ce_orders[SPECIAL_AT + 3],
    ])
}

fn set_special(d: &mut Dv, v: u32) {
    d.ce_orders[SPECIAL_AT..SPECIAL_AT + 4].copy_from_slice(&v.to_le_bytes());
}

fn em(g: &mut St, d: &mut Dv, ev: Event) {
    emit::<NoJournal, (), St>(g, d, &mut (), &ev, &[]).expect("emit");
}

/// A board: the cards on battlefield slots `0..n`, owners, aura hosts, and
/// optional flying counters placed after entry (CR 122.1b, 613.7c, 613.8a).
struct Board {
    cards: Vec<u16>,
    seats: Vec<u8>,
    host: Vec<Option<usize>>,
    /// Entering after the auras are attached (an attach re-stamps, CR 613.7e).
    late: Vec<bool>,
    /// Slots receiving a flying counter after every permanent entered.
    fly_counter: Vec<bool>,
}

impl Board {
    fn random(rng: &mut Xoshiro256, plain_only: bool) -> Self {
        let n = 4 + (rng.next_u64() % 9) as usize;
        let mut cards = Vec::new();
        let mut seats = Vec::new();
        for _ in 0..n {
            let pool = if plain_only { 3 } else { CARDS };
            let mut card = C_PLAIN + (rng.next_u64() % u64::from(pool)) as u16;
            if plain_only && card == C_LAND {
                card = C_ANTHEM;
            }
            cards.push(card);
            seats.push((rng.next_u64() % N as u64) as u8);
        }
        let is_aura = |c: u16| {
            matches!(
                c,
                C_AURA | C_GRANT_FLY | C_GRANT_LOSE_FLY | C_GRANT_PUMP | C_GRANT_HUSH
            )
        };
        let creatures: Vec<usize> = (0..n)
            .filter(|&i| !matches!(cards[i], C_LAND | C_THIEF) && !is_aura(cards[i]))
            .collect();
        let host = (0..n)
            .map(|i| {
                (is_aura(cards[i]) && !creatures.is_empty())
                    .then(|| creatures[(rng.next_u64() % creatures.len() as u64) as usize])
            })
            .collect();
        let late = (0..n)
            .map(|i| cards[i] == C_THIEF && rng.next_u64().is_multiple_of(2))
            .collect();
        let fly_counter = (0..n)
            .map(|i| !plain_only && creatures.contains(&i) && rng.next_u64().is_multiple_of(5))
            .collect();
        Self {
            cards,
            seats,
            host,
            late,
            fly_counter,
        }
    }

    fn build(&self, g: &mut St, d: &mut Dv) {
        *g = St::EMPTY;
        *d = Dv::ZERO;
        g.header.seat_fields[0] = N as u8;
        let to = pack_dest(zone::battlefield(N), Pos::Bottom);
        let mut objs = vec![0u32; self.cards.len()];
        let enter = |g: &mut St, d: &mut Dv, i: usize| -> u32 {
            let ev = Event::zone_move(0, i as u32, to, Cause::Create)
                .with_b(u32::from(self.cards[i]) | (u32::from(self.seats[i]) << 24));
            em(g, d, ev);
            u32::from(i as u16) | (u32::from(g.slots[i].incarnation) << 16)
        };
        for i in (0..self.cards.len()).filter(|&i| !self.late[i]) {
            objs[i] = enter(g, d, i);
        }
        for (i, h) in self.host.iter().enumerate() {
            if let Some(h) = h {
                em(g, d, Event::new(K::Attach, 0).with_a(objs[i]).with_b(objs[*h]));
            }
        }
        for i in (0..self.cards.len()).filter(|&i| self.late[i]) {
            objs[i] = enter(g, d, i);
        }
        let fly_id = counter::KEYWORD_FROM + kw::FLYING.trailing_zeros() as u8;
        for (i, &has) in self.fly_counter.iter().enumerate() {
            if has {
                let ev = Event::new(K::AddCounters, 0)
                    .with_seat(SEAT_NONE)
                    .with_a(objs[i])
                    .with_c(u32::from(fly_id) | (1 << 8));
                em(g, d, ev);
            }
        }
    }
}

/// How `ce`'s five bits are treated before `chars` reads them.
#[derive(Clone, Copy)]
enum Gates {
    AsSet,
    Open,
    Without(u32),
}

/// Every `ChEntry` after a derive from a zeroed `derived`, with the bits `ce`
/// set before they were changed.
fn derive_with(g: &St, d: &mut Dv, x: &mut Scratch, prog: &Prog, gates: Gates) -> (Vec<ChEntry>, u32) {
    *d = Dv::ZERO;
    derive::pull(g, d, prog, x, ViewId::Ce).expect("pull ce");
    let set = special(d);
    match gates {
        Gates::AsSet => {}
        Gates::Open => set_special(d, set | ALL_GATES),
        Gates::Without(bit) => set_special(d, set & !bit),
    }
    derive::pull(g, d, prog, x, ViewId::Chars).expect("pull chars");
    let out = (0..S)
        .map(|si| {
            let mut e = chars::get(&d.view(), si).unwrap_or(ChEntry::ZERO);
            (e.r#gen, e.changed) = (0, 0);
            e
        })
        .collect();
    (out, set & ALL_GATES)
}

fn first_diff(a: &[ChEntry], b: &[ChEntry]) -> Option<usize> {
    (0..S).find(|&i| a[i] != b[i])
}

#[test]
fn forced_gates_change_nothing_without_a_dependency() {
    let prog = Prog::new();
    let mut rng = Xoshiro256::from_seed(0x613_8c01);
    let (mut g, mut d, mut x) = (Box::new(St::EMPTY), Box::new(Dv::ZERO), Box::new(Scratch::ZERO));
    for trial in 0..60 {
        let b = Board::random(&mut rng, true);
        b.build(&mut g, &mut d);
        let (gated, set) = derive_with(&g, &mut d, &mut x, &prog, Gates::AsSet);
        assert_eq!(set, 0, "trial {trial}: a plain board sets a gate: {:?}", b.cards);
        let (open, _) = derive_with(&g, &mut d, &mut x, &prog, Gates::Open);
        assert_eq!(first_diff(&gated, &open), None, "trial {trial}: {:?}", b.cards);
    }
}

#[test]
fn gated_walk_equals_the_walk_that_tries_every_pair() {
    let prog = Prog::new();
    let mut rng = Xoshiro256::from_seed(0x613_8c02);
    let (mut g, mut d, mut x) = (Box::new(St::EMPTY), Box::new(Dv::ZERO), Box::new(Scratch::ZERO));
    let mut set_on = [0usize; 5];
    let mut mattered = [0usize; 5];
    for trial in 0..600 {
        let b = Board::random(&mut rng, false);
        b.build(&mut g, &mut d);
        let (gated, set) = derive_with(&g, &mut d, &mut x, &prog, Gates::AsSet);
        let (open, _) = derive_with(&g, &mut d, &mut x, &prog, Gates::Open);
        // A difference is a pair `ce` missed (CR 613.8a): keep the board.
        assert_eq!(
            first_diff(&gated, &open),
            None,
            "trial {trial}: slot differs; cards {:?} seats {:?} hosts {:?} bits {set:#x}",
            b.cards,
            b.seats,
            b.host
        );
        for (k, &(_, bit)) in GATES.iter().enumerate() {
            if set & bit == 0 {
                continue;
            }
            set_on[k] += 1;
            let (without, _) = derive_with(&g, &mut d, &mut x, &prog, Gates::Without(bit));
            if first_diff(&gated, &without).is_some() {
                mattered[k] += 1;
            }
        }
    }
    for (k, &(name, _)) in GATES.iter().enumerate() {
        assert!(set_on[k] > 0, "gate {name} never set: {set_on:?}");
        assert!(mattered[k] > 0, "order never mattered for {name}: set {set_on:?}, mattered {mattered:?}");
    }
}
