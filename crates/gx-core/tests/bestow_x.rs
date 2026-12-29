//! End-to-end `BestowX` runtime test (CR 702.103a, 702.103b, 702.103f, 107.3a,
//! 107.3m): lowers an invented `Bestow {X}{G}{G}` creature card ("Moss Serpent")
//! through `gx-front`, compiles both faces via `gx-compile::layout::compile` and
//! `gx-compile::bestow::face`, casts it bestowed onto a 2/2 creature with
//! `X = 3`, verifies it enters with 3 `+1/+1` counters and grants `+3/+3`,
//! reach, and trample to the enchanted creature, then kills the enchanted
//! creature and verifies the Aura falls off as a 3/3 creature. Every engine call
//! runs armed with zero allocations.

gx_alloc::install!();

use gx_compile::bestow;
use gx_compile::filter::Subtypes as CompileSubtypes;
use gx_compile::layout::{self, Row, types};
use gx_compile::statics::{Op as COp, PartRow, Rel as CRel};
use gx_core::control::cast;
use gx_core::control::game::{self, Setup};
use gx_core::control::step::id;
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{arg_of, class, code, operand};
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_prog::enter::Entry;
use gx_prog::filter::Subtypes;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op as Instr;
use gx_prog::spell::{Ability, Spell, Target, Timing};
use gx_state::event::emit::cast_as;
use gx_state::event::{Event, EventKind as K, mana};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, layer, layout as lay};
use gx_view::chars::{self, kw};
use gx_view::derive::{Buffer, ViewId};
use gx_view::sba_cand::{counter, counters_in};

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

const FILL: u16 = 1;
const FOREST: u16 = 2;
const CUB: u16 = 3;
const SERPENT: u16 = 20;
const STATIC_ROUTINE: u16 = 0x0800;

const DECK: [u16; 30] = [FILL; 30];
const KG: [u32; 1] = [mana::word(mana::key(0, 4, mana::GENERIC), 1)];

fn compile_serpent() -> (Row, Row, u16) {
    let raw = r#"{
      "characteristics": {
        "card_types": ["Enchantment", "Creature"],
        "supertypes": [],
        "subtypes": ["Serpent"],
        "color_indicator": [],
        "mana_cost": ["X", {"Color": "Green"}],
        "power_toughness": [0, 0]
      },
      "abilities": [
        {
          "kind": "WithPresentation",
          "args": {
            "ability": {
              "kind": "Mechanic",
              "args": {
                "mechanic": "BestowX",
                "cost": {"parts": [{"Mana": ["X", {"Color": "Green"}, {"Color": "Green"}]}]},
                "amount": null,
                "filter": null
              }
            },
            "label": null,
            "reminder": true
          }
        },
        {"kind": "Keyword", "args": {"kind": "Reach"}},
        {"kind": "Keyword", "args": {"kind": "Trample"}},
        {
          "kind": "Replacement",
          "args": {
            "active": "SourceEntering",
            "event": {"Enter": {"objects": {"kind": "SameObject", "args": {"kind": "Source"}}}},
            "body": {
              "instructions": [{
                "kind": "Effect",
                "args": {
                  "result": 4294967295,
                  "operation": {
                    "kind": "ModifyEvent",
                    "args": {
                      "change": {
                        "AddCounters": {
                          "amount": {"kind": "CastX", "args": {"kind": "Source"}},
                          "kind": {"PowerToughness": [1, 1]}
                        }
                      }
                    }
                  }
                }
              }]
            }
          }
        },
        {
          "kind": "Static",
          "args": {
            "kind": "Ordinary",
            "affected": {"Objects": {"kind": "One", "args": {"kind": "AttachedTo", "args": {"kind": "Source"}}}},
            "changes": [
              {
                "kind": "Pump",
                "args": {
                  "power": {
                    "kind": "CountCounters",
                    "args": {
                      "information": "CurrentOrLastKnown",
                      "kind": {"PowerToughness": [1, 1]},
                      "recipients": {"kind": "Objects", "args": {"kind": "One", "args": {"kind": "Source"}}}
                    }
                  },
                  "toughness": {
                    "kind": "CountCounters",
                    "args": {
                      "information": "CurrentOrLastKnown",
                      "kind": {"PowerToughness": [1, 1]},
                      "recipients": {"kind": "Objects", "args": {"kind": "One", "args": {"kind": "Source"}}}
                    }
                  }
                }
              },
              {"kind": "GrantKeyword", "args": {"kind": "Reach"}},
              {"kind": "GrantKeyword", "args": {"kind": "Trample"}}
            ]
          }
        }
      ]
    }"#;
    let face_rec = FaceRec {
        oracle_id: "00000000-0000-4000-8000-000000000003".into(),
        name: "Moss Serpent".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: json::parse(raw.as_bytes()).expect("JSON parses"),
    };
    let card = lower::lower(&face_rec).expect("Moss Serpent lowers");
    let st = CompileSubtypes::default();
    let row0 = layout::compile(&card, &st).expect("face 0 compiles");
    let row1 = bestow::face(&row0, &st)
        .expect("face 1 compiles")
        .expect("has bestowed face");
    let aura_id = st.id("Aura").expect("Aura subtype id");
    (row0, row1, aura_id)
}

