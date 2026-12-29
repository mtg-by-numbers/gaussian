//! Test program and helpers for `layer4_dependency`.

use std::sync::RwLock;

use gx_compile::layout::types::{ARTIFACT, CREATURE, ENCHANTMENT, LAND};
use gx_prog::filter::{self as pf, ALL_CREATURE_TYPES, Atom, SUBTYPE_CELLS, Subtypes, atom, cmp};
use gx_state::event::emit::{RECORD_WORDS, record_to_words};
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::{Journal, NoJournal};
use gx_state::scratch::n4::Scratch;
use gx_state::store::ObjRef;
use gx_state::store::d06_layers::{CeRecord, ChEntry};
use gx_state::store::n4::{Derived as Dv, N, S, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, attach, layer};
use gx_view::chars;
use gx_view::derive::{self, Buffer, ViewId};

/// `ce_orders` offset of `SPECIAL` and the `TYPES_REACHED` bit (06 "Header bits").
pub const SPECIAL_AT: usize = 8;
pub const SP_TYPES_REACHED: u16 = 128;

/// Subtype ids (non-zero; Forest/Swamp/Plains/Island/Mountain are land subtypes,
/// Zombie/Goblin/Elf are creature subtypes, Clue/Treasure are artifact subtypes).
pub const SUB_FOREST: u16 = 1;
pub const SUB_SWAMP: u16 = 2;
pub const SUB_ZOMBIE: u16 = 3;
pub const SUB_GOBLIN: u16 = 4;
pub const SUB_CLUE: u16 = 5;
pub const SUB_TREASURE: u16 = 6;
pub const SUB_ELF: u16 = 7;
pub const SUB_PLAINS: u16 = 8;
pub const SUB_ISLAND: u16 = 9;
pub const SUB_MOUNTAIN: u16 = 10;

/// Card ids (named without card-type words).
pub const CARD_MEADOW: u16 = 1;
pub const CARD_HOUND: u16 = 2;
pub const CARD_RELIC: u16 = 3;
pub const CARD_GROVE: u16 = 4; // land with subtype Forest
pub const CARD_BOG_BEAST: u16 = 5; // land creature
pub const CARD_BOG_GROVE: u16 = 6; // land creature with subtype Forest
pub const CARD_QUAD_MOOR: u16 = 7; // land creature with 4 land subtypes
pub const CARD_SPINE: u16 = 10; // creatures are also artifacts
pub const CARD_FIELD: u16 = 11; // lands are also creatures
pub const CARD_FORGE_LOOM: u16 = 12; // creatures become artifacts
pub const CARD_FLESH_LOOM: u16 = 13; // artifacts become creatures
pub const CARD_MOSS_LOOM: u16 = 14; // Forests are also Swamps (program filter)
pub const CARD_ROOT_LOOM: u16 = 15; // lands are also Forests
pub const CARD_BEAST_LOOM: u16 = 16; // lands become creatures (strips Forest)
pub const CARD_GROVE_MARK: u16 = 17; // Forests are also artifacts (program filter)
pub const CARD_SELF_A: u16 = 18; // self-only layer-4 AddTypes
pub const CARD_SELF_B: u16 = 19; // self-only layer-4 AddTypes
pub const CARD_SHIMMER: u16 = 20; // artifacts are also enchantments
pub const CARD_CRYPT_BELL: u16 = 21; // unconditional AddSubtypes(ZOMBIE)
pub const CARD_CRYPT_CHARM: u16 = 22; // attached Aura AddSubtypes(ZOMBIE)
pub const CARD_CRYPT_MOOR: u16 = 23; // land with self-only AddSubtypes(ZOMBIE)
pub const CARD_SHIFT_BELL: u16 = 24; // unconditional AddSubtypes(ALL_CREATURE_TYPES)
pub const CARD_WARREN_BELL: u16 = 25; // unconditional SetCreatureSubtypes(GOBLIN)
pub const CARD_ROT_BELL: u16 = 26; // unconditional RemoveSubtypes(ZOMBIE)
pub const CARD_SCOUR_BELL: u16 = 27; // unconditional RemoveTypes(LAND)
pub const CARD_FIXED_BELL: u16 = 29; // 2-part static: L2 Control + L4 AddSubtypes(ZOMBIE)
pub const CARD_SET_SUB_BELL: u16 = 30; // unconditional SetSubtypes(GOBLIN)
pub const CARD_CLUE_FORGE: u16 = 31; // 2-part L4: lands gain ARTIFACT + SetSubtypes(CLUE)
pub const CARD_TREASURE_LOOM: u16 = 32; // L4: artifacts SetSubtypes(TREASURE)
pub const CARD_ELF_AWAKEN: u16 = 33; // 2-part L4: lands gain CREATURE + AddSubtypes(ELF)
pub const CARD_ELF_FORGE: u16 = 34; // L4: Elf creatures gain ARTIFACT
pub const CARD_SWAMP_SCOUR: u16 = 35; // L4: Swamps lose LAND (subtype-filtered RemoveTypes)
pub const CARD_ZOMBIE_MARK: u16 = 36; // L4: Zombies gain ENCHANTMENT
pub const CARD_CREATURE_CRYPT: u16 = 37; // L4: creatures gain ZOMBIE
pub const CARD_LAND_FORGE: u16 = 38; // L4: lands become ARTIFACT
pub const CARD_GOBLIN_HOUND: u16 = 39; // creature with subtype Goblin
pub const CARD_WIPE_FORGE: u16 = 40; // 2-part L4: all become LAND, then SetSubtypes(none)
pub const CARD_ARTIFACT_FIAT: u16 = 41; // L4: everything becomes ARTIFACT
pub const ROUTINE_CRYPT_SPELL: u16 = 28; // resolving spell record AddSubtypes(ZOMBIE)

