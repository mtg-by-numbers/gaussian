//! Tests for issue #3937 PR 1: sacrificed-source damage prevention LKI
//! (`replace::source`, CR 113.7a, 608.2h, 615.1) and resolution-time / LKI
//! controller resolution on attack triggers (CR 508.3a, 608.2h).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{self, types};
use gx_core::act;
use gx_core::control::game::{self, Setup};
use gx_core::control::step::id;
use gx_core::control::{self, Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{class, code, operand};
use gx_front::ir::ability::Ability as IrAbility;
use gx_front::json::parse;
use gx_front::lower::ability as lower_ability;
use gx_prog::filter::Filter;
use gx_prog::op::{assemble, d02_ir_program_filters::Op};
use gx_prog::spell::{Ability, Leg, Spell, Target, Trigger, leg};
use gx_state::event::emit::{RECORD_WORDS, ce_flag, dur, record_to_words};
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, d06_layers::CeRecord, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Filter as CeFilter, Op as CeOp, Part, Program, layer};
use gx_view::derive::PullCx;
use gx_view::repl_index::{self, ReplDef};

const FLINGER: u16 = 1;
const WARD_CREATURE: u16 = 2;
const WARD_RED: u16 = 3;
const WARD_ARTIFACT: u16 = 4;
const RAIDER: u16 = 5;
const WATCHER: u16 = 6;
const FILLER: u16 = 7;
const RT_FLING: u16 = 11;
const RT_WATCH: u16 = 12;
const RT_STEAL: u16 = 13;
const DECK: [u16; 10] = [FILLER; 10];
const ONE_CREA: [Target; 1] = [Target::plain(1 << 2, types::CREATURE, false)];
const SAC_SELF: [Leg; 1] = [Leg {
    kind: leg::SACRIFICE_SELF,
    n: 1,
    filter: Filter::ANY,
}];

fn prevent(source: u16) -> ReplDef {
    ReplDef {
        kind: K::DamageDealt,
        zq: 0,
        qualifier: 0,
        class: repl_index::class::OTHER,
        flags: repl_index::flags::PREVENTION,
        routine: repl_index::routine::code(repl_index::routine::PREVENT, 0xFFF),
        affected: repl_index::filter::SELF,
        source,
    }
}

struct Book {
    fling_ops: [Op; 4],
    wards: [[ReplDef; 1]; 3],
    watch_row: layout::TriggerRow,
}

impl Book {
    fn new() -> Self {
        let mut fling_ops = [Op::ZERO; 4];
        assemble("DEAL_DAMAGE ctx.self, r0, #1\nRET", &mut fling_ops).expect("ops");
        let trig_json = parse(
            br#"{"kind":"Triggered","args":{"intervening_if":null,"limits":{},
                "announcement":{"modes":null,"targets":[]},
                "body":{"instructions":[{"kind":"Effect","args":{"operation":{"kind":"LoseLife",
                    "args":{"amount":{"kind":"Constant","args":1},
                        "players":{"kind":"One","args":{"kind":"ControllerOf","args":{"kind":"EventSubject"}}}}}}}]},
                "event":{"Attack":{"attackers":{"args":"Creature","kind":"CardType"},"by":null,
                    "defenders":{"Players":{"args":{"kind":"AbilityController"},"kind":"One"}}}}}}"#,
        )
        .expect("json");
        let IrAbility::Triggered { event, body } = lower_ability::ability(&trig_json).expect("low")
        else {
            panic!("not triggered");
        };
        Self {
            fling_ops,
            wards: [
                [prevent(repl_index::filter::CREATURE)],
                [prevent(repl_index::filter::COLOUR_R)],
                [prevent(repl_index::filter::ARTIFACT)],
            ],
            watch_row: layout::trigger_row(&event, &body, &Subtypes::default()).expect("compile"),
        }
    }

    fn fling(&self) -> Ability<'_> {
        Ability {
            costs: &SAC_SELF,
            effect: Spell {
                ops: &self.fling_ops,
                targets: &ONE_CREA,
                routine: RT_FLING,
                regs: 1,
                ..Spell::EMPTY
            },
            ..Ability::default()
        }
    }

    fn watch(&self) -> Trigger<'_> {
        Trigger {
            on: self.watch_row.on,
            this: self.watch_row.this,
            seat: self.watch_row.seat,
            filter: self.watch_row.filter,
            effect: Spell {
                ops: &self.watch_row.ops,
                consts: &self.watch_row.words,
                routine: RT_WATCH,
                regs: self.watch_row.regs,
                ..Spell::EMPTY
            },
        }
    }
}

