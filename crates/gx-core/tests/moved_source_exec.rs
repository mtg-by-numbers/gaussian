//! End-to-end execution of `ObjSet::Moved` and `ObjSet::MovedWhere` as
//! `Effect::Move` and `Library::Put` sources (CR 110.2a, 111.8, 400.6, 400.7,
//! 406.1, 608.2c, 614.1d).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::types::{ARTIFACT, CREATURE, SORCERY};
use gx_compile::routine::{Compiled, compile};
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{arg_of, operand::OBJECT_BASE};
use gx_ir::effect::{Body, Destination, Effect, Players, Target as IrTarget, TargetKind};
use gx_ir::filter::{
    CardType, Filter as IrFilter, ObjRef as IrObjRef, ObjSet, PlayerRef, PlayerSet, Zone,
};
use gx_ir::library::{Chosen, Dest, Library};
use gx_ir::value::Value;
use gx_log::log::FullRing;
use gx_prog::spell::{Spell, Target, Timing};
use gx_state::event::{Event, facet};
use gx_state::journal::Full;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Program, zone_bit};

type St = n4::Store;
type Dv = n4::Derived;
type RunCtx<'a, 'b> = Ctx<'a, 'b, Full, FullRing, St, StoreRng>;

const ROUTINE: u16 = 7;
const VERDICT: u16 = 1;
const BEAR: u16 = 2;
const IDOL: u16 = 3;
const ONE_BF: [Target; 1] = [Target::plain(zone_bit::BATTLEFIELD, CREATURE, false)];
const DECK: [u16; 20] = [VERDICT; 20];

struct Book {
    c: Compiled,
    targets: &'static [Target],
}

impl Book {
    fn spell(&self) -> Spell<'_> {
        Spell {
            cost: [0; 8],
            targets: self.targets,
            timing: Timing::Instant,
            ops: &self.c.ops,
            consts: &self.c.words,
            regs: self.c.regs,
            routine: ROUTINE,
            ..Spell::EMPTY
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let mut f = Face::default();
        match card {
            VERDICT => f.types = SORCERY,
            BEAR => (f.types, f.power, f.toughness) = (CREATURE, 2, 2),
            IDOL => f.types = ARTIFACT,
            _ => {}
        }
        f
    }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        (card == VERDICT).then(|| self.spell())
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == ROUTINE).then(|| self.spell())
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
    log: FullRing,
}

