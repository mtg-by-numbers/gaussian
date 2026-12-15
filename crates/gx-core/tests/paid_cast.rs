//! Spell additional-cost paid-object property & pre-move filter test
//! (`RECORD_PAID` + `spell_legs::MATCHES`, CR 400.7j, 601.2b, 601.2h, 608.2h).
//! Invented cards only; zero allocations armed on every step.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{Row, compile, types};
use gx_core::control::cast;
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{class, code, operand};
use gx_ir::ability::Ability;
use gx_ir::arith::Expr;
use gx_ir::card::Card;
use gx_ir::casting::Casting as IrCasting;
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::effect::{Body, Effect, Recipient};
use gx_ir::filter::{
    CardType as Ct, Filter, ObjRef as IrObj, ObjSet, PlayerRef, PlayerSet, Prop, Zone,
};
use gx_ir::flow::Cond;
use gx_ir::value::Value;
use gx_prog::casting::Casting;
use gx_prog::spell::{Spell, leg};
use gx_prog::spell_legs::{MATCHES, RECORD_PAID};
use gx_state::event::Event;
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
const FILL: u16 = 1;
const OFFERING: u16 = 2;
const DISCARD_SPELL: u16 = 3;
const RELIC_ZERO: u16 = 4;
const RELIC_FOUR: u16 = 5;
const BASIC: u16 = 6;
const BEAR: u16 = 7;

fn spell_card(ty: Ct, part: CostPart, effects: Vec<Effect>) -> Card {
    let addl = IrCasting::AdditionalCost(Box::new(Cost { parts: vec![part] }));
    Card {
        types: vec![ty],
        cost: Some(ManaCost::default()),
        abilities: vec![
            Ability::Casting(Box::new(addl)),
            Ability::Spell(Body {
                effects,
                ..Default::default()
            }),
        ],
        ..Card::default()
    }
}

struct Book([Row; 2]);

impl Book {
    fn new() -> Self {
        let art_or_cre =
            Filter::AnyOf(vec![Filter::Type(Ct::Artifact), Filter::Type(Ct::Creature)]);
        let sac = CostPart::Sacrifice {
            count: 1,
            set: ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                filter: art_or_cre,
            },
        };
        let you = PlayerSet::One(PlayerRef::You);
        let mv = Value::Expr(Box::new(Expr::Of(Prop::ManaValue, IrObj::Paid(0))));
        let draw2 = Effect::Draw(you, Value::Fixed(2));
        let off = spell_card(
            Ct::Instant,
            sac,
            vec![Effect::GainLife(you, mv), draw2.clone()],
        );
        let not_land = Filter::Not(Box::new(Filter::Type(Ct::Land)));
        let opps = Recipient::Players(PlayerSet::Opponents(PlayerRef::You));
        let dmg = Effect::Damage {
            to: opps,
            amount: Value::Fixed(2),
        };
        let if_nl = Effect::If {
            cond: Cond::Is(IrObj::Paid(0), not_land),
            then: vec![dmg],
            otherwise: Vec::new(),
        };
        let disc_part = CostPart::Discard {
            count: 1,
            filter: Filter::Any,
            random: false,
        };
        let disc = spell_card(Ct::Sorcery, disc_part, vec![draw2, if_nl]);
        let st = Subtypes::default();
        let rows = [compile(&off, &st).unwrap(), compile(&disc, &st).unwrap()];
        let mv_n = u16::from(leg::SACRIFICE) << 8 | u16::from(gx_prog::filter::prop::MANA_VALUE);
        let m_n = u16::from(leg::DISCARD) << 8 | u16::from(MATCHES);
        let has = |r: &Row, n, flt: bool| {
            r.casting.records.iter().any(|c| {
                c.flags == 0
                    && c.alt.kind == RECORD_PAID
                    && c.alt.n == n
                    && (!flt || !c.alt.filter.is_any())
            })
        };
        assert!(has(&rows[0], mv_n, false) && has(&rows[1], m_n, true));
        let mut with_x = off;
        with_x.cost = Some(ManaCost {
            x: 1,
            ..ManaCost::default()
        });
        assert_eq!(
            compile(&with_x, &st).unwrap_err(),
            "compile:paid object with x"
        );
        Self(rows)
    }
    fn row(&self, c: u16) -> Option<&Row> {
        self.0.get(usize::from(c.checked_sub(OFFERING)?))
    }
    fn spell_of(&self, c: u16) -> Option<Spell<'_>> {
        let r = self.row(c)?;
        Some(Spell {
            cost: r.cost,
            timing: r.timing,
            ops: &r.ops,
            consts: &r.words,
            regs: r.regs,
            routine: 100 + c,
            ..Spell::EMPTY
        })
    }
}