impl Program for Book {
    fn face(&self, c: u16, _: u8) -> Face {
        let mut f = Face {
            types: types::CREATURE,
            power: 2,
            toughness: 2,
            name: u32::from(c),
            ..Face::default()
        };
        if c == FLINGER {
            f.types = types::ARTIFACT | types::CREATURE;
            f.colours = 1 << 3;
            (f.power, f.toughness) = (1, 1);
        } else if c == RAIDER {
            f.keywords = gx_view::chars::kw::HASTE;
        } else if c == WATCHER {
            f.types = types::ENCHANTMENT;
            (f.power, f.toughness) = (0, 0);
        }
        f
    }
    fn statics(&self, _: u16, _: u8) -> &[gx_view::ce::part::Static] {
        &[]
    }
    fn ability(&self, c: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        (c == FLINGER && i == 0).then(|| self.fling())
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        (r == RT_FLING).then(|| self.fling())
    }
    fn has_repl_defs(&self) -> bool {
        true
    }
    fn repl_defs(&self, c: u16, _: u8) -> &[ReplDef] {
        match c {
            WARD_CREATURE => &self.wards[0],
            WARD_RED => &self.wards[1],
            WARD_ARTIFACT => &self.wards[2],
            _ => &[],
        }
    }
    fn part(&self, r: u16, i: u8) -> Option<Part> {
        (i == 0 && (RT_STEAL..RT_STEAL + 4).contains(&r)).then_some(Part {
            ext: 0,
            layer: layer::L2,
            op: CeOp::Control,
            arg: u64::from(r - RT_STEAL),
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: CeFilter::SELF,
        })
    }
    fn features(&self) -> Features {
        Features { triggers: true, ..Features::NONE }
    }
    fn trigger(&self, c: u16, _: u8, i: u8) -> Option<Trigger<'_>> {
        (c == WATCHER && i == 0).then(|| self.watch())
    }
    fn trigger_by_routine(&self, r: u16) -> Option<Trigger<'_>> {
        (r == RT_WATCH).then(|| self.watch())
    }
}

struct World<'a> {
    g: Box<n4::Store>,
    d: Box<n4::Derived>,
    x: Box<Scratch>,
    book: &'a Book,
}

impl<'a> World<'a> {
    fn new(book: &'a Book) -> Self {
        let mut g = Box::new(n4::Store::EMPTY);
        let (mut d, mut x) = (Box::new(n4::Derived::ZERO), Box::new(Scratch::ZERO));
        g.set_rng(&Xoshiro256::from_seed(17));
        let (decks, mut rng, mut log) = ([&DECK[..]; 4], StoreRng, ());
        let mut env = Env::new(&mut rng, book, &mut *x);
        let mut cx = Ctx::<NoJournal, _, _, _>::new(&mut *g, &mut *d, &mut log, &mut env);
        let setup = Setup {
            decks: &decks,
            life: 20,
            format: 0,
        };
        game::start(&mut cx, &setup).expect("start");
        Self { g, d, x, book }
    }

    fn turn(&mut self, pick: Option<(u32, u16)>) -> (Decision, Vec<u32>) {
        let mut rng = StoreRng;
        let mut env = Env::new(&mut rng, self.book, &mut *self.x);
        let (g, d) = (&mut *self.g, &mut *self.d);
        let out = match pick {
            None => step::<NoJournal, _, _, _>(g, d, &mut (), &mut env),
            Some((t, i)) => apply::<NoJournal, _, _, _>(g, d, &mut (), &mut env, t, i),
        }
        .expect("step");
        let Outcome::Decision(d) = out else {
            panic!("ended: {out:?}")
        };
        (d, env.legal[..usize::from(d.count)].to_vec())
    }

    fn main1(&mut self) -> (u8, u8) {
        let (mut d, _) = self.turn(None);
        while !(d.kind == DecisionKind::Priority && self.g.turn_plan.cursor == id::MAIN1) {
            (d, _) = self.turn(Some((d.tag, 0)));
        }
        let s0 = self.g.turn_plan.active;
        (s0, (s0 + 1) % 4)
    }

    fn act_evs(&mut self, evs: &[Event], words: &[u16]) {
        let mut pcx = PullCx::new(self.book, &mut *self.x);
        let (g, d) = (&mut *self.g, &mut *self.d);
        act::act::<NoJournal, _, _>(g, d, &mut (), &mut pcx, evs, &[], words).expect("act");
    }