impl World {
    fn new(effects: Vec<Effect>, targeted: bool) -> Self {
        let (ir_targets, targets): (Vec<IrTarget>, &'static [Target]) = if targeted {
            (
                vec![IrTarget {
                    kind: TargetKind::Object(Zone::Battlefield),
                    filter: IrFilter::Type(CardType::Creature),
                    players: Players::All,
                }],
                &ONE_BF,
            )
        } else {
            (Vec::new(), &[])
        };
        let body = Body {
            targets: ir_targets,
            effects,
            ..Default::default()
        };
        let book = Book {
            c: compile(&body, &Subtypes::default()).expect("body compiles"),
            targets,
        };
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book,
            log: FullRing::default(),
        };
        w.g.set_rng(&Xoshiro256::from_seed(5));
        let decks: [&[u16]; 4] = [&DECK; 4];
        let setup = Setup {
            decks: &decks,
            life: 20,
            format: 0,
        };
        w.with(|cx| game::start(cx, &setup).unwrap());
        w
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut RunCtx<'_, '_>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        f(&mut Ctx::new(
            &mut *self.g,
            &mut *self.d,
            &mut self.log,
            &mut env,
        ))
    }

    fn adv(&mut self, pick: Option<(&Decision, u16)>) -> Outcome {
        let (mut src, book, x) = (StoreRng, &self.book, &mut *self.x);
        let mut env = Env::new(&mut src, book, x);
        let (g, d, log) = (&mut *self.g, &mut *self.d, &mut self.log);
        match pick {
            None => step::<Full, _, _, _>(g, d, log, &mut env),
            Some((dec, i)) => apply::<Full, _, _, _>(g, d, log, &mut env, dec.tag, i),
        }
        .unwrap()
    }

    fn put_bf(&mut self, card: u16, seat: u8, token: bool) -> ObjRef {
        let slot = (0..self.g.slots.len())
            .find(|&i| zone::bit(&self.g.free, i))
            .unwrap();
        let dest = pack_dest(zone::battlefield(4), Pos::Bottom);
        let o = self.with(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(b, slot as u32, dest, Cause::Create)
                .with_b(u32::from(card) | u32::from(seat) << 24);
            cx.emit_with(&ev, &[]).unwrap()
        });
        let s = &mut self.g.slots[usize::from(o.slot)];
        s.set_owner(seat);
        s.set_controller(seat);
        if token {
            s.status |= status::TOKEN;
        }
        gx_state::event::EmitDerived::regions(&mut *self.d)
            .set_dirty_slot(usize::from(o.slot), facet::CONTROLLER);
        o
    }

    fn zone(&self, o: ObjRef) -> u8 {
        self.g.slots[usize::from(o.slot)].zone
    }

    fn until_cast(&mut self) -> Decision {
        let mut o = self.adv(None);
        for _ in 0..2000 {
            let Outcome::Decision(d) = o else {
                panic!("{o:?}")
            };
            if d.kind == DecisionKind::Priority && d.count > 1 {
                return d;
            }
            o = self.adv(Some((&d, 0)));
        }
        panic!("no cast offered");
    }

    fn finish(&mut self, d: &Decision, target: Option<ObjRef>) {
        let mut o = self.adv(Some((d, 1)));
        if let Some(tgt) = target {
            let Outcome::Decision(t) = o else {
                panic!("{o:?}")
            };
            let want = OBJECT_BASE + u32::from(tgt.slot);
            let i = (0..t.count)
                .find(|&k| {
                    let f = t.frame;
                    arg_of(self.with(|cx| {
                        let fr = cx.frame(f).unwrap();
                        gx_core::legal::nth(cx, fr, t.kind, u32::from(k)).unwrap()
                    })) == want
                })
                .expect("target candidate");
            o = self.adv(Some((&t, i)));
        }
        for _ in 0..40 {
            let Outcome::Decision(p) = o else {
                panic!("{o:?}")
            };
            if p.kind == DecisionKind::Priority && self.g.zones[zone::stack(4) as usize].len == 0 {
                return;
            }
            o = self.adv(Some((&p, 0)));
        }
        panic!("spell did not resolve");
    }

    fn cast(&mut self, target: Option<ObjRef>) -> u8 {
        let d = self.until_cast();
        self.finish(&d, target);
        d.seat
    }
}

fn put_bf(from: ObjSet, tapped: bool, controller: PlayerRef) -> Effect {
    Effect::Library(Box::new(Library::Put {
        from: Chosen::Set(from),
        to: Dest::Battlefield,
        tapped,
        controller,
    }))
}

fn in_exile(k: u8) -> ObjSet {
    ObjSet::MovedWhere(k, Box::new(IrFilter::Zone(Zone::Exile)))
}

fn bf_set(filter: IrFilter) -> ObjSet {
    ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter,
    }
}

fn exile_target() -> Effect {
    Effect::Move(ObjSet::One(IrObjRef::Target(0)), Destination::Exile)
}

/// CR 400.7, 406.1, 608.2c: exiling a target creature then returning
/// `MovedWhere(0, Zone(Exile))` returns it as a new object, untapped, under you.
#[test]
fn exile_and_return_moved_where_to_battlefield_is_new_object() {
    let mut w = World::new(
        vec![exile_target(), put_bf(in_exile(0), false, PlayerRef::You)],
        true,
    );
    let bear = w.put_bf(BEAR, 0, false);
    let caster = w.cast(Some(bear));
    let sl = w.g.slots[usize::from(bear.slot)];
    assert_eq!(
        (sl.zone, sl.controller(), sl.status & status::TAPPED),
        (zone::battlefield(4), caster, 0)
    );
    assert_ne!(sl.incarnation, bear.incarnation);
}

