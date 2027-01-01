//! CR 205.1a, 205.3d, 613.1d: when an animate continuous effect or static
//! ability lists a creature subtype change before a card-type change adding
//! `Creature`, `gx-compile` orders the layer-4 card-type part before the
//! layer-4 subtype part so `chars::subtype::apply` sees `Creature` on the
//! object and keeps the granted creature subtype.

gx_alloc::install!();

use gx_compile::effects::EffectPart;
use gx_compile::filter::{Site, Subtypes, compile as compile_filter};
use gx_compile::layout::types::{CREATURE, ENCHANTMENT, LAND};
use gx_compile::layout::{Row, compile};
use gx_compile::statics::{Op as COp, PartRow, Rel as CRel};
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::cda::{Cda, CdaChange, Mode, Types};
use gx_ir::change::Change;
use gx_ir::continuous::{Continuous, Duration};
use gx_ir::cost::Cost;
use gx_ir::effect::{Body, Effect, Recipient};
use gx_ir::filter::{CardType, Colour, Filter as IrFilter, ObjRef, ObjSet, Relation, Zone};
use gx_ir::keyword::Keyword;
use gx_ir::statics::{Scope as IrScope, StaticAbility};
use gx_prog::filter::{self as pf, FilterCx};
use gx_prog::subtype_kinds::ty as st_ty;
use gx_state::event::emit::{RECORD_WORDS, record_to_words};
use gx_state::event::{Event, EventKind, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::n4 as lay;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, layer};
use gx_view::chars;
use gx_view::derive::{self, Buffer, ViewId};

type St = lay::Store;
type Dv = lay::Derived;
const N: usize = lay::N;

const CARD_ANIMATE_LAND: u16 = 1;
const CARD_STATIC_ENCHANT: u16 = 2;
const CARD_PLAIN_LAND: u16 = 3;

const ROUTINE_ANIMATE: u16 = 100;
const ROUTINE_STATIC: u16 = 200;

fn cda_change(change: CdaChange) -> Change {
    Change::Cda(Box::new(Cda { change, cda: false }))
}

fn names(v: &[&str]) -> Types {
    Types::Listed(v.iter().map(|s| (*s).to_owned()).collect())
}

fn animate_land_ir() -> Card {
    Card {
        types: vec![CardType::Land],
        abilities: vec![Ability::Activated {
            cost: Cost::default(),
            body: Body {
                effects: vec![Effect::Continuous(Continuous {
                    duration: Duration::EndOfTurn,
                    changes: vec![
                        cda_change(CdaChange::Colors {
                            mode: Mode::Set,
                            colours: vec![Colour::R],
                        }),
                        // Subtype listed BEFORE AddTypes(Creature), matching
                        // oracle-grammar lowering order for animate clauses.
                        cda_change(CdaChange::CreatureTypes {
                            mode: Mode::Add,
                            set: names(&["Warrior"]),
                        }),
                        cda_change(CdaChange::AddTypes(vec![CardType::Creature])),
                        cda_change(CdaChange::SetBasePt(2, 1)),
                        Change::GrantKeyword(Keyword::FirstStrike),
                    ],
                    on: Recipient::Objects(ObjSet::One(ObjRef::Source)),
                })],
                ..Default::default()
            },
            limits: Default::default(),
        }],
        ..Card::default()
    }
}

fn static_enchant_ir() -> Card {
    Card {
        types: vec![CardType::Enchantment],
        abilities: vec![Ability::Static(StaticAbility {
            scope: IrScope::Objects(ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                filter: IrFilter::AllOf(vec![
                    IrFilter::Type(CardType::Land),
                    IrFilter::Controller(Relation::You),
                ]),
            }),
            changes: vec![
                // Subtype listed BEFORE AddTypes(Creature).
                cda_change(CdaChange::CreatureTypes {
                    mode: Mode::Add,
                    set: names(&["Scout"]),
                }),
                cda_change(CdaChange::AddTypes(vec![CardType::Creature])),
                cda_change(CdaChange::SetBasePt(1, 1)),
            ],
            cond: None,
        })],
        ..Card::default()
    }
}

fn map_op(op: COp) -> (u8, Op, u64, i16, i16) {
    match op {
        COp::AddTypes(m) => (layer::L4, Op::AddTypes, u64::from(m), 0, 0),
        COp::SetTypes(m) => (layer::L4, Op::SetTypes, u64::from(m), 0, 0),
        COp::AddSubtypes(a) => (layer::L4, Op::AddSubtypes, a, 0, 0),
        COp::SetCreatureTypes(a) => (layer::L4, Op::SetCreatureSubtypes, a, 0, 0),
        COp::ClearLandTypes => (layer::L4, Op::ClearLandSubtypes, 0, 0, 0),
        COp::SetColors(m) => (layer::L5, Op::SetColors, u64::from(m), 0, 0),
        COp::AddKeywords(k) => (layer::L6, Op::AddKeywords, k, 0, 0),
        COp::SetPt { p, t } => (layer::L7B, Op::SetPt, 0, p, t),
        other => panic!("unexpected op in test: {other:?}"),
    }
}

fn effect_part(ep: EffectPart) -> Part {
    let (l, op, arg, p, t) = map_op(ep.op);
    Part {
        ext: 0,
        layer: l,
        op,
        arg,
        p,
        t,
        from_regs: ep.from_regs,
        cda: false,
        filter: Filter::SELF,
    }
}