/// Serialises the trial-count test against concurrent tests in this binary.
pub static TRIAL_LOCK: RwLock<()> = RwLock::new(());

const fn st(routine: u16) -> [Static; 1] {
    [Static {
        routine,
        parts: 1,
        zones: 0,
    }]
}

const S_SPINE: [Static; 1] = st(10);
const S_FIELD: [Static; 1] = st(11);
const S_FORGE: [Static; 1] = st(12);
const S_FLESH: [Static; 1] = st(13);
const S_MOSS: [Static; 1] = st(14);
const S_ROOT: [Static; 1] = st(15);
const S_BEAST: [Static; 1] = st(16);
const S_GROVE_MARK: [Static; 1] = st(17);
const S_SELF_A: [Static; 1] = st(18);
const S_SELF_B: [Static; 1] = st(19);
const S_SHIMMER: [Static; 1] = st(20);
const S_CRYPT_BELL: [Static; 1] = st(21);
const S_CRYPT_CHARM: [Static; 1] = st(22);
const S_CRYPT_MOOR: [Static; 1] = st(23);
const S_SHIFT_BELL: [Static; 1] = st(24);
const S_WARREN_BELL: [Static; 1] = st(25);
const S_ROT_BELL: [Static; 1] = st(26);
const S_SCOUR_BELL: [Static; 1] = st(27);
const S_FIXED_BELL: [Static; 1] = [Static {
    routine: 29,
    parts: 2,
    zones: 0,
}];
const S_SET_SUB_BELL: [Static; 1] = st(30);
const S_CLUE_FORGE: [Static; 1] = [Static {
    routine: 31,
    parts: 2,
    zones: 0,
}];
const S_TREASURE_LOOM: [Static; 1] = st(32);
const S_ELF_AWAKEN: [Static; 1] = [Static {
    routine: 33,
    parts: 2,
    zones: 0,
}];
const S_ELF_FORGE: [Static; 1] = st(34);
const S_SWAMP_SCOUR: [Static; 1] = st(35);
const S_ZOMBIE_MARK: [Static; 1] = st(36);
const S_CREATURE_CRYPT: [Static; 1] = st(37);
const S_LAND_FORGE: [Static; 1] = st(38);
const S_WIPE_FORGE: [Static; 1] = [Static {
    routine: 40,
    parts: 2,
    zones: 0,
}];
const S_ARTIFACT_FIAT: [Static; 1] = st(41);

const fn of_type(types_any: u16) -> Filter {
    Filter {
        self_only: false,
        types_any,
        ctl: Rel::Any,
        other: false,
        attached: false,
    }
}

const fn l4(op: Op, arg: u64, filter: Filter) -> Part {
    Part {
        ext: 0,
        layer: layer::L4,
        op,
        arg,
        p: 0,
        t: 0,
        from_regs: false,
        cda: false,
        filter,
    }
}

