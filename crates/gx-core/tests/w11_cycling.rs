//! Abilities worked from a hand (CR 113.6b, 702.29a, 602.2; docs/hld/05
//! "Activation sets"). Invented cards only: "Stub Drifter" (in a hand,
//! cycling `{2}`: `{2}`, discard this card: draw a card) and "Stub Field"
//! (`{T}`: add `{C}`). The discard is the one leg `SameObject(Source)` the
//! compile makes, built here as its source atom. Every `step` and `apply` is armed:
//! zero allocations.

gx_alloc::install!();

use gx_core::control::activate::operand;
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, Topic, apply, step};
use gx_core::legal::{self, class, code};
use gx_prog::filter::{Atom, Filter, atom, cmp};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, GENERIC, Leg, Pips, Spell, Timing, leg, mana_bit};
use gx_state::event::{Event, EventKind as K, emit::CYCLED, mana, open_mark, rollback};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type J = Full;

const DRIFTER: u16 = 2;
const FIELD: u16 = 3;
/// A permanent with a plain `{0}` ability (draw a card).
const PING: u16 = 4;
/// The copy effect's routine (part 0: layer 1a).
const COPY: u16 = 105;
const ROUTINES: u16 = 100;
/// `gx_compile::cycling::HAND | CYCLING`.
const HAND_CYCLING: u8 = 1 | 0x80;

const fn word(ty: u8) -> u32 {
    mana::word(mana::key(0, ty, mana::GENERIC), 1)
}
const COLOURLESS: [u32; 1] = [word(5)];

/// "Discard this card": one card that is the source.
const SELF_DISCARD: [Leg; 1] = [Leg {
    kind: leg::DISCARD,
    n: 1,
    filter: Filter {
        atoms: [
            Atom {
                kind: atom::SOURCE,
                cmp: cmp::EQ,
                value: 1,
                clauses: 0,
            },
            Atom {
                kind: 0,
                cmp: 0,
                value: 0,
                clauses: 0,
            },
            Atom {
                kind: 0,
                cmp: 0,
                value: 0,
                clauses: 0,
            },
            Atom {
                kind: 0,
                cmp: 0,
                value: 0,
                clauses: 0,
            },
        ],
        atoms_n: 1,
        ..Filter::ANY
    },
}];

fn generic(n: u8) -> Pips {
    let mut p = [0u8; 8];
    p[GENERIC] = n;
    p
}

struct Book {
    add: [Op; 3],
    draw: [Op; 2],
    /// Whether a program has hand abilities at all.
    hand: bool,
}

impl Book {
    fn new(hand: bool) -> Self {
        let mut add = [Op::ZERO; 3];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
        let mut draw = [Op::ZERO; 2];
        assemble("DRAW ctx.controller, #1\nRET", &mut draw).unwrap();
        Self { add, draw, hand }
    }
    fn ability_of(&self, card: u16, i: u8) -> Option<Ability<'_>> {
        match (card, i) {
            (FIELD, 0) => Some(Ability {
                any_player: false,
                cost: [0; 8],
                tap: true,
                mana: mana_bit(false, true, false, false),
                effect: Spell {
                    ops: &self.add,
                    consts: &COLOURLESS,
                    routine: ROUTINES + card * 8,
                    ..Spell::EMPTY
                },
                costs: &[],
                identity: 0,
                zone: 0,
            }),
            (DRIFTER, 0) => Some(Ability {
                any_player: false,
                cost: generic(2),
                tap: false,
                mana: false,
                effect: Spell {
                    ops: &self.draw,
                    routine: ROUTINES + card * 8,
                    timing: Timing::Instant,
                    regs: 1,
                    ..Spell::EMPTY
                },
                costs: &SELF_DISCARD,
                identity: 0,
                zone: HAND_CYCLING,
            }),
            (PING, 0) => Some(Ability {
                any_player: false,
                cost: [0; 8],
                tap: false,
                mana: false,
                effect: Spell {
                    ops: &self.draw,
                    routine: ROUTINES + card * 8,
                    timing: Timing::Instant,
                    regs: 1,
                    ..Spell::EMPTY
                },
                costs: &[],
                identity: 0,
                zone: 0,
            }),
            _ => None,
        }
    }
}

