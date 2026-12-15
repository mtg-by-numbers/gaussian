//! Self-name filter (`Filter::SharesNameWith(ObjRef::Source)` -> `atom::SOURCE_NAME`,
//! CR 201.2a, 201.5, 603.4, 608.2h, 701.23): invented stand-in cards only (`Wisp Scout`, `Sky Lark`).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{self, Row, TriggerRow};
use gx_core::act;
use gx_core::control::game::{self, Setup};
use gx_core::control::step::id;
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{self, arg_of, class, class_of};
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::cost::ManaCost;
use gx_ir::effect::{Body, Destination, Effect};
use gx_ir::filter::{
    CardType, Filter as IrFilter, ObjRef as IrRef, ObjSet, PlayerRef, PlayerSet, Zone,
};
use gx_ir::flow::Cond as IrCond;
use gx_ir::library::{Chosen, Dest, Library};
use gx_ir::value::{Cmp, Value};
use gx_prog::filter::{self as pf, Atom, Candidate, Filter, FilterCx, atom, cmp};
use gx_prog::spell::{Cond, Spell, Trigger};
use gx_state::event::{EmitStore, Event};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::derive::PullCx;

type St = n4::Store;
type Dv = n4::Derived;
type GCx<'a, 'b> = Ctx<'a, 'b, NoJournal, (), St, StoreRng>;

const FILLER: u16 = 1;
const WISP: u16 = 2;
const LARK: u16 = 3;
const RT_WISP: u16 = 20;
const RT_LARK: u16 = 21;

fn etb(effects: Vec<Effect>) -> Card {
    let ev = TriggerEvent::ZoneChange {
        from: None,
        to: Zone::Battlefield,
        objects: IrFilter::SameObject(IrRef::Source),
    };
    Card {
        types: vec![CardType::Creature],
        cost: Some(ManaCost {
            generic: 1,
            ..ManaCost::default()
        }),
        pt: Some((1, 1)),
        abilities: vec![Ability::Triggered {
            event: ev,
            body: Body {
                effects,
                ..Default::default()
            },
        }],
        ..Card::default()
    }
}

struct Book {
    wisp: Row,
    lark: Row,
}

impl Book {
    fn new() -> Self {
        let st = Subtypes::default();
        let you = PlayerSet::One(PlayerRef::You);
        let another = ObjSet::Zone {
            zone: Zone::Battlefield,
            players: Some(you),
            filter: IrFilter::AllOf(vec![
                IrFilter::Type(CardType::Creature),
                IrFilter::SharesNameWith(IrRef::Source),
                IrFilter::Not(Box::new(IrFilter::SameObject(IrRef::Source))),
            ]),
        };
        let wisp = etb(vec![
            Effect::Intervening(IrCond::Compare(
                Value::Count(Box::new(another)),
                Cmp::Ge,
                Value::Fixed(1),
            )),
            Effect::Draw(you, Value::Fixed(1)),
        ]);
        let lark = etb(vec![Effect::May(vec![
            Effect::Library(Box::new(Library::Search {
                searcher: PlayerRef::You,
                owner: PlayerRef::You,
                filter: IrFilter::SharesNameWith(IrRef::Source),
                max: 3,
                exact: false,
                into: 0,
            })),
            Effect::Library(Box::new(Library::RevealFound(0))),
            Effect::Library(Box::new(Library::Put {
                from: Chosen::Selected(0),
                to: Dest::Zone(Destination::Hand),
                tapped: false,
                controller: PlayerRef::You,
            })),
            Effect::Library(Box::new(Library::Shuffle(you))),
        ])]);
        Self {
            wisp: layout::compile(&wisp, &st).expect("Wisp Scout compiles"),
            lark: layout::compile(&lark, &st).expect("Sky Lark compiles"),
        }
    }

    fn trig(r: &TriggerRow, routine: u16) -> Trigger<'_> {
        let effect = Spell {
            ops: &r.ops,
            consts: &r.words,
            targets: &r.targets,
            regs: r.regs,
            routine,
            ..Spell::EMPTY
        };
        Trigger {
            on: r.on,
            seat: r.seat,
            this: r.this,
            filter: r.filter,
            effect,
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let types = gx_compile::layout::types::CREATURE;
        Face {
            types,
            power: 1,
            toughness: 1,
            name: 100 + u32::from(card),
            ..Face::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn features(&self) -> Features {
        Features {
            triggers: true,
            ..Features::NONE
        }
    }
    fn trigger(&self, card: u16, _: u8, i: u8) -> Option<Trigger<'_>> {
        match (card, i) {
            (WISP, 0) => Some(Self::trig(&self.wisp.triggers[0], RT_WISP)),
            (LARK, 0) => Some(Self::trig(&self.lark.triggers[0], RT_LARK)),
            _ => None,
        }
    }
    fn trigger_by_routine(&self, rt: u16) -> Option<Trigger<'_>> {
        match rt {
            RT_WISP => Some(Self::trig(&self.wisp.triggers[0], RT_WISP)),
            RT_LARK => Some(Self::trig(&self.lark.triggers[0], RT_LARK)),
            _ => None,
        }
    }
    fn trigger_cond(&self, rt: u16) -> Cond {
        match rt {
            RT_WISP => self.wisp.triggers[0].cond,
            RT_LARK => self.lark.triggers[0].cond,
            _ => Cond::NONE,
        }
    }
}