fn part_of(r: &PartRow) -> Part {
    let (l, op, arg, p, t) = match r.op {
        COp::ModPtCount(a) => (layer::L7C, Op::ModPtCount, a, 1, 1),
        COp::ModPtCountBy { arg, p, t } => {
            (layer::L7C, Op::ModPtCount, arg, p.into(), t.into())
        }
        COp::AddKeywords(k) => (layer::L6, Op::AddKeywords, k, 0, 0),
        other => panic!("unexpected static op {other:?}"),
    };
    let s = r.scope;
    Part {
        ext: r.ext,
        layer: l,
        op,
        arg,
        p,
        t,
        from_regs: false,
        cda: false,
        filter: Filter {
            self_only: s.self_only,
            types_any: s.types_any,
            ctl: match s.ctl {
                CRel::Any => Rel::Any,
                CRel::You => Rel::You,
                CRel::Opponent => Rel::Opponent,
            },
            other: s.other,
            attached: s.attached,
        },
    }
}

fn face_of(r: &Row, name: u32) -> Face {
    Face {
        types: r.types,
        supertypes: r.supertypes,
        colours: r.colours,
        keywords: r.keywords,
        power: r.power,
        toughness: r.toughness,
        name,
        mana_value: r.mana_value,
        attach: r.mech.attach,
        enchant: r.mech.enchant,
        no_cost: r.no_cost,
        ..Face::default()
    }
}

struct Book {
    ret: [Instr; 2],
    add_g: [Instr; 3],
    face0: Face,
    face1: Face,
    sub0: Subtypes,
    sub1: Subtypes,
    aura_id: u16,
    cost0: [u8; 8],
    x0: u8,
    cost1: [u8; 8],
    x1: u8,
    targets1: Vec<Target>,
    entry0: Entry,
    statics: Vec<Static>,
    parts: Vec<Part>,
}