fn subtype_filter(id: u16) -> pf::Filter {
    let mut f = pf::Filter::ANY;
    f.atoms[0] = Atom {
        kind: atom::SUBTYPE,
        cmp: cmp::EQ,
        value: id as i16,
        clauses: 0xff,
    };
    f.atoms_n = 1;
    f.with_reads()
}

pub struct Prog {
    forest_filter: pf::Filter,
    elf_filter: pf::Filter,
    swamp_filter: pf::Filter,
    zombie_filter: pf::Filter,
}

impl Prog {
    pub fn new() -> Self {
        Self {
            forest_filter: subtype_filter(SUB_FOREST),
            elf_filter: subtype_filter(SUB_ELF),
            swamp_filter: subtype_filter(SUB_SWAMP),
            zombie_filter: subtype_filter(SUB_ZOMBIE),
        }
    }
}

impl Program for Prog {
    fn face(&self, card: u16, _face: u8) -> Face {
        let name = u32::from(card);
        match card {
            CARD_MEADOW | CARD_GROVE | CARD_CRYPT_MOOR => Face {
                types: LAND,
                name,
                ..Face::default()
            },
            CARD_HOUND | CARD_GOBLIN_HOUND => Face {
                types: CREATURE,
                power: 2,
                toughness: 2,
                name,
                ..Face::default()
            },
            CARD_RELIC => Face {
                types: ARTIFACT,
                name,
                ..Face::default()
            },
            CARD_BOG_BEAST | CARD_BOG_GROVE | CARD_QUAD_MOOR => Face {
                types: LAND | CREATURE,
                power: 2,
                toughness: 2,
                name,
                ..Face::default()
            },
            CARD_CRYPT_CHARM => Face {
                types: ENCHANTMENT,
                attach: attach::AURA,
                enchant: LAND,
                name,
                ..Face::default()
            },
            _ => Face {
                types: ENCHANTMENT,
                name,
                ..Face::default()
            },
        }
    }

    fn subtypes(&self, card: u16, _face: u8) -> Subtypes {
        match card {
            CARD_GROVE | CARD_BOG_GROVE => [SUB_FOREST, 0, 0, 0, 0, 0],
            CARD_GOBLIN_HOUND => [SUB_GOBLIN, 0, 0, 0, 0, 0],
            CARD_QUAD_MOOR => [SUB_PLAINS, SUB_ISLAND, SUB_SWAMP, SUB_MOUNTAIN, 0, 0],
            _ => [0; SUBTYPE_CELLS],
        }
    }