struct World<'a> {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: &'a Book,
}

impl<'a> World<'a> {
    fn new(book: &'a Book) -> Self {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(42));
        let (mut d, mut x) = (Box::new(Dv::ZERO), Box::new(Scratch::ZERO));
        let deck = [FILLER; 20];
        let decks = [&deck[..]; 4];
        let (mut log, mut src) = ((), StoreRng);
        let mut env = Env::new(&mut src, book, &mut *x);
        let mut cx = GCx::new(&mut g, &mut d, &mut log, &mut env);
        game::start(
            &mut cx,
            &Setup {
                decks: &decks,
                life: 20,
                format: 0,
            },
        )
        .expect("start");
        let mut w = Self { g, d, x, book };
        w.drive(|w, d| d.kind == DecisionKind::Priority && w.g.turn_plan.cursor == id::MAIN1);
        w
    }

    fn step_one(&mut self, app: Option<(u32, u16)>) -> Decision {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, self.book, &mut *self.x);
        let out = match app {
            None => {
                step::<NoJournal, (), St, StoreRng>(&mut *self.g, &mut *self.d, &mut (), &mut env)
            }
            Some((t, i)) => apply::<NoJournal, (), St, StoreRng>(
                &mut *self.g,
                &mut *self.d,
                &mut (),
                &mut env,
                t,
                i,
            ),
        };
        let Ok(Outcome::Decision(d)) = out else {
            panic!("unexpected {out:?}")
        };
        d
    }

    fn list(&mut self, d: &Decision) -> Vec<u32> {
        let (mut src, mut log) = (StoreRng, ());
        let mut env = Env::new(&mut src, self.book, &mut *self.x);
        let mut cx = GCx::new(&mut self.g, &mut self.d, &mut log, &mut env);
        let f = cx.frame(d.frame).expect("frame");
        (0..u32::from(d.count))
            .map(|i| legal::nth(&mut cx, f, d.kind, i).unwrap())
            .collect()
    }

    fn drive(&mut self, mut stop: impl FnMut(&mut Self, &Decision) -> bool) -> Decision {
        let mut d = self.step_one(None);
        for _ in 0..20_000 {
            if stop(self, &d) {
                return d;
            }
            d = self.step_one(Some((d.tag, 0)));
        }
        panic!("drive limit")
    }

    fn place(&mut self, card: u16, z: u8, pos: Pos) -> ObjRef {
        let slot = self
            .g
            .regions()
            .slots
            .iter()
            .position(|s| s.zone == zone::NONE)
            .unwrap();
        let ev = Event::zone_move(0, slot as u32, pack_dest(z, pos), Cause::Create)
            .with_b(u32::from(card))
            .with_seat(0);
        let mut pcx = PullCx::new(self.book, &mut *self.x);
        act::act::<NoJournal, (), St>(
            &mut *self.g,
            &mut *self.d,
            &mut (),
            &mut pcx,
            &[ev],
            &[],
            &[],
        )
        .unwrap();
        ObjRef {
            slot: slot as u16,
            incarnation: self.g.regions().slots[slot].incarnation,
        }
    }

    fn destroy(&mut self, obj: ObjRef) {
        let ev = Event::zone_move(
            0,
            obj.to_u32(),
            pack_dest(zone::graveyard(0), Pos::Top),
            Cause::Destroy,
        );
        let mut pcx = PullCx::new(self.book, &mut *self.x);
        act::act::<NoJournal, (), St>(
            &mut *self.g,
            &mut *self.d,
            &mut (),
            &mut pcx,
            &[ev],
            &[],
            &[],
        )
        .unwrap();
    }

    fn cards(&mut self, z: u8) -> Vec<u16> {
        let r = self.g.regions();
        zone::segment(r.order, r.zones, r.index, z)
            .iter()
            .map(|&s| r.slots[usize::from(s)].card)
            .collect()
    }

    fn stack_len(&mut self) -> usize {
        let r = self.g.regions();
        zone::segment(r.order, r.zones, r.index, zone::stack(4)).len()
    }
}