impl Program for Book {
    fn face(&self, c: u16, _: u8) -> Face {
        let (t, mv) = match c {
            OFFERING => (types::INSTANT, 0),
            DISCARD_SPELL => (types::SORCERY, 0),
            RELIC_ZERO => (types::ARTIFACT, 0),
            RELIC_FOUR => (types::ARTIFACT, 4),
            BASIC => (types::LAND, 0),
            BEAR => (types::CREATURE, 2),
            _ => (0, 0),
        };
        Face {
            types: t,
            mana_value: mv,
            power: 2,
            toughness: 2,
            name: u32::from(c) + 1,
            ..Face::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell(&self, c: u16, _: u8) -> Option<Spell<'_>> {
        self.spell_of(c)
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        self.spell_of(r.checked_sub(100)?)
    }
    fn has_casting(&self) -> bool {
        true
    }
    fn casting(&self, c: u16, _: u8) -> &[Casting] {
        self.row(c).map_or(&[], |r| &r.casting.records)
    }
}

struct World {
    g: Box<St>,
    d: Box<n4::Derived>,
    x: Box<Scratch>,
    book: Book,
}

impl World {
    fn new() -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(n4::Derived::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(),
        };
        w.g.set_rng(&Xoshiro256::from_seed(7));
        let decks: [&[u16]; 4] = [&[FILL; 20]; 4];
        let setup = Setup {
            decks: &decks,
            life: 20,
            format: 0,
        };
        w.with(|cx| game::start_with(cx, &setup, Options { autopay: true }).unwrap());
        w
    }
    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, Undo, (), St, StoreRng>) -> R) -> R {
        let (mut src, mut log) = (StoreRng, ());
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        f(&mut Ctx::new(
            &mut *self.g,
            &mut *self.d,
            &mut log,
            &mut env,
        ))
    }
    fn put(&mut self, slot: u32, card: u16, z: u8, token: bool) -> ObjRef {
        let to = pack_dest(z, Pos::Bottom);
        let o = self.with(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(b, slot, to, Cause::Create).with_b(u32::from(card));
            cx.emit_with(&ev, &[]).unwrap()
        });
        self.g.slots[usize::from(o.slot)].set_controller(0);
        if token {
            self.g.slots[usize::from(o.slot)].status |= status::TOKEN;
        }
        o
    }
    fn step_ans(&mut self, ans: Option<(u32, u16)>) -> Decision {
        let armed = gx_alloc::check::arm();
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let (g, d) = (&mut *self.g, &mut *self.d);
        let o = match ans {
            None => step::<Undo, (), St, StoreRng>(g, d, &mut (), &mut env),
            Some((t, i)) => apply::<Undo, (), St, StoreRng>(g, d, &mut (), &mut env, t, i),
        };
        assert_eq!(armed.disarm(), 0);
        let Outcome::Decision(dec) = o.unwrap() else {
            panic!("expected Decision")
        };
        dec
    }
    fn pick(&mut self, d: &Decision, want: u32) -> Decision {
        let i = (0..d.count).position(|k| {
            self.with(|cx| {
                let f = cx.frame(d.frame).unwrap();
                gx_core::legal::nth(cx, f, d.kind, u32::from(k)).unwrap()
            }) == want
        });
        self.step_ans(Some((d.tag, i.expect("code") as u16)))
    }
    fn run_cast(&mut self, spell: ObjRef, fodder: ObjRef) -> u16 {
        let mut d = self.step_ans(None);
        let main1 = gx_core::control::step::id::MAIN1;
        while !(d.kind == DecisionKind::Priority
            && d.seat == 0
            && self.g.turn_plan.active == 0
            && self.g.turn_plan.cursor == main1)
        {
            d = self.step_ans(Some((d.tag, 0)));
        }
        let hand = self.g.zones[usize::from(zone::hand(0))].len;
        d = self.pick(&d, code(class::CAST, cast::operand(spell.slot, 0, 0)));
        d = self.pick(
            &d,
            code(class::CHOOSE, u32::from(fodder.slot) + operand::OBJECT_BASE),
        );
        assert_eq!(d.kind, DecisionKind::Priority);
        while self.g.zones[usize::from(zone::stack(4))].len > 0 {
            d = self.step_ans(Some((d.tag, 0)));
        }
        hand
    }
}

/// Test A: sacrificing an MV=0 token gains 0 life; MV=4 permanent gains 4 life.
#[test]
fn sac_additional_cost_records_mana_value() {
    for (fodder_card, is_token, want_life) in [(RELIC_ZERO, true, 20), (RELIC_FOUR, false, 24)] {
        let mut w = World::new();
        let spell = w.put(480, OFFERING, zone::hand(0), false);
        let fodder = w.put(300, fodder_card, zone::battlefield(4), is_token);
        let hand = w.run_cast(spell, fodder);
        assert_eq!(
            (w.g.seats[0].life, w.g.zones[usize::from(zone::hand(0))].len),
            (want_life, hand + 1)
        );
    }
}

/// Test B: discarding a land deals 0 damage; nonland deals 2 damage to each opponent.
#[test]
fn discard_additional_cost_tests_pre_move_filter() {
    for (discard_card, want_opp_life) in [(BASIC, 20), (BEAR, 18)] {
        let mut w = World::new();
        let spell = w.put(480, DISCARD_SPELL, zone::hand(0), false);
        let fodder = w.put(481, discard_card, zone::hand(0), false);
        let hand = w.run_cast(spell, fodder);
        assert_eq!(w.g.zones[usize::from(zone::hand(0))].len, hand);
        assert!((1..4).all(|opp| w.g.seats[opp].life == want_opp_life));
    }
}
