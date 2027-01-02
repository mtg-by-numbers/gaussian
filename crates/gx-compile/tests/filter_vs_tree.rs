//! Compiled filters equal a direct tree interpreter over random IR trees (#29).
//!
//! Generates 3,000 random `gx_ir::filter::Filter` trees (depth at most 3,
//! branching 2 to 3) over the supported variants, compiles each with
//! `gx_compile::filter::compile`, and checks `gx_prog::filter::test` against
//! a direct recursive `eval` on 64 random objects per compiled filter.

gx_alloc::install!();

use gx_compile::filter::{Site, Subtypes, compile, type_bit, zone_code};
use gx_ir::filter::{CardType, Colour, Filter, Prop, Relation, Supertype, Zone};
use gx_ir::value::{Cmp, Value};
use gx_prog::filter::{self as pf, Candidate, FilterCx, sig, status};

const SEED: u64 = 0x29_5eed_cafe_babe;
const TREES: usize = 3_000;
const OBJS_PER_TREE: usize = 64;
const MIN_COMPILED: usize = 1_500;
const YOU: u8 = 1;

const CARD_TYPES: &[CardType] = &[
    CardType::Artifact,
    CardType::Battle,
    CardType::Creature,
    CardType::Enchantment,
    CardType::Instant,
    CardType::Land,
    CardType::Planeswalker,
    CardType::Sorcery,
];

const SUPERTYPES: &[Supertype] = &[
    Supertype::Basic,
    Supertype::Legendary,
    Supertype::Ongoing,
    Supertype::Snow,
    Supertype::World,
];

const COLOURS: &[Colour] = &[Colour::W, Colour::U, Colour::B, Colour::R, Colour::G];

const ZONES: &[Zone] = &[
    Zone::Library,
    Zone::Hand,
    Zone::Battlefield,
    Zone::Graveyard,
    Zone::Stack,
    Zone::Exile,
    Zone::Command,
];

const CMPS: &[Cmp] = &[Cmp::Eq, Cmp::Ne, Cmp::Lt, Cmp::Le, Cmp::Gt, Cmp::Ge];

const PROPS: &[Prop] = &[Prop::Power, Prop::Toughness, Prop::ManaValue];

struct Rng(u64);

impl Rng {
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn usize(&mut self, n: usize) -> usize {
        (self.next_u64() as usize) % n
    }

    fn bool(&mut self) -> bool {
        (self.next_u64() & 1) != 0
    }
}

#[derive(Clone, Copy, Debug)]
struct Obj {
    types: u16,
    colours: u8,
    supertypes: u8,
    zone: Zone,
    controller: u8,
    owner: u8,
    tapped: bool,
    power: i16,
    toughness: i16,
    mana_value: u8,
}

impl Obj {
    fn random(rng: &mut Rng) -> Self {
        let mut types = 0u16;
        let type_count = rng.usize(4);
        for _ in 0..type_count {
            let t = CARD_TYPES[rng.usize(CARD_TYPES.len())];
            types |= 1u16 << type_bit(t);
        }
        let colours = if rng.usize(5) == 0 {
            0
        } else {
            (rng.next_u64() & 0x1f) as u8
        };
        let mut supertypes = 0u8;
        if rng.bool() {
            let s = SUPERTYPES[rng.usize(SUPERTYPES.len())];
            supertypes |= 1u8 << (s as u8);
        }
        Self {
            types,
            colours,
            supertypes,
            zone: ZONES[rng.usize(ZONES.len())],
            controller: rng.usize(4) as u8,
            owner: rng.usize(4) as u8,
            tapped: rng.bool(),
            power: (rng.usize(13) as i16) - 2,
            toughness: (rng.usize(13) as i16) - 2,
            mana_value: rng.usize(10) as u8,
        }
    }

    fn candidate(&self, obj: u32) -> Candidate {
        let mut sig_bits = 0u128;
        sig_bits |= u128::from(self.types) << sig::TYPES;
        sig_bits |= u128::from(self.supertypes) << sig::SUPER;
        let col = u128::from(self.colours)
            | if self.colours == 0 { 1 << 5 } else { 0 }
            | if self.colours.count_ones() > 1 {
                1 << 6
            } else {
                0
            };
        sig_bits |= col << sig::COLOURS;
        sig_bits |= (1u128 << (self.controller as u32)) << sig::CTL;
        sig_bits |= (1u128 << (self.owner as u32)) << sig::OWNER;
        sig_bits |= (1u128 << zone_code(self.zone)) << sig::ZONE;
        if self.tapped {
            sig_bits |= 1u128 << (sig::STATUS + status::TAPPED);
        }
        Candidate {
            sig: sig_bits,
            power: self.power,
            toughness: self.toughness,
            mana_value: self.mana_value,
            obj,
            ..Candidate::default()
        }
    }
}

fn eval_cmp(lhs: i32, cmp: Cmp, rhs: i32) -> bool {
    match cmp {
        Cmp::Eq => lhs == rhs,
        Cmp::Ne => lhs != rhs,
        Cmp::Lt => lhs < rhs,
        Cmp::Le => lhs <= rhs,
        Cmp::Gt => lhs > rhs,
        Cmp::Ge => lhs >= rhs,
    }
}