#[test]
fn front_lowers_self_name_and_prog_evaluates_source_name_atom() {
    let same = gx_front::json::parse(br#"{"kind":"Name","args":"Wisp Scout"}"#).unwrap();
    let other = gx_front::json::parse(br#"{"kind":"Name","args":"Other Bird"}"#).unwrap();
    {
        let _g = gx_front::lower::meld::hold_name("Wisp Scout");
        assert_eq!(
            gx_front::lower::filter::filter(&same),
            Ok(IrFilter::SharesNameWith(IrRef::Source))
        );
        assert_eq!(
            gx_front::lower::filter::filter(&other),
            Ok(IrFilter::Named("Other Bird".into()))
        );
    }
    assert_eq!(
        gx_front::lower::filter::filter(&same),
        Ok(IrFilter::Named("Wisp Scout".into()))
    );

    let mk = |op| {
        let mut f = Filter::ANY;
        f.atoms[0] = Atom {
            kind: atom::SOURCE_NAME,
            cmp: op,
            value: 1,
            clauses: 0xff,
        };
        f.atoms_n = 1;
        f.with_reads()
    };
    let (eq, ne) = (mk(cmp::EQ), mk(cmp::NE));
    let cx = FilterCx {
        source_name: 11,
        ..FilterCx::default()
    };
    for (n, want) in [(11, true), (12, false), (0, false)] {
        let c = Candidate {
            name: n,
            ..Candidate::default()
        };
        assert_eq!(pf::test(&eq, &c, &cx), want);
        assert_eq!(pf::test(&ne, &c, &cx), !want);
    }
    assert!(!pf::test(
        &eq,
        &Candidate {
            name: 11,
            ..Candidate::default()
        },
        &FilterCx::default()
    ));
    assert!(eq.reads_source_name() && !Filter::ANY.reads_source_name());
    assert_ne!(
        eq.chars_reads & gx_prog::op::spec::chars_field::CHARS_NAME,
        0
    );
}

#[test]
fn wisp_scout_intervening_if_draws_only_with_another_copy_and_survives_lki() {
    let book = Book::new();
    let mut w = World::new(&book);
    let bf = zone::battlefield(4);
    let hand0 = w.cards(zone::hand(0)).len();

    w.place(WISP, bf, Pos::Top);
    w.drive(|w, d| d.kind == DecisionKind::Priority && w.stack_len() == 0);
    assert_eq!(w.cards(zone::hand(0)).len(), hand0, "alone: no draw");

    w.place(WISP, bf, Pos::Top);
    w.drive(|w, d| d.kind == DecisionKind::Priority && w.stack_len() == 1);
    w.drive(|w, d| d.kind == DecisionKind::Priority && w.stack_len() == 0);
    assert_eq!(
        w.cards(zone::hand(0)).len(),
        hand0 + 1,
        "with copy: draws 1"
    );

    let third = w.place(WISP, bf, Pos::Top);
    w.drive(|w, d| d.kind == DecisionKind::Priority && w.stack_len() == 1);
    w.destroy(third);
    w.drive(|w, d| d.kind == DecisionKind::Priority && w.stack_len() == 0);
    assert_eq!(
        w.cards(zone::hand(0)).len(),
        hand0 + 2,
        "departed source: LKI draws 1"
    );
}

#[test]
fn sky_lark_etb_search_finds_copies_and_leaves_other_cards() {
    let book = Book::new();
    let mut w = World::new(&book);
    w.place(LARK, zone::library(0), Pos::Bottom);
    w.place(LARK, zone::library(0), Pos::Bottom);
    let hand0 = w.cards(zone::hand(0)).len();

    w.place(LARK, zone::battlefield(4), Pos::Top);
    let mut d = w.drive(|_, d| d.kind == DecisionKind::Choose);
    let yes = w
        .list(&d)
        .iter()
        .position(|&a| class_of(a) == class::CHOOSE && arg_of(a) == 1)
        .unwrap();
    d = w.step_one(Some((d.tag, yes as u16)));

    let mut picked = 0;
    while let Some(i) = w
        .list(&d)
        .iter()
        .position(|&a| class_of(a) == class::CHOOSE)
    {
        let slot = arg_of(w.list(&d)[i]) as usize;
        assert_eq!(
            w.g.regions().slots[slot].card,
            LARK,
            "only self-named cards offered"
        );
        picked += 1;
        d = w.step_one(Some((d.tag, i as u16)));
    }
    assert_eq!(picked, 2);
    if d.kind == DecisionKind::Choose {
        let done = w
            .list(&d)
            .iter()
            .position(|&a| class_of(a) == class::DONE)
            .unwrap();
        let _ = w.step_one(Some((d.tag, done as u16)));
    }
    w.drive(|w, d| d.kind == DecisionKind::Priority && w.stack_len() == 0);

    let hand = w.cards(zone::hand(0));
    assert_eq!(hand.len(), hand0 + 2);
    assert_eq!(hand.iter().filter(|&&c| c == LARK).count(), 2);
    assert!(w.cards(zone::library(0)).iter().all(|&c| c == FILLER));
}