    fn spawn(&mut self, owner: u8, card: u16) -> ObjRef {
        let slot = (0..self.g.slots.len())
            .find(|&i| zone::bit(&self.g.free, i))
            .expect("slot");
        let dest = pack_dest(zone::battlefield(n4::N), Pos::Bottom);
        let b = u32::from(card) | (u32::from(owner) << 24);
        self.act_evs(
            &[Event::zone_move(0, slot as u32, dest, Cause::Create).with_b(b)],
            &[],
        );
        let inc = self.g.slots[slot].incarnation;
        ObjRef {
            slot: slot as u16,
            incarnation: inc,
        }
    }

    fn stack_len(&self) -> usize {
        let z = zone::stack(n4::N);
        zone::segment(&self.g.order, &self.g.zones, &n4::ZONE_HEADER_IDX, z).len()
    }

    fn drain(&mut self, mut d: Decision) {
        while !(self.stack_len() == 0 && d.kind == DecisionKind::Priority) {
            (d, _) = self.turn(Some((d.tag, 0)));
        }
    }

    fn drive_pick(&mut self, kind: DecisionKind, want: u32, follow: Option<u32>) -> Decision {
        let (mut d, mut legal) = self.turn(None);
        loop {
            if d.kind == kind
                && let Some(i) = legal.iter().position(|&c| c == want)
            {
                (d, legal) = self.turn(Some((d.tag, i as u16)));
                while d.kind != DecisionKind::Priority {
                    let p = follow
                        .and_then(|w| legal.iter().position(|&c| c == w))
                        .unwrap_or(0);
                    (d, legal) = self.turn(Some((d.tag, p as u16)));
                }
                return d;
            }
            (d, legal) = self.turn(Some((d.tag, 0)));
        }
    }
}

#[test]
fn sacrificed_source_damage_is_prevented_via_lki() {
    let book = Book::new();
    let cases = [
        ("creature", WARD_CREATURE),
        ("red", WARD_RED),
        ("artifact", WARD_ARTIFACT),
    ];
    for (label, ward_card) in cases {
        let mut w = World::new(&book);
        let (s0, s1) = w.main1();
        let (flinger, ward) = (w.spawn(s0, FLINGER), w.spawn(s1, ward_card));
        let want_act = code(class::ACTIVATE, control::activate::operand(flinger.slot, 0));
        let want_tgt = code(class::CHOOSE, operand::OBJECT_BASE + u32::from(ward.slot));
        let d = w.drive_pick(DecisionKind::Priority, want_act, Some(want_tgt));
        assert_eq!(w.stack_len(), 1);
        let (fl, wd) = (usize::from(flinger.slot), usize::from(ward.slot));
        assert_eq!(w.g.slots[fl].zone, zone::graveyard(usize::from(s0)));
        w.drain(d);
        assert_eq!(w.g.slots[wd].damage, 0, "{label} prevention via LKI");
    }
}

#[test]
fn attack_trigger_reads_controller_at_resolution_and_lki() {
    let book = Book::new();
    for destroy in [false, true] {
        let mut w = World::new(&book);
        let (s0, s1) = w.main1();
        let (raider, _) = (w.spawn(s0, RAIDER), w.spawn(s1, WATCHER));
        let op = control::combat::operand(raider.slot, u32::from(s1));
        let d = w.drive_pick(
            DecisionKind::DeclareAttackers,
            code(class::ATTACK, op),
            None,
        );
        assert_eq!(w.stack_len(), 1);
        let mut rec = CeRecord {
            routine: RT_STEAL + u16::from(s1),
            scope: raider.to_u32(),
            dur_kind: dur::INDEFINITE,
            ..CeRecord::ZERO
        };
        rec.set_controller(s1);
        rec.set_flags(ce_flag::LOCKED);
        let mut words = [0u16; RECORD_WORDS];
        record_to_words(&rec, &mut words);
        w.act_evs(&[Event::new(K::CeAdd, 0).with_c(0)], &words);
        if destroy {
            let gy = pack_dest(zone::graveyard(usize::from(s0)), Pos::Top);
            let ev = Event::zone_move(3, raider.to_u32(), gy, Cause::Destroy);
            w.act_evs(&[ev], &[]);
        }
        w.drain(d);
        let life = (
            w.g.seats[usize::from(s0)].life,
            w.g.seats[usize::from(s1)].life,
        );
        assert_eq!(life, (20, 19), "destroy={destroy}");
    }
}