impl Program for Book {
    fn face(&self, _: u16, _: u8) -> Face {
        Face::default()
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        use gx_view::ce::part::{Filter as PartFilter, Op as PartOp, layer};
        (routine == COPY && i == 0).then_some(Part {
            ext: 0,
            layer: layer::L1A,
            op: PartOp::Copy,
            arg: 0,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: PartFilter::SELF,
        })
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        self.ability_of(card, i)
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        let k = r.checked_sub(ROUTINES)?;
        self.ability_of(k / 8, (k % 8) as u8)
    }
    fn has_hand_abilities(&self) -> bool {
        self.hand
    }
    fn hand_abilities(&self, card: u16, _: u8) -> u8 {
        u8::from(self.hand && card == DRIFTER)
    }
}

const DECK: [u16; 20] = [1; 20];

/// A `Full` log that keeps every event row (allocated before arming).
struct Log {
    ev: Box<[Event; 4096]>,
    n: usize,
}

impl FullLog for Log {
    fn append(&mut self, ev: &Event) {
        if let Some(o) = self.ev.get_mut(self.n) {
            *o = *ev;
            self.n += 1;
        }
    }
    fn mark(&self) -> FullMark {
        FullMark::ZERO
    }
    fn check(&self, _m: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
    fn restore(&mut self, _m: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
    log: Log,
}

impl World {
    /// A started game; each seat then gets a Drifter in its hand and
    /// `lands` fields on the battlefield.
    fn new(lands: u32, hand: bool) -> Self {
        Self::in_zone(lands, hand, false)
    }
    /// [`Self::new`], the Drifters on the battlefield instead when `afield`.
    fn in_zone(lands: u32, hand: bool, afield: bool) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(hand),
            log: Log {
                ev: Box::new([Event::ZERO; 4096]),
                n: 0,
            },
        };
        w.g.set_rng(&Xoshiro256::from_seed(3));
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            let setup = Setup {
                decks: &decks,
                life: 20,
                format: 0,
            };
            game::start_with(cx, &setup, Options { autopay: false }).unwrap();
        });
        for s in 0..4u32 {
            if afield {
                let o = w.create(s as u8, DRIFTER, zone::battlefield(4), 200 + s);
                w.g.slots[o as usize].set_controller(s as u8);
            } else {
                w.create(s as u8, DRIFTER, zone::hand(s as usize), 200 + s);
            }
            for k in 0..lands {
                let o = w.create(s as u8, FIELD, zone::battlefield(4), 300 + 20 * s + k);
                w.g.slots[o as usize].set_controller(s as u8);
            }
        }
        w
    }
    /// Creates `card` owned by `seat` in zone `z`; returns its slot.
    fn create(&mut self, seat: u8, card: u16, z: u8, slot: u32) -> u32 {
        self.with(|cx| {
            let b = cx.batch().unwrap();
            let to = pack_dest(z, Pos::Bottom);
            let ev = Event::zone_move(b, slot, to, Cause::Create)
                .with_b(u32::from(card) | u32::from(seat) << 24);
            u32::from(cx.emit_with(&ev, &[]).unwrap().slot)
        })
    }
    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, (), St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = ();
        let mut cx =
            Ctx::<J, (), St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }
    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let armed = gx_alloc::check::arm();
        let o = step::<J, Log, St, StoreRng>(&mut self.g, &mut self.d, &mut self.log, &mut env)
            .unwrap();
        assert_eq!(armed.disarm(), 0);
        o
    }
    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let armed = gx_alloc::check::arm();
        let o = apply::<J, Log, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut env,
            d.tag,
            i,
        )
        .unwrap();
        assert_eq!(armed.disarm(), 0);
        o
    }
    fn code(&mut self, d: &Decision, i: u16) -> u32 {
        let posing = d.frame;
        self.with(|cx| {
            let f = cx.frame(posing).unwrap();
            legal::nth(cx, f, d.kind, u32::from(i)).unwrap()
        })
    }
    fn codes(&mut self, d: &Decision) -> Vec<u32> {
        (0..d.count).map(|i| self.code(d, i)).collect()
    }
    /// The first priority decision (entry 0 is answered until one is posed).
    fn priority(&mut self) -> Decision {
        let mut o = self.step();
        for _ in 0..2000 {
            let d = decision(o);
            if d.kind == DecisionKind::Priority {
                return d;
            }
            o = self.apply(&d, 0);
        }
        panic!("no priority");
    }
    fn index(&mut self, d: &Decision, want: u32) -> Option<u16> {
        (0..d.count).find(|&i| self.code(d, i) == want)
    }
    fn zone_of(&self, slot: u32) -> u8 {
        self.g.slots[slot as usize].zone
    }
    fn stack_len(&self) -> usize {
        self.g.zones[zone::stack(4) as usize].len as usize
    }
    fn hand_len(&self, seat: u8) -> usize {
        self.g.zones[zone::hand(usize::from(seat)) as usize].len as usize
    }
    /// Sublayer 1a: the permanent in `slot` becomes a copy of `card` face 0.
    fn copy(&mut self, slot: u32, card: u16) {
        use gx_state::event::emit::{RECORD_WORDS, ce_flag, dur, record_to_words};
        use gx_state::store::d06_layers::CeRecord;
        use gx_view::ce::part::copy_val;
        let obj = self.g.obj(slot as u16).expect("live").to_u32();
        let mut r = CeRecord {
            src: obj,
            scope: obj,
            routine: COPY,
            regs: copy_val::to_regs(copy_val::pack(card, 0, 0)),
            dur_kind: dur::END_OF_TURN,
            ..CeRecord::ZERO
        };
        r.set_flags(ce_flag::LOCKED);
        let mut payload = [0u16; RECORD_WORDS];
        assert!(record_to_words(&r, &mut payload));
        self.with(|cx| {
            let ev = Event::new(K::CeAdd, 0).with_c(0);
            cx.emit_with(&ev, &payload).unwrap();
        });
    }
    /// The activations (class `ACTIVATE`) `d` lists.
    fn activations(&mut self, d: &Decision) -> Vec<u32> {
        let mut v = self.codes(d);
        v.retain(|&c| legal::class_of(c) == class::ACTIVATE);
        v
    }
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => {
            assert!(d.count > 0, "a decision with no option: {d:?}");
            d
        }
        other => panic!("{other:?}"),
    }
}