/// CR 110.2a, 614.1d, 400.7: returning an exiled opponent's creature tapped
/// under `OwnerOf(Target(0))` puts it back tapped under its owner's control.
#[test]
fn exile_and_return_tapped_under_owner() {
    let mut w = World::new(
        vec![
            exile_target(),
            put_bf(in_exile(0), true, PlayerRef::OwnerOf(IrObjRef::Target(0))),
        ],
        true,
    );
    let (b0, b1) = (w.put_bf(BEAR, 0, false), w.put_bf(BEAR, 1, false));
    let d = w.until_cast();
    let (opp, bear) = if d.seat == 0 { (1, b1) } else { (0, b0) };
    w.finish(&d, Some(bear));
    let sl = w.g.slots[usize::from(bear.slot)];
    assert_eq!((sl.zone, sl.controller()), (zone::battlefield(4), opp));
    assert_ne!(sl.status & status::TAPPED, 0);
    assert_ne!(sl.incarnation, bear.incarnation);
}

/// CR 400.7, 406.1, 608.2c: an object that leaves exile before effect 2 is
/// skipped by `MovedWhere(0, Zone(Exile))`.
#[test]
fn intervening_move_out_of_exile_is_skipped_by_live_zone_check() {
    let mut w = World::new(
        vec![
            Effect::Move(bf_set(IrFilter::Permanent), Destination::Exile),
            Effect::Move(
                ObjSet::MovedWhere(0, Box::new(IrFilter::Type(CardType::Artifact))),
                Destination::Graveyard,
            ),
            put_bf(in_exile(0), false, PlayerRef::You),
        ],
        false,
    );
    let (bear, idol) = (w.put_bf(BEAR, 0, false), w.put_bf(IDOL, 0, false));
    w.cast(None);
    assert_eq!(w.zone(bear), zone::battlefield(4));
    assert_eq!(w.zone(idol), zone::graveyard(0));
}

/// CR 111.8, 704.5d, 400.6: returning exiled creatures drops stranded tokens.
#[test]
fn exile_all_and_return_drops_stranded_token() {
    let mut w = World::new(
        vec![
            Effect::Move(
                bf_set(IrFilter::Type(CardType::Creature)),
                Destination::Exile,
            ),
            put_bf(in_exile(0), false, PlayerRef::You),
        ],
        false,
    );
    let (card_bear, tok_bear) = (w.put_bf(BEAR, 0, false), w.put_bf(BEAR, 0, true));
    w.cast(None);
    assert_eq!(w.zone(card_bear), zone::battlefield(4));
    assert!(zone::bit(&w.g.free, usize::from(tok_bear.slot)));
}

/// CR 400.7, 608.2c: `Effect::Move` over `MovedWhere` and bare `Moved` moves
/// the exiled card to its owner's hand or graveyard.
#[test]
fn exile_then_move_moved_sources_to_hand_and_graveyard() {
    for (source, dest, expect) in [
        (in_exile(0), Destination::Hand, zone::hand(1)),
        (ObjSet::Moved(0), Destination::Graveyard, zone::graveyard(1)),
    ] {
        let mut w = World::new(vec![exile_target(), Effect::Move(source, dest)], true);
        let bear = w.put_bf(BEAR, 1, false);
        w.cast(Some(bear));
        assert_eq!(w.zone(bear), expect);
    }
}

/// CR 608.2c, 400.7j: chained this-way moves (exile -> hand -> draw count)
/// move both creatures to their owner's hand and draw 2 cards.
#[test]
fn chained_exile_to_hand_then_draw_count() {
    let mut w = World::new(
        vec![
            Effect::Move(
                bf_set(IrFilter::Type(CardType::Creature)),
                Destination::Exile,
            ),
            Effect::Move(in_exile(0), Destination::Hand),
            Effect::Draw(
                PlayerSet::One(PlayerRef::You),
                Value::Count(Box::new(ObjSet::Moved(1))),
            ),
        ],
        false,
    );
    let d = w.until_cast();
    let (caster, opp) = (d.seat, (d.seat + 1) % 4);
    let (b1, b2) = (w.put_bf(BEAR, opp, false), w.put_bf(BEAR, opp, false));
    let hand_before = w.g.zones[zone::hand(usize::from(caster)) as usize].len;
    w.finish(&d, None);
    let opp_hand = zone::hand(usize::from(opp));
    assert_eq!((w.zone(b1), w.zone(b2)), (opp_hand, opp_hand));
    assert_eq!(
        w.g.zones[zone::hand(usize::from(caster)) as usize].len,
        hand_before - 1 + 2
    );
}