    fn subtype_types(&self, id: u16) -> u16 {
        match id {
            SUB_FOREST | SUB_SWAMP | SUB_PLAINS | SUB_ISLAND | SUB_MOUNTAIN => LAND,
            SUB_ZOMBIE | SUB_GOBLIN | SUB_ELF => CREATURE,
            SUB_CLUE | SUB_TREASURE => ARTIFACT,
            _ => 0,
        }
    }

    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        match card {
            CARD_SPINE => &S_SPINE,
            CARD_FIELD => &S_FIELD,
            CARD_FORGE_LOOM => &S_FORGE,
            CARD_FLESH_LOOM => &S_FLESH,
            CARD_MOSS_LOOM => &S_MOSS,
            CARD_ROOT_LOOM => &S_ROOT,
            CARD_BEAST_LOOM => &S_BEAST,
            CARD_GROVE_MARK => &S_GROVE_MARK,
            CARD_SELF_A => &S_SELF_A,
            CARD_SELF_B => &S_SELF_B,
            CARD_SHIMMER => &S_SHIMMER,
            CARD_CRYPT_BELL => &S_CRYPT_BELL,
            CARD_CRYPT_CHARM => &S_CRYPT_CHARM,
            CARD_CRYPT_MOOR => &S_CRYPT_MOOR,
            CARD_SHIFT_BELL => &S_SHIFT_BELL,
            CARD_WARREN_BELL => &S_WARREN_BELL,
            CARD_ROT_BELL => &S_ROT_BELL,
            CARD_SCOUR_BELL => &S_SCOUR_BELL,
            CARD_FIXED_BELL => &S_FIXED_BELL,
            CARD_SET_SUB_BELL => &S_SET_SUB_BELL,
            CARD_CLUE_FORGE => &S_CLUE_FORGE,
            CARD_TREASURE_LOOM => &S_TREASURE_LOOM,
            CARD_ELF_AWAKEN => &S_ELF_AWAKEN,
            CARD_ELF_FORGE => &S_ELF_FORGE,
            CARD_SWAMP_SCOUR => &S_SWAMP_SCOUR,
            CARD_ZOMBIE_MARK => &S_ZOMBIE_MARK,
            CARD_CREATURE_CRYPT => &S_CREATURE_CRYPT,
            CARD_LAND_FORGE => &S_LAND_FORGE,
            CARD_WIPE_FORGE => &S_WIPE_FORGE,
            CARD_ARTIFACT_FIAT => &S_ARTIFACT_FIAT,
            _ => &[],
        }
    }

    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        match routine {
            29 => {
                return Some(match i {
                    0 => Part {
                        ext: 0,
                        layer: layer::L2,
                        op: Op::Control,
                        arg: Part::EFFECT_CONTROLLER,
                        p: 0,
                        t: 0,
                        from_regs: false,
                        cda: false,
                        filter: of_type(LAND),
                    },
                    1 => l4(Op::AddSubtypes, u64::from(SUB_ZOMBIE), of_type(LAND)),
                    _ => return None,
                });
            }
            31 => {
                return Some(match i {
                    0 => l4(Op::AddTypes, u64::from(ARTIFACT), of_type(LAND)),
                    1 => l4(Op::SetSubtypes, u64::from(SUB_CLUE), of_type(LAND)),
                    _ => return None,
                });
            }
            40 => {
                return Some(match i {
                    0 => l4(Op::SetTypes, u64::from(LAND), Filter::default()),
                    1 => l4(Op::SetSubtypes, 0, Filter::default()),
                    _ => return None,
                });
            }
            33 => {
                return Some(match i {
                    0 => l4(Op::AddTypes, u64::from(CREATURE), of_type(LAND)),
                    1 => l4(Op::AddSubtypes, u64::from(SUB_ELF), of_type(LAND)),
                    _ => return None,
                });
            }
            _ => {}
        }
        if i != 0 {
            return None;
        }
        Some(match routine {
            10 => l4(Op::AddTypes, u64::from(ARTIFACT), of_type(CREATURE)),
            11 => l4(Op::AddTypes, u64::from(CREATURE), of_type(LAND)),
            12 => l4(Op::SetTypes, u64::from(ARTIFACT), of_type(CREATURE)),
            13 => l4(Op::SetTypes, u64::from(CREATURE), of_type(ARTIFACT)),
            14 => l4(Op::AddSubtypes, u64::from(SUB_SWAMP), Filter::default()),
            15 => l4(Op::AddSubtypes, u64::from(SUB_FOREST), of_type(LAND)),
            16 => l4(Op::SetTypes, u64::from(CREATURE), of_type(LAND)),
            17 => l4(Op::AddTypes, u64::from(ARTIFACT), Filter::default()),
            18 => l4(Op::AddTypes, u64::from(ARTIFACT), Filter::SELF),
            19 => l4(Op::AddTypes, u64::from(CREATURE), Filter::SELF),
            20 => l4(Op::AddTypes, u64::from(ENCHANTMENT), of_type(ARTIFACT)),
            21 => l4(Op::AddSubtypes, u64::from(SUB_ZOMBIE), Filter::default()),
            22 => l4(Op::AddSubtypes, u64::from(SUB_ZOMBIE), Filter::ATTACHED),
            23 => l4(Op::AddSubtypes, u64::from(SUB_ZOMBIE), Filter::SELF),
            24 => l4(Op::AddSubtypes, ALL_CREATURE_TYPES, Filter::default()),
            25 => l4(
                Op::SetCreatureSubtypes,
                u64::from(SUB_GOBLIN),
                Filter::default(),
            ),
            26 => l4(Op::RemoveSubtypes, u64::from(SUB_ZOMBIE), Filter::default()),
            27 => l4(Op::RemoveTypes, u64::from(LAND), Filter::default()),
            30 => l4(Op::SetSubtypes, u64::from(SUB_GOBLIN), Filter::default()),
            32 => l4(Op::SetSubtypes, u64::from(SUB_TREASURE), of_type(ARTIFACT)),
            34 => l4(Op::AddTypes, u64::from(ARTIFACT), of_type(CREATURE)),
            35 => l4(Op::RemoveTypes, u64::from(LAND), Filter::default()),
            36 => l4(Op::AddTypes, u64::from(ENCHANTMENT), Filter::default()),
            37 => l4(Op::AddSubtypes, u64::from(SUB_ZOMBIE), of_type(CREATURE)),
            38 => l4(Op::SetTypes, u64::from(ARTIFACT), of_type(LAND)),
            41 => l4(Op::SetTypes, u64::from(ARTIFACT), Filter::default()),
            ROUTINE_CRYPT_SPELL => l4(Op::AddSubtypes, u64::from(SUB_ZOMBIE), Filter::default()),
            _ => return None,
        })
    }

    fn has_part_filters(&self) -> bool {
        true
    }

    fn part_filter(&self, routine: u16, part: u8) -> Option<&pf::Filter> {
        if part != 0 {
            return None;
        }
        match routine {
            14 | 17 => Some(&self.forest_filter),
            34 => Some(&self.elf_filter),
            35 => Some(&self.swamp_filter),
            36 => Some(&self.zombie_filter),
            _ => None,
        }
    }
}