fn act(slot: u32, i: u8) -> u32 {
    code(class::ACTIVATE, operand(slot as u16, i))
}

/// CR 702.29a, 602.2: with two untapped fields and an empty pool the
/// Drifter is listed from its controller's hand, at instant timing; it is
/// not listed from another seat's hand.
#[test]
fn a_hand_ability_is_listed_from_its_own_hand() {
    let mut w = World::new(2, true);
    let d = w.priority();
    let seat = d.seat;
    let listed = w.activations(&d);
    assert_eq!(listed, vec![act(200 + u32::from(seat), 0)], "{listed:x?}");
}

/// CR 113.6b, 602.2b: without the mana to pay (one field for `{2}`) it is
/// not listed; a program with no hand abilities lists none.
#[test]
fn it_is_listed_only_when_the_seat_can_pay() {
    let mut w = World::new(1, true);
    let d = w.priority();
    assert!(w.activations(&d).is_empty());
    let mut w = World::new(2, false);
    let d = w.priority();
    assert!(w.activations(&d).is_empty(), "no program fact, no listing");
}

/// CR 113.6b: the ability is not listed from the battlefield: a Drifter on
/// the battlefield cannot discard itself from a hand, so its cost is never
/// payable there.
#[test]
fn it_is_not_listed_from_the_battlefield() {
    let mut w = World::in_zone(2, true, true);
    let d = w.priority();
    assert!(w.activations(&d).is_empty(), "nothing from the battlefield");
}

/// CR 702.29a, 602.2, 601.2h: activating pays `{2}` through the mana window
/// from the two fields, discards the Drifter as a cost (it is in its
/// owner's graveyard while the ability waits on the stack), and the ability
/// resolves: its controller draws.
#[test]
fn cycling_discards_as_a_cost_and_draws() {
    let mut w = World::new(2, true);
    let d = w.priority();
    let seat = d.seat;
    let me = 200 + u32::from(seat);
    let hand = w.hand_len(seat);
    let pick = w.index(&d, act(me, 0)).expect("listed");
    let mut o = decision(w.apply(&d, pick));
    assert_eq!((o.kind, o.topic), (DecisionKind::Choose, Topic::Mana));
    assert_eq!(w.stack_len(), 1, "the ability is proposed (602.2a)");
    o = decision(w.apply(&o, 0));
    assert_eq!(o.topic, Topic::Mana, "the second field");
    o = decision(w.apply(&o, 0));
    assert_eq!(o.kind, DecisionKind::Choose, "the cost: which card");
    assert_eq!(
        w.codes(&o),
        vec![code(class::CHOOSE, me + 16)],
        "the source is the only candidate"
    );
    let p = decision(w.apply(&o, 0));
    assert_eq!((p.kind, p.seat), (DecisionKind::Priority, seat));
    assert_eq!(w.stack_len(), 1);
    assert_eq!(w.zone_of(me), zone::graveyard(usize::from(seat)));
    assert_eq!(w.hand_len(seat), hand - 1, "discarded as a cost");
    // CR 702.29c: the discard the cycling cost pays carries the cycled bit.
    let discards: Vec<u8> = w.log.ev[..w.log.n]
        .iter()
        .filter(|e| e.event_kind() == Some(K::ZoneMove) && e.cause == Cause::Discard as u8)
        .map(|e| e.flags())
        .collect();
    assert_eq!(discards, vec![CYCLED], "one discard, marked cycled");
    // All four seats pass: the ability resolves and draws.
    let mut p = p;
    for _ in 0..16 {
        if w.stack_len() == 0 {
            break;
        }
        let pass = w.index(&p, code(class::PASS, 0)).unwrap();
        p = decision(w.apply(&p, pass));
    }
    assert_eq!(w.stack_len(), 0, "resolved");
    assert_eq!(w.hand_len(seat), hand, "drew a card");
}