impl Book {
    fn new() -> Self {
        let mut ret = [Instr::ZERO; 2];
        assemble("RET", &mut ret).unwrap();
        let mut add_g = [Instr::ZERO; 3];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add_g).unwrap();
        let (row0, row1, aura_id) = compile_serpent();
        let parts: Vec<Part> = row0.statics[0].parts.iter().map(part_of).collect();
        let statics = vec![Static {
            routine: STATIC_ROUTINE,
            parts: parts.len() as u8,
            zones: 0,
        }];
        Self {
            ret,
            add_g,
            face0: face_of(&row0, 20),
            face1: face_of(&row1, 21),
            sub0: row0.subtypes,
            sub1: row1.subtypes,
            aura_id,
            cost0: row0.cost,
            x0: row0.x,
            cost1: row1.cost,
            x1: row1.x,
            targets1: row1.targets,
            entry0: row0.enter.entry(),
            statics,
            parts,
        }
    }

    fn spell_of(&self, card: u16, face: u8) -> Option<Spell<'_>> {
        if card != SERPENT {
            return None;
        }
        match face {
            0 => Some(Spell {
                cost: self.cost0,
                x: self.x0,
                ops: &self.ret,
                regs: 1,
                routine: 200,
                timing: Timing::Sorcery,
                ..Spell::EMPTY
            }),
            1 => Some(Spell {
                cost: self.cost1,
                x: self.x1,
                targets: &self.targets1,
                ops: &self.ret,
                regs: 1,
                routine: 201,
                timing: Timing::Sorcery,
                ..Spell::EMPTY
            }),
            _ => None,
        }
    }

    fn forest_mana(&self) -> Ability<'_> {
        Ability {
            any_player: false,
            cost: [0; 8],
            tap: true,
            mana: true,
            effect: Spell {
                ops: &self.add_g,
                consts: &KG,
                regs: 1,
                routine: 300,
                timing: Timing::Instant,
                ..Spell::EMPTY
            },
            costs: &[],
            identity: 0,
            zone: 0,
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, face: u8) -> Face {
        match (card, face) {
            (FOREST, 0) => Face {
                types: types::LAND,
                name: 2,
                ..Face::default()
            },
            (CUB, 0) => Face {
                types: types::CREATURE,
                colours: 1 << 4,
                power: 2,
                toughness: 2,
                mana_value: 2,
                name: 3,
                ..Face::default()
            },
            (SERPENT, 0) => self.face0,
            (SERPENT, 1) => self.face1,
            _ => Face::default(),
        }
    }

    fn subtypes(&self, card: u16, face: u8) -> Subtypes {
        match (card, face) {
            (SERPENT, 0) => self.sub0,
            (SERPENT, 1) => self.sub1,
            _ => [0; gx_prog::filter::SUBTYPE_CELLS],
        }
    }

    fn attachment_subtypes(&self) -> [u16; 2] {
        [0, self.aura_id]
    }

    fn has_statics(&self) -> bool {
        true
    }

    fn statics(&self, card: u16, face: u8) -> &[Static] {
        if card == SERPENT && face == 0 {
            &self.statics
        } else {
            &[]
        }
    }

    fn part(&self, routine: u16, part: u8) -> Option<Part> {
        if routine == STATIC_ROUTINE {
            self.parts.get(usize::from(part)).copied()
        } else {
            None
        }
    }

    fn has_entries(&self) -> bool {
        true
    }

    fn entry(&self, card: u16, face: u8) -> Entry {
        if card == SERPENT && face == 0 {
            self.entry0
        } else {
            Entry::NONE
        }
    }

    fn layout(&self, card: u16) -> u8 {
        if card == SERPENT {
            lay::BESTOW
        } else {
            lay::NORMAL
        }
    }

    fn features(&self) -> Features {
        Features {
            faces: true,
            ..Features::NONE
        }
    }

    fn spell(&self, card: u16, face: u8) -> Option<Spell<'_>> {
        self.spell_of(card, face)
    }

    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        r.checked_sub(200)
            .and_then(|f| u8::try_from(f).ok())
            .and_then(|f| self.spell_of(SERPENT, f))
    }

    fn ability(&self, card: u16, face: u8, i: u8) -> Option<Ability<'_>> {
        matches!((card, face, i), (FOREST, 0, 0)).then(|| self.forest_mana())
    }

    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        (r == 300).then(|| self.forest_mana())
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
}