const TOP: [ViewId; 3] = [ViewId::TrigIndex, ViewId::ReplIndex, ViewId::SbaCand];

pub fn em<J: Journal>(g: &mut St, d: &mut Dv, ev: Event, p: &[u16]) -> ObjRef {
    match emit::<J, (), St>(g, d, &mut (), &ev, p) {
        Ok(o) => o,
        Err(e) => panic!("{ev:?}: {e:?}"),
    }
}

pub fn pull_all(g: &St, d: &mut Dv, prog: &Prog, w: &mut Scratch) {
    for v in TOP {
        derive::pull(g, d, prog, w, v).expect("pull");
    }
}

pub fn create(g: &mut St, d: &mut Dv, slot: u32, card: u16, seat: u8) -> u32 {
    let ev = Event::zone_move(
        0,
        slot,
        pack_dest(zone::battlefield(N), Pos::Bottom),
        Cause::Create,
    )
    .with_b(u32::from(card) | u32::from(seat) << 24);
    em::<NoJournal>(g, d, ev, &[]).to_u32()
}

pub fn attach_to(g: &mut St, d: &mut Dv, a: u32, b: u32) {
    let ev = Event::new(K::Attach, 0).with_a(a).with_b(b);
    em::<NoJournal>(g, d, ev, &[]);
}

pub fn add_record(g: &mut St, d: &mut Dv, src: u32, scope: u32, routine: u16, ctl: u8) {
    let mut rec = CeRecord {
        src,
        scope,
        routine,
        ..CeRecord::ZERO
    };
    rec.set_controller(ctl);
    let mut words = [0u16; RECORD_WORDS];
    assert!(record_to_words(&rec, &mut words));
    em::<NoJournal>(g, d, Event::new(K::CeAdd, 0), &words);
}

pub fn special(d: &Dv) -> u16 {
    u16::from_le_bytes([d.ce_orders[SPECIAL_AT], d.ce_orders[SPECIAL_AT + 1]])
}

pub fn entry(d: &Dv, si: usize) -> ChEntry {
    let mut e = chars::get(&d.view(), si).expect("entry");
    (e.r#gen, e.changed) = (0, 0);
    e
}

fn same(d: &Dv, full: &Dv) -> bool {
    (0..S).all(|s| {
        let z = ChEntry::ZERO;
        let (mut x, mut y) = (
            chars::get(&d.view(), s).unwrap_or(z),
            chars::get(&full.view(), s).unwrap_or(z),
        );
        (x.r#gen, x.changed, y.r#gen, y.changed) = (0, 0, 0, 0);
        x == y
    }) && d.ce_entries == full.ce_entries
        && d.ce_orders == full.ce_orders
        && d.sba_cand == full.sba_cand
}

pub fn rebuilt_same(g: &St, d: &Dv, prog: &Prog, w: &mut Scratch) -> bool {
    let mut full = Box::new(Dv::ZERO);
    pull_all(g, &mut full, prog, w);
    same(d, &full)
}