/// D6: an activation from a hand rolled back to its mark restores the store
/// byte for byte (the discard and the mana come back).
#[test]
fn rollback_restores_the_store() {
    let mut w = World::new(2, true);
    let d = w.priority();
    let seat = d.seat;
    let pick = w.index(&d, act(200 + u32::from(seat), 0)).unwrap();
    let snap = w.g.clone();
    let h = open_mark::<J, (), St>(&mut w.g, &()).unwrap();
    let mut o = decision(w.apply(&d, pick));
    while o.kind != DecisionKind::Priority {
        o = decision(w.apply(&o, 0));
    }
    rollback::<J, (), St>(&mut w.g, &mut w.d, &mut (), h, &mut [], &[]).unwrap();
    assert!(*w.g == *snap, "store differs after rollback");
}

/// A hand ability's mana is real mana: `AddMana` of the fields lands in the
/// pool and is spent by the `{2}`, so the pool is empty at the end.
#[test]
fn the_pool_is_spent() {
    let mut w = World::new(2, true);
    let d = w.priority();
    let seat = d.seat;
    // Two colourless in the pool pay `{2}`; the fields may still be used (CR 601.2g).
    w.with(|cx| {
        let b = cx.batch().unwrap();
        for _ in 0..2 {
            cx.emit_with(
                &Event::new(K::AddMana, b).with_seat(seat).with_c(word(5)),
                &[],
            )
            .unwrap();
        }
    });
    let pick = w.index(&d, act(200 + u32::from(seat), 0)).unwrap();
    let win = decision(w.apply(&d, pick));
    assert_eq!(win.topic, Topic::Mana);
    let done = w.codes(&win).iter().position(|&c| c == code(class::DONE, 0));
    let o = decision(w.apply(&win, done.unwrap() as u16));
    assert_eq!(o.kind, DecisionKind::Choose);
    assert_eq!(o.topic, Topic::Permanent, "the pool paid");
}

/// CR 113.6b, 707.2: a copy effect in the game does not hide a card's hand
/// ability: a card in a hand has no copy value, its own card and face are
/// read. (Before, no hand ability was offered while one existed.)
#[test]
fn a_copy_effect_elsewhere_leaves_the_hand_ability_listed() {
    let mut w = World::new(2, true);
    w.copy(300, FIELD);
    let d = w.priority();
    assert!(
        gx_view::chars::copies(gx_view::derive::Buffer::view(&*w.d).ce_orders),
        "the copy effect is in the game"
    );
    let me = 200 + u32::from(d.seat);
    assert!(w.index(&d, act(me, 0)).is_some(), "still listed");
    let pick = w.index(&d, act(me, 0)).unwrap();
    let o = decision(w.apply(&d, pick));
    assert_eq!(o.topic, Topic::Mana, "and it can be activated");
}

/// 04 "Decisions": the list is strictly ascending, so a hand ability sits
/// between the battlefield abilities by slot, not after all of them.
#[test]
fn hand_and_battlefield_activations_merge_in_slot_order() {
    let mut w = World::new(2, true);
    for s in 0..4u8 {
        for slot in [100 + u32::from(s), 400 + u32::from(s)] {
            let o = w.create(s, PING, zone::battlefield(4), slot);
            w.g.slots[o as usize].set_controller(s);
        }
    }
    let d = w.priority();
    let s = u32::from(d.seat);
    let got = w.activations(&d);
    assert_eq!(
        got,
        vec![act(100 + s, 0), act(200 + s, 0), act(400 + s, 0)],
        "ping, the Drifter from the hand, ping"
    );
    let (n, disorder) = {
        let mut out = [0u32; 64];
        let mut sink = legal::Sink::all(&mut out);
        let seat = d.seat;
        w.with(|cx| gx_core::control::activate::list(cx, seat, class::ACTIVATE, &mut sink));
        (sink.count(), sink.disorder())
    };
    assert_eq!((n, disorder), (3, 0));
}