fn eval(f: &Filter, o: &Obj, you: u8) -> bool {
    match f {
        Filter::Any => true,
        Filter::AllOf(v) => v.iter().all(|x| eval(x, o, you)),
        Filter::AnyOf(v) => v.iter().any(|x| eval(x, o, you)),
        Filter::Not(x) => !eval(x, o, you),
        Filter::Type(t) => (o.types & (1u16 << type_bit(*t))) != 0,
        Filter::Supertype(s) => (o.supertypes & (1u8 << (*s as u8))) != 0,
        Filter::Colour(c) => (o.colours & (1u8 << (*c as u8))) != 0,
        Filter::Colourless => o.colours == 0,
        Filter::Multicoloured => o.colours.count_ones() > 1,
        Filter::Controller(Relation::You) => o.controller == you,
        Filter::Controller(Relation::Opponent) => o.controller != you,
        Filter::Owner(Relation::You) => o.owner == you,
        Filter::Owner(Relation::Opponent) => o.owner != you,
        Filter::Zone(z) => o.zone == *z,
        Filter::Tapped => o.tapped,
        Filter::Compare(prop, cmp, Value::Fixed(n)) => {
            let lhs = match prop {
                Prop::Power => i32::from(o.power),
                Prop::Toughness => i32::from(o.toughness),
                Prop::ManaValue => i32::from(o.mana_value),
                Prop::ColorCount => o.colours.count_ones() as i32,
                Prop::StationPower => i32::from(o.power),
            };
            eval_cmp(lhs, *cmp, *n)
        }
        other => panic!("unsupported filter variant in tree eval: {other:?}"),
    }
}

fn gen_leaf(rng: &mut Rng) -> Filter {
    match rng.usize(11) {
        0 => Filter::Any,
        1 => Filter::Type(CARD_TYPES[rng.usize(CARD_TYPES.len())]),
        2 => Filter::Supertype(SUPERTYPES[rng.usize(SUPERTYPES.len())]),
        3 => Filter::Colour(COLOURS[rng.usize(COLOURS.len())]),
        4 => Filter::Colourless,
        5 => Filter::Multicoloured,
        6 => Filter::Controller(if rng.bool() {
            Relation::You
        } else {
            Relation::Opponent
        }),
        7 => Filter::Owner(if rng.bool() {
            Relation::You
        } else {
            Relation::Opponent
        }),
        8 => Filter::Zone(ZONES[rng.usize(ZONES.len())]),
        9 => Filter::Tapped,
        _ => {
            let prop = PROPS[rng.usize(PROPS.len())];
            let cmp = CMPS[rng.usize(CMPS.len())];
            let val = (rng.usize(11) as i32) - 1;
            Filter::Compare(prop, cmp, Value::Fixed(val))
        }
    }
}

fn gen_tree(rng: &mut Rng, depth: u8) -> Filter {
    if depth == 0 || rng.usize(5) == 0 {
        return gen_leaf(rng);
    }
    match rng.usize(5) {
        0 | 1 => {
            let n = 2 + rng.usize(2);
            let kids = (0..n).map(|_| gen_tree(rng, depth - 1)).collect();
            Filter::AllOf(kids)
        }
        2 | 3 => {
            let n = 2 + rng.usize(2);
            let kids = (0..n).map(|_| gen_tree(rng, depth - 1)).collect();
            Filter::AnyOf(kids)
        }
        _ => Filter::Not(Box::new(gen_tree(rng, depth - 1))),
    }
}

#[test]
fn compiled_filters_match_tree_interpreter() {
    let mut rng = Rng(SEED);
    let st = Subtypes::default();
    let cx = FilterCx {
        controller: YOU,
        source: 1,
        attached: 0,
        source_card: 0,
        ..FilterCx::default()
    };
    let mut compiled_count = 0usize;
    let mut skipped_count = 0usize;

    for tree_idx in 0..TREES {
        let depth = (rng.usize(3) + 1) as u8;
        let tree = gen_tree(&mut rng, depth);
        let Ok(compiled) = compile(&tree, Site::Other, &st) else {
            skipped_count += 1;
            continue;
        };
        compiled_count += 1;
        for obj_idx in 0..OBJS_PER_TREE {
            let obj = Obj::random(&mut rng);
            let cand = obj.candidate(2 + obj_idx as u32);
            let got = pf::test(&compiled, &cand, &cx);
            let want = eval(&tree, &obj, YOU);
            assert_eq!(
                got, want,
                "seed={SEED:#x} tree_idx={tree_idx} obj_idx={obj_idx}\ntree={tree:?}\nobj={obj:?}\ncompiled={compiled:?}"
            );
        }
    }

    assert!(
        compiled_count >= MIN_COMPILED,
        "too few compiled trees: {compiled_count}/{TREES} (skipped {skipped_count}, need >= {MIN_COMPILED})"
    );
}