impl World {
    fn new(seed: u64) -> Self {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut d = Box::new(Dv::ZERO);
        let mut x = Box::new(Scratch::ZERO);
        let book = Book::new();
        let decks: [&[u16]; 4] = [&DECK, &DECK, &DECK, &DECK];
        {
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, &book, &mut *x);
            let mut log = ();
            let mut cx = Ctx::<J, (), St, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);
            game::start(
                &mut cx,
                &Setup {
                    decks: &decks,
                    life: 20,
                    format: 0,
                },
            )
            .unwrap();
        }
        Self { g, d, x, book }
    }

    fn put(&mut self, card: u16, owner: u8, z: u8) -> ObjRef {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = ();
        let mut cx = Ctx::<J, (), St, StoreRng>::new(&mut self.g, &mut self.d, &mut log, &mut env);
        let slot = (0..cx.g.slots.len())
            .find(|&i| zone::bit(&cx.g.free, i))
            .expect("free slot") as u16;
        let b = cx.batch().unwrap();
        let ev = Event::zone_move(b, u32::from(slot), pack_dest(z, Pos::Top), Cause::Create)
            .with_b(u32::from(card) | u32::from(owner) << 24);
        cx.emit_with(&ev, &[]).unwrap()
    }

    fn mark_damage(&mut self, obj: ObjRef, n: u32) {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = ();
        let mut cx = Ctx::<J, (), St, StoreRng>::new(&mut self.g, &mut self.d, &mut log, &mut env);
        let b = cx.batch().unwrap();
        let ev = Event::new(K::MarkDamage, b).with_a(obj.to_u32()).with_c(n);
        cx.emit_with(&ev, &[]).unwrap();
    }

    fn legal(&self, dec: &Decision) -> &[u32] {
        &self.x.legal[..usize::from(dec.count)]
    }

    fn drive_to(&mut self, mut stop: impl FnMut(&St, &Decision) -> bool) -> Decision {
        let mut o = step::<J, (), St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut (),
            &mut Env::new(&mut StoreRng, &self.book, &mut *self.x),
        )
        .unwrap();
        for _ in 0..2000 {
            let Outcome::Decision(dec) = o else {
                panic!("expected decision, got {o:?}");
            };
            if stop(&self.g, &dec) {
                return dec;
            }
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, &self.book, &mut *self.x);
            o = apply::<J, (), St, StoreRng>(
                &mut self.g,
                &mut self.d,
                &mut (),
                &mut env,
                dec.tag,
                0,
            )
            .unwrap();
        }
        panic!("did not reach stop condition");
    }

    fn take(&mut self, dec: Decision, action: u32) -> Decision {
        let idx = self
            .legal(&dec)
            .iter()
            .position(|&a| a == action)
            .expect("action must be legal") as u16;
        self.choose(dec, idx)
    }

    fn choose(&mut self, dec: Decision, idx: u16) -> Decision {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let Outcome::Decision(next) =
            apply::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, dec.tag, idx)
                .unwrap()
        else {
            panic!("expected decision");
        };
        next
    }

    fn resolve_stack(&mut self, mut dec: Decision) -> Decision {
        for _ in 0..64 {
            let stack_len = zone::segment(
                &self.g.order,
                &self.g.zones,
                &n4::ZONE_HEADER_IDX,
                zone::stack(4),
            )
            .len();
            if stack_len == 0 && dec.kind == DecisionKind::Priority {
                return dec;
            }
            dec = self.choose(dec, 0);
        }
        panic!("stack did not resolve");
    }

    fn chars_of(&mut self, slot: u16) -> gx_state::store::d06_layers::ChEntry {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        env.derive
            .pull(&*self.g, &mut *self.d, ViewId::Chars)
            .unwrap();
        chars::get(&self.d.view(), usize::from(slot)).expect("chars entry")
    }

    fn plus_one_counters(&self, slot: u16) -> u32 {
        counters_in(
            &self.g.counter_spill,
            &self.g.slots[usize::from(slot)],
            counter::PLUS_ONE,
        )
    }
}