fn static_part(pr: &PartRow) -> Part {
    let (l, op, arg, p, t) = map_op(pr.op);
    let s = pr.scope;
    Part {
        ext: pr.ext,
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

struct Prog {
    animate_parts: Vec<Part>,
    static_parts: Vec<Part>,
    static_desc: [Static; 1],
    warrior_id: u16,
    scout_id: u16,
}

impl Prog {
    fn build(st: &Subtypes) -> Self {
        let land_row: Row = compile(&animate_land_ir(), st).expect("animate land compiles");
        let ench_row: Row = compile(&static_enchant_ir(), st).expect("static enchant compiles");
        let animate_parts: Vec<Part> = land_row.effects.abilities[0][0]
            .iter()
            .cloned()
            .map(effect_part)
            .collect();
        let static_parts: Vec<Part> = ench_row.statics[0].parts.iter().map(static_part).collect();
        let static_desc = [Static {
            routine: ROUTINE_STATIC,
            parts: static_parts.len() as u8,
            zones: 0,
        }];
        let warrior_id = st.id("Warrior").expect("Warrior registered");
        let scout_id = st.id("Scout").expect("Scout registered");
        Self {
            animate_parts,
            static_parts,
            static_desc,
            warrior_id,
            scout_id,
        }
    }
}

impl Program for Prog {
    fn face(&self, card: u16, _face: u8) -> Face {
        Face {
            types: match card {
                CARD_ANIMATE_LAND | CARD_PLAIN_LAND => LAND,
                CARD_STATIC_ENCHANT => ENCHANTMENT,
                _ => 0,
            },
            name: u32::from(card),
            ..Face::default()
        }
    }

    fn subtype_types(&self, id: u16) -> u16 {
        if id == self.warrior_id || id == self.scout_id {
            st_ty::CREATURE | st_ty::KINDRED
        } else {
            0
        }
    }

    fn statics(&self, card: u16, face: u8) -> &[Static] {
        if face == 0 && card == CARD_STATIC_ENCHANT {
            &self.static_desc
        } else {
            &[]
        }
    }

    fn has_statics(&self) -> bool {
        true
    }

    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        match routine {
            ROUTINE_ANIMATE => self.animate_parts.get(usize::from(i)).copied(),
            ROUTINE_STATIC => self.static_parts.get(usize::from(i)).copied(),
            _ => None,
        }
    }
}

fn create_bf(g: &mut St, d: &mut Dv, slot: u32, card: u16, seat: u8) -> u32 {
    let ev = Event::zone_move(
        0,
        slot,
        pack_dest(zone::battlefield(N), Pos::Bottom),
        Cause::Create,
    )
    .with_b(u32::from(card) | (u32::from(seat) << 24));
    emit::<NoJournal, (), St>(g, d, &mut (), &ev, &[])
        .expect("create")
        .to_u32()
}

fn add_record(g: &mut St, d: &mut Dv, src: u32, scope: u32, routine: u16, ctl: u8) {
    let mut rec = CeRecord {
        src,
        scope,
        routine,
        ..CeRecord::ZERO
    };
    rec.set_controller(ctl);
    let mut words = [0u16; RECORD_WORDS];
    assert!(record_to_words(&rec, &mut words));
    emit::<NoJournal, (), St>(g, d, &mut (), &Event::new(EventKind::CeAdd, 0), &words)
        .expect("ce add");
}

#[test]
fn animated_land_keeps_creature_subtype_when_subtype_precedes_type() {
    let st = Subtypes::default();
    let prog = Prog::build(&st);
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);

    let land = create_bf(&mut g, &mut d, 0, CARD_ANIMATE_LAND, 0);
    add_record(&mut g, &mut d, land, land, ROUTINE_ANIMATE, 0);
    derive::pull(&*g, &mut *d, &prog, &mut *w, ViewId::Chars).expect("pull chars");

    let e = chars::get(&d.view(), 0).expect("land chars");
    let ty = chars::types(&e);
    assert_eq!(ty & (LAND | CREATURE), LAND | CREATURE);
    assert_eq!((e.power, e.toughness), (2, 1));
    let subs = chars::subtypes(&prog, &e);
    assert!(
        subs.contains(&prog.warrior_id),
        "animated land must retain Warrior subtype ({}), got {subs:?}",
        prog.warrior_id
    );

    let warrior_filter = compile_filter(
        &IrFilter::AllOf(vec![
            IrFilter::Type(CardType::Creature),
            IrFilter::Subtype("Warrior".into()),
        ]),
        Site::Other,
        &st,
    )
    .expect("filter compiles");
    let cand = chars::candidate(&prog, &e, land, &warrior_filter, Some(&g.slots[0]));
    assert!(
        pf::test(&warrior_filter, &cand, &FilterCx::default()),
        "Warrior creature count filter must match the animated land"
    );
}

#[test]
fn static_animation_keeps_creature_subtype_when_subtype_precedes_type() {
    let st = Subtypes::default();
    let prog = Prog::build(&st);
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);

    let _land = create_bf(&mut g, &mut d, 0, CARD_PLAIN_LAND, 0);
    let _ench = create_bf(&mut g, &mut d, 1, CARD_STATIC_ENCHANT, 0);
    derive::pull(&*g, &mut *d, &prog, &mut *w, ViewId::Chars).expect("pull chars");

    let e = chars::get(&d.view(), 0).expect("land chars");
    let ty = chars::types(&e);
    assert_eq!(ty & (LAND | CREATURE), LAND | CREATURE);
    assert_eq!((e.power, e.toughness), (1, 1));
    let subs = chars::subtypes(&prog, &e);
    assert!(
        subs.contains(&prog.scout_id),
        "statically animated land must retain Scout subtype ({}), got {subs:?}",
        prog.scout_id
    );
}