/// CR 702.103a, 702.103b, 702.103f, 107.3a, 107.3m: casting a `Bestow {X}{G}{G}`
/// creature bestowed with `X = 3` pays `{3}{G}{G}`, enters attached with 3
/// `+1/+1` counters, grants `+3/+3`, reach, and trample to the enchanted
/// creature, and falls off as a 3/3 creature when the enchanted creature dies.
#[test]
fn bestow_x_enters_with_counters_pumps_host_and_falls_off_as_creature() {
    let mut w = World::new(73);
    let armed = gx_alloc::check::arm();
    let up = w.drive_to(|_, d| d.kind == DecisionKind::Priority);
    let seat = up.seat;
    let bf = zone::battlefield(4);

    // Put 5 Forests, a 2/2 host creature ("Forest Cub"), and "Moss Serpent" in hand.
    for _ in 0..5 {
        w.put(FOREST, seat, bf);
    }
    let host = w.put(CUB, seat, bf);
    let serpent = w.put(SERPENT, seat, zone::hand(usize::from(seat)));

    let main1 = w.drive_to(|g, d| {
        d.kind == DecisionKind::Priority && g.turn_plan.cursor == id::MAIN1 && d.seat == seat
    });

    // Cast face 1 (bestowed Aura) with Bestow {X}{G}{G}.
    let bestow_act = code(class::CAST, cast::operand(serpent.slot, 1, cast_as::NORMAL));
    assert!(
        w.legal(&main1).contains(&bestow_act),
        "bestow cast should be legal with 5 Forests and a creature to enchant"
    );

    // Step 1: announce X = 3 (with 5 Forests and {G}{G}, X ranges 0..=3).
    let choose_x = w.take(main1, bestow_act);
    assert_eq!(choose_x.kind, DecisionKind::Choose);
    assert_eq!(choose_x.count, 4, "5 Forests pay X in 0..=3 on top of GG");
    let x_idx = w
        .legal(&choose_x)
        .iter()
        .position(|&a| arg_of(a) == 3)
        .expect("X = 3 must be offered") as u16;
    let choose_target = w.choose(choose_x, x_idx);

    // Step 2: target the 2/2 host creature.
    let target_idx = w
        .legal(&choose_target)
        .iter()
        .position(|&a| operand::target(arg_of(a)) == operand::Ref::Object(host.slot))
        .expect("host creature must be a legal target") as u16;
    let mut dec = w.choose(choose_target, target_idx);
    while dec.kind != DecisionKind::Priority {
        dec = w.choose(dec, 0);
    }

    // On the stack: Aura enchantment (face 1), cast_x == 3, MV == 1 + 3 == 4.
    let sl = w.g.slots[usize::from(serpent.slot)];
    assert_eq!(sl.zone, zone::stack(4));
    assert_eq!(sl.face, 1);
    assert_eq!(sl.cast_x, 3);
    let stack_ch = w.chars_of(serpent.slot);
    assert_eq!(chars::types(&stack_ch) & types::CREATURE, 0);
    assert_ne!(chars::types(&stack_ch) & types::ENCHANTMENT, 0);
    assert_eq!(stack_ch.mana_value, 4);

    // Resolve the bestowed spell onto the battlefield attached to `host`.
    let after_resolve = w.resolve_stack(dec);
    let aura_slot = w.g.slots[usize::from(serpent.slot)];
    assert_eq!(aura_slot.zone, bf);
    assert_eq!(aura_slot.face, 1, "still a bestowed Aura");
    assert_eq!(aura_slot.attached, host.to_u32());
    assert_eq!(
        w.plus_one_counters(serpent.slot),
        3,
        "enters with X = 3 +1/+1 counters (CR 107.3m)"
    );
    let aura_ch = w.chars_of(serpent.slot);
    assert_eq!(
        chars::types(&aura_ch) & types::CREATURE,
        0,
        "bestowed Aura is not a creature"
    );
    assert_ne!(chars::types(&aura_ch) & types::ENCHANTMENT, 0);

    // Enchanted creature gets +3/+3, reach, and trample from the 3 counters on the Aura.
    let host_ch = w.chars_of(host.slot);
    assert_eq!((host_ch.power, host_ch.toughness), (5, 5));
    assert_ne!(chars::keywords(&host_ch) & kw::REACH, 0, "host has reach");
    assert_ne!(
        chars::keywords(&host_ch) & kw::TRAMPLE,
        0,
        "host has trample"
    );

    // Kill the enchanted creature with lethal damage (5) and pass priority so SBAs run.
    w.mark_damage(host, 5);
    let _after_sba = w.choose(after_resolve, 0);
    assert_eq!(
        w.g.slots[usize::from(host.slot)].zone,
        zone::graveyard(usize::from(seat)),
        "enchanted creature died to lethal damage"
    );

    // CR 702.103f: unattached bestowed Aura ceases to be bestowed and stays on
    // the battlefield as a 3/3 Enchantment Creature with 3 +1/+1 counters.
    let creature_slot = w.g.slots[usize::from(serpent.slot)];
    assert_eq!(creature_slot.zone, bf, "stays on the battlefield");
    assert_eq!(creature_slot.face, 0, "ceased to be bestowed");
    assert_eq!(creature_slot.attached, 0, "unattached");
    assert_eq!(
        w.plus_one_counters(serpent.slot),
        3,
        "keeps its 3 +1/+1 counters"
    );

    let creature_ch = w.chars_of(serpent.slot);
    assert_ne!(
        chars::types(&creature_ch) & types::CREATURE,
        0,
        "now a creature"
    );
    assert_ne!(
        chars::types(&creature_ch) & types::ENCHANTMENT,
        0,
        "still an enchantment"
    );
    assert_eq!(
        (creature_ch.power, creature_ch.toughness),
        (3, 3),
        "0/0 + 3 counters = 3/3"
    );
    assert_ne!(chars::keywords(&creature_ch) & kw::REACH, 0);
    assert_ne!(chars::keywords(&creature_ch) & kw::TRAMPLE, 0);

    assert_eq!(
        armed.disarm(),
        0,
        "zero allocations across the entire cast/resolve/SBA sequence"
    );
}
