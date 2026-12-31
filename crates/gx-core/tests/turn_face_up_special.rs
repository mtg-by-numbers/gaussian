//! Turning a face-down creature card face up as a special action
//! (CR 116.2b, 701.40b, 701.58b, 708.7, 708.8). Every engine call runs armed
//! with zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::{CREATURE, ENCHANTMENT, INSTANT, LAND};
use gx_core::control::cast::ABANDON;
use gx_core::control::game::{self, Setup};
use gx_core::control::step::id;
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, activate, apply, land, step,
};
use gx_core::legal::{self, class, code};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op as Instr;
use gx_prog::spell::{Ability, Leg, On, Pips, Spell, Timing, Trigger};
use gx_state::event::{Event, EventKind as K, mana};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Program};
use gx_view::chars;
use gx_view::derive::{Buffer, ViewId};

/// A manifested card: a creature card turns up for its mana cost (CR 701.40b).
const MANIFEST: u8 = gx_view::ce::part::face_down::MANIFEST;

type St = n4::Store;
type Dv = n4::Derived;
type J = Full;

const FILL: u16 = 1;
const GROVE: u16 = 2;
const PEAK: u16 = 3;
/// A land with `{T}: add {G}` and `{T}, pay 1 life: add {R}`: the red
/// ability costs more than `{T}`, so a payment window lists it though it
/// cannot pay a `{G}` total.
const MIRE: u16 = 4;
const COLOSSUS: u16 = 10;
const RELIC: u16 = 11;
const SPARK: u16 = 12;
const WATCHER: u16 = 13;
const NO_COST_BEAST: u16 = 14;
const WISP: u16 = 15;

const TURN_FACE_UP: u8 = land::action::TURN_FACE_UP as u8;

const DECK: [u16; 30] = [FILL; 30];

const RT_GROVE_G: u16 = 200;
const RT_GROVE_R: u16 = 201;
const RT_PEAK_R: u16 = 202;
const RT_MIRE_G: u16 = 203;
const RT_MIRE_R: u16 = 204;
/// "Pay half your life" (CR 119.4).
const LIFE: [Leg; 1] = [Leg {
    kind: gx_prog::spell_legs::LIFE_HALF,
    n: 0,
    filter: gx_prog::filter::Filter::ANY,
}];
const RT_COLOSSUS: u16 = 210;
const RT_RELIC: u16 = 211;
const RT_SPARK: u16 = 212;
const RT_NO_COST: u16 = 213;
const RT_WISP: u16 = 214;
const RT_WATCHER_TRIG: u16 = 300;

const KG: [u32; 1] = [mana::word(mana::key(0, 4, mana::GENERIC), 1)];
const KR: [u32; 1] = [mana::word(mana::key(0, 3, mana::GENERIC), 1)];

/// Zero-allocation full event log that honours undo-mark restores.
struct Log {
    kinds: [u8; 4096],
    len: usize,
}

impl Log {
    const fn new() -> Self {
        Self {
            kinds: [0; 4096],
            len: 0,
        }
    }

    fn count(&self, k: K) -> usize {
        let want = k as u8;
        self.kinds[..self.len]
            .iter()
            .filter(|&&b| b == want)
            .count()
    }
}

impl FullLog for Log {
    fn append(&mut self, ev: &Event) {
        if self.len < self.kinds.len() {
            self.kinds[self.len] = ev.kind & 0x7f;
            self.len += 1;
        }
    }
    fn mark(&self) -> FullMark {
        FullMark {
            ring_tail: self.len as u64,
            chain_hash: 0,
        }
    }
    fn check(&self, _mark: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
    fn restore(&mut self, mark: FullMark) -> Result<(), FullLogError> {
        self.len = (mark.ring_tail as usize).min(self.len);
        Ok(())
    }
}

struct Book {
    ret: [Instr; 2],
    add_mana: [Instr; 3],
    gain3: [Instr; 3],
}

impl Book {
    fn new() -> Self {
        let mut ret = [Instr::ZERO; 2];
        assemble("RET", &mut ret).unwrap();
        let mut add_mana = [Instr::ZERO; 3];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add_mana).unwrap();
        let mut gain3 = [Instr::ZERO; 3];
        assemble("GAIN_LIFE ctx.controller, #3\nRET", &mut gain3).unwrap();
        Self {
            ret,
            add_mana,
            gain3,
        }
    }

    fn mana_ability(&self, routine: u16, consts: &'static [u32]) -> Ability<'_> {
        Ability {
            any_player: false,
            cost: [0; 8],
            tap: true,
            mana: true,
            effect: Spell {
                ops: &self.add_mana,
                consts,
                regs: 1,
                routine,
                timing: Timing::Instant,
                ..Spell::EMPTY
            },
            costs: &[],
            identity: 0,
            zone: 0,
        }
    }

    fn plain_spell(&self, cost: Pips, routine: u16, timing: Timing) -> Spell<'_> {
        Spell {
            cost,
            ops: &self.ret,
            regs: 1,
            routine,
            timing,
            ..Spell::EMPTY
        }
    }

    fn watcher_trigger(&self) -> Trigger<'_> {
        Trigger {
            on: On::TurnedFaceUp,
            seat: gx_prog::spell::seat::ANY,
            this: 0,
            filter: gx_prog::filter::Filter::ANY,
            effect: Spell {
                ops: &self.gain3,
                regs: 1,
                routine: RT_WATCHER_TRIG,
                timing: Timing::Instant,
                ..Spell::EMPTY
            },
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, face: u8) -> Face {
        if face != 0 {
            return Face::default();
        }
        match card {
            GROVE => Face {
                types: LAND,
                name: 2,
                ..Face::default()
            },
            PEAK => Face {
                types: LAND,
                name: 3,
                ..Face::default()
            },
            COLOSSUS => Face {
                types: CREATURE,
                power: 5,
                toughness: 6,
                name: 10,
                ..Face::default()
            },
            RELIC => Face {
                types: ENCHANTMENT,
                name: 11,
                ..Face::default()
            },
            SPARK => Face {
                types: INSTANT,
                name: 12,
                ..Face::default()
            },
            WATCHER => Face {
                types: CREATURE,
                power: 1,
                toughness: 1,
                name: 13,
                ..Face::default()
            },
            NO_COST_BEAST => Face {
                types: CREATURE,
                power: 4,
                toughness: 4,
                name: 14,
                no_cost: true,
                ..Face::default()
            },
            WISP => Face {
                types: CREATURE,
                power: 2,
                toughness: 1,
                name: 15,
                ..Face::default()
            },
            _ => Face::default(),
        }
    }

    fn spell(&self, card: u16, face: u8) -> Option<Spell<'_>> {
        if face != 0 {
            return None;
        }
        match card {
            // {1}{G}
            COLOSSUS => {
                Some(self.plain_spell([0, 0, 0, 0, 1, 0, 0, 1], RT_COLOSSUS, Timing::Sorcery))
            }
            // {G}
            RELIC => Some(self.plain_spell([0, 0, 0, 0, 1, 0, 0, 0], RT_RELIC, Timing::Sorcery)),
            // {0}
            SPARK => Some(self.plain_spell([0; 8], RT_SPARK, Timing::Instant)),
            NO_COST_BEAST => Some(self.plain_spell([0; 8], RT_NO_COST, Timing::Sorcery)),
            // {G}
            WISP => Some(self.plain_spell([0, 0, 0, 0, 1, 0, 0, 0], RT_WISP, Timing::Sorcery)),
            _ => None,
        }
    }

    fn spell_by_routine(&self, routine: u16) -> Option<Spell<'_>> {
        match routine {
            RT_COLOSSUS => self.spell(COLOSSUS, 0),
            RT_RELIC => self.spell(RELIC, 0),
            RT_SPARK => self.spell(SPARK, 0),
            RT_NO_COST => self.spell(NO_COST_BEAST, 0),
            RT_WISP => self.spell(WISP, 0),
            _ => None,
        }
    }

    fn ability(&self, card: u16, face: u8, i: u8) -> Option<Ability<'_>> {
        if face != 0 {
            return None;
        }
        match (card, i) {
            (GROVE, 0) => Some(self.mana_ability(RT_GROVE_G, &KG)),
            (GROVE, 1) => Some(self.mana_ability(RT_GROVE_R, &KR)),
            (PEAK, 0) => Some(self.mana_ability(RT_PEAK_R, &KR)),
            (MIRE, 0) => Some(self.mana_ability(RT_MIRE_G, &KG)),
            (MIRE, 1) => Some(Ability {
                costs: &LIFE,
                ..self.mana_ability(RT_MIRE_R, &KR)
            }),
            _ => None,
        }
    }

    fn ability_by_routine(&self, routine: u16) -> Option<Ability<'_>> {
        match routine {
            RT_GROVE_G => self.ability(GROVE, 0, 0),
            RT_GROVE_R => self.ability(GROVE, 0, 1),
            RT_PEAK_R => self.ability(PEAK, 0, 0),
            RT_MIRE_G => self.ability(MIRE, 0, 0),
            RT_MIRE_R => self.ability(MIRE, 0, 1),
            _ => None,
        }
    }

    fn features(&self) -> Features {
        Features {
            flex_mana: true,
            triggers: true,
            ..Features::NONE
        }
    }

    fn trigger(&self, card: u16, face: u8, i: u8) -> Option<Trigger<'_>> {
        if card == WATCHER && face == 0 && i == 0 {
            Some(self.watcher_trigger())
        } else {
            None
        }
    }

    fn trigger_by_routine(&self, routine: u16) -> Option<Trigger<'_>> {
        (routine == RT_WATCHER_TRIG).then(|| self.watcher_trigger())
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    log: Box<Log>,
    book: Book,
}

impl World {
    fn new(seed: u64) -> Self {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut d = Box::new(Dv::ZERO);
        let mut x = Box::new(Scratch::ZERO);
        let mut log = Box::new(Log::new());
        let book = Book::new();
        let decks: [&[u16]; 4] = [&DECK, &DECK, &DECK, &DECK];
        {
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, &book, &mut *x);
            let mut cx = Ctx::<J, dyn FullLog, St, StoreRng>::new(&mut g, &mut d, &mut *log, &mut env);
            game::start(
                &mut cx,
                &Setup {
                    decks: &decks,
                    life: 40,
                    format: 0,
                },
            )
            .unwrap();
        }
        Self { g, d, x, log, book }
    }

    fn create_in(&mut self, card: u16, owner: u8, to: u8) -> ObjRef {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut cx =
            Ctx::<J, dyn FullLog, St, StoreRng>::new(&mut self.g, &mut self.d, &mut *self.log, &mut env);
        let slot = (0..cx.g.slots.len())
            .find(|&i| zone::bit(&cx.g.free, i))
            .expect("free slot") as u16;
        let b = cx.batch().unwrap();
        let ev = Event::zone_move(b, u32::from(slot), pack_dest(to, Pos::Top), Cause::Create)
            .with_b(u32::from(card) | u32::from(owner) << 24);
        cx.emit_with(&ev, &[]).unwrap()
    }

    fn put_face_down(&mut self, card: u16, owner: u8, profile: u8) -> ObjRef {
        let o = self.create_in(card, owner, zone::battlefield(4));
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut cx =
            Ctx::<J, dyn FullLog, St, StoreRng>::new(&mut self.g, &mut self.d, &mut *self.log, &mut env);
        let b = cx.batch().unwrap();
        let ev = Event::new(K::TurnFaceDown, b)
            .with_a(o.to_u32())
            .with_cause(profile);
        cx.emit_with(&ev, &[]).unwrap();
        o
    }

    /// `o` is tapped and its owner loses 1 life in the middle of a decision, which is asked again.
    fn tapped_for_life(&mut self, o: ObjRef) -> Decision {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut cx =
            Ctx::<J, dyn FullLog, St, StoreRng>::new(&mut self.g, &mut self.d, &mut *self.log, &mut env);
        let seat = cx.g.slots[usize::from(o.slot)].owner();
        let b = cx.batch().unwrap();
        cx.emit_with(&Event::lose_life(b, seat, 1, o.to_u32()), &[])
            .unwrap();
        cx.emit_with(&Event::tap(b, o.to_u32()), &[]).unwrap();
        self.g.control.flags &= !gx_state::event::emit::DECISION_PENDING;
        legal::clear_tag(&mut self.x.legal_tag);
        self.drive_to(|_, _| true)
    }

    fn legal(&self, dec: &Decision) -> &[u32] {
        &self.x.legal[..usize::from(dec.count)]
    }

    fn drive_to(&mut self, mut stop: impl FnMut(&St, &Decision) -> bool) -> Decision {
        let mut o = step::<J, dyn FullLog, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut *self.log,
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
            o = apply::<J, dyn FullLog, St, StoreRng>(
                &mut self.g,
                &mut self.d,
                &mut *self.log,
                &mut env,
                dec.tag,
                0,
            )
            .unwrap();
        }
        panic!("never reached stop condition");
    }

    fn first_priority_seat(&mut self) -> u8 {
        self.drive_to(|_, d| d.kind == DecisionKind::Priority).seat
    }

    fn main1_for(&mut self, seat: u8) -> Decision {
        self.drive_to(|g, d| {
            d.kind == DecisionKind::Priority && d.seat == seat && g.turn_plan.cursor == id::MAIN1
        })
    }

    fn pick(&mut self, dec: &Decision, want: u32) -> Decision {
        let idx = self
            .legal(dec)
            .iter()
            .position(|&c| c == want)
            .unwrap_or_else(|| panic!("action {want:#x} not in legal list {:?}", self.legal(dec)));
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        match apply::<J, dyn FullLog, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut *self.log,
            &mut env,
            dec.tag,
            idx as u16,
        )
        .unwrap()
        {
            Outcome::Decision(d) => d,
            other => panic!("expected decision, got {other:?}"),
        }
    }

    fn check_order(&mut self, dec: &Decision) -> (u32, u32) {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut cx =
            Ctx::<J, dyn FullLog, St, StoreRng>::new(&mut self.g, &mut self.d, &mut *self.log, &mut env);
        let posing = cx.frame(dec.frame).unwrap();
        legal::check(&mut cx, posing, dec.kind)
    }

    fn stack_len(&mut self) -> usize {
        let r = gx_state::event::EmitStore::regions(&mut *self.g);
        zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).len()
    }

    fn pool_total(&mut self, seat: u8) -> u16 {
        gx_core::mana::pool(&mut *self.g, seat)
            .iter()
            .map(|&w| mana::count(w))
            .sum()
    }

    fn power(&mut self, slot: u16) -> i16 {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut cx =
            Ctx::<J, dyn FullLog, St, StoreRng>::new(&mut self.g, &mut self.d, &mut *self.log, &mut env);
        cx.pull(ViewId::Chars).unwrap();
        chars::get(&cx.d.view(), usize::from(slot)).unwrap().power
    }
}

fn turn_up_code(slot: u16) -> u32 {
    code(class::SPECIAL, land::operand(slot, TURN_FACE_UP))
}

#[test]
fn a_and_d_turn_face_up_listed_only_when_payable_and_resolves_without_stack() {
    let mut w_unpay = World::new(10);
    let mut w = World::new(10);
    let armed = gx_alloc::check::arm();

    // (d) Unpayable cost ({1}{G} with empty pool and no mana sources) is not listed.
    let s0 = w_unpay.first_priority_seat();
    let c_unpay = w_unpay.put_face_down(COLOSSUS, s0, MANIFEST);
    let dec_unpay = w_unpay.main1_for(s0);
    assert!(
        !w_unpay
            .legal(&dec_unpay)
            .contains(&turn_up_code(c_unpay.slot)),
        "unpayable turn-face-up must not be listed"
    );

    // (a) Payable face-down creature lists as SPECIAL operand(slot, TURN_FACE_UP)
    // and turns face up with no stack object and TurnFaceUp emitted (708.7, 701.40b).
    let seat = w.first_priority_seat();
    let c = w.put_face_down(COLOSSUS, seat, MANIFEST);
    let g1 = w.create_in(GROVE, seat, zone::battlefield(4));
    let g2 = w.create_in(GROVE, seat, zone::battlefield(4));
    let dec = w.main1_for(seat);
    // Tap both groves for {G}{R} to pay {1}{G} from pool directly.
    let dec = w.pick(&dec, code(class::MANA, activate::operand(g1.slot, 0)));
    let dec = w.pick(&dec, code(class::MANA, activate::operand(g2.slot, 1)));
    let act = turn_up_code(c.slot);
    assert!(
        w.legal(&dec).contains(&act),
        "payable face-down creature must list turn-face-up"
    );
    let before = w.log.count(K::TurnFaceUp);
    let after = w.pick(&dec, act);
    assert_eq!(after.kind, DecisionKind::Priority);
    assert_eq!(after.seat, seat, "CR 116.3: controller keeps priority");
    assert_eq!(w.stack_len(), 0, "CR 116.2b: uses no stack");
    assert_eq!(
        w.g.slots[usize::from(c.slot)].status & status::FACE_DOWN,
        0,
        "permanent is now face up"
    );
    assert_eq!(w.power(c.slot), 5, "printed power restored");
    assert_eq!(w.pool_total(seat), 0, "mana cost paid");
    assert_eq!(
        w.log.count(K::TurnFaceUp),
        before + 1,
        "TurnFaceUp event emitted"
    );
    assert_eq!(armed.disarm(), 0);
}

#[test]
fn b_noncreature_and_no_cost_not_listed() {
    let mut w = World::new(11);
    let armed = gx_alloc::check::arm();
    let seat = w.first_priority_seat();
    let relic = w.put_face_down(RELIC, seat, MANIFEST);
    let spark = w.put_face_down(SPARK, seat, MANIFEST);
    let no_cost = w.put_face_down(NO_COST_BEAST, seat, MANIFEST);
    let g1 = w.create_in(GROVE, seat, zone::battlefield(4));
    let dec = w.main1_for(seat);
    let dec = w.pick(&dec, code(class::MANA, activate::operand(g1.slot, 0)));
    assert!(
        !w.legal(&dec).contains(&turn_up_code(relic.slot)),
        "CR 701.40b: noncreature enchantment must not list"
    );
    assert!(
        !w.legal(&dec).contains(&turn_up_code(spark.slot)),
        "CR 701.40b: noncreature instant must not list"
    );
    assert!(
        !w.legal(&dec).contains(&turn_up_code(no_cost.slot)),
        "CR 118.6: creature with no mana cost must not list"
    );
    assert_eq!(armed.disarm(), 0);
}

#[test]
fn c_legal_with_nonempty_stack_leaves_stack_untouched() {
    let mut w = World::new(12);
    let armed = gx_alloc::check::arm();
    let seat = w.first_priority_seat();
    let c = w.put_face_down(WISP, seat, MANIFEST);
    let sp = w.create_in(SPARK, seat, zone::hand(usize::from(seat)));
    let g1 = w.create_in(GROVE, seat, zone::battlefield(4));
    let dec = w.main1_for(seat);
    let dec = w.pick(&dec, code(class::MANA, activate::operand(g1.slot, 0)));
    // Cast SPARK ({0} instant) onto the stack.
    let cast_code = code(class::CAST, gx_core::control::cast::operand(sp.slot, 0, 0));
    let dec = w.pick(&dec, cast_code);
    assert_eq!(dec.kind, DecisionKind::Priority);
    assert_eq!(dec.seat, seat);
    assert_eq!(w.stack_len(), 1, "spell is on the stack");
    let act = turn_up_code(c.slot);
    assert!(
        w.legal(&dec).contains(&act),
        "CR 116.2b: turn-face-up is legal with a nonempty stack"
    );
    let dec = w.pick(&dec, act);
    assert_eq!(dec.kind, DecisionKind::Priority);
    assert_eq!(dec.seat, seat);
    assert_eq!(w.stack_len(), 1, "stack is untouched");
    assert_eq!(w.g.slots[usize::from(c.slot)].status & status::FACE_DOWN, 0);
    assert_eq!(w.pool_total(seat), 0);
    assert_eq!(armed.disarm(), 0);
}

#[test]
fn e_abandoned_payment_rolls_back_face_down_and_pool() {
    let mut w = World::new(13);
    let armed = gx_alloc::check::arm();
    let seat = w.first_priority_seat();
    // WISP costs {G}. Seat has one MIRE (taps for {G}, or for {R} at 1 life),
    // one PEAK (taps only for {R}, keeping the window open while stuck), and
    // a GROVE tapped beforehand for {R} so the pool already holds 1 mana.
    let c = w.put_face_down(WISP, seat, MANIFEST);
    let grove = w.create_in(MIRE, seat, zone::battlefield(4));
    let life = w.g.seats[usize::from(seat)].life;
    let _peak = w.create_in(PEAK, seat, zone::battlefield(4));
    let floating = w.create_in(GROVE, seat, zone::battlefield(4));
    let dec = w.main1_for(seat);
    let dec = w.pick(&dec, code(class::MANA, activate::operand(floating.slot, 1)));
    assert_eq!(w.pool_total(seat), 1);
    let act = turn_up_code(c.slot);
    assert!(
        w.legal(&dec).contains(&act),
        "potential pays {{G}}, so turn-face-up must list"
    );
    // Picking turn-face-up opens the mana window (pool has only {R}).
    let win = w.pick(&dec, act);
    assert_eq!(win.kind, DecisionKind::Choose);
    assert_eq!(win.seat, seat);
    // MIRE for {R} would lose the payment, and the window lists no such ability (the engine's design); here its
    // tap and the life happen all the same, and nothing is left that makes {G}.
    let tap_r = code(class::MANA, activate::operand(grove.slot, 1));
    assert!(!w.legal(&win).contains(&tap_r), "it loses the payment");
    let stuck = w.tapped_for_life(grove);
    assert_eq!(stuck.kind, DecisionKind::Choose);
    let abandon = code(class::DONE, ABANDON);
    assert!(
        w.legal(&stuck).contains(&abandon),
        "stuck mana window must offer ABANDON"
    );
    let after = w.pick(&stuck, abandon);
    assert_eq!(after.kind, DecisionKind::Priority);
    assert_eq!(after.seat, seat);
    assert_ne!(
        w.g.slots[usize::from(c.slot)].status & status::FACE_DOWN,
        0,
        "abandoned payment leaves permanent face down"
    );
    assert_eq!(
        w.g.slots[usize::from(grove.slot)].status & status::TAPPED,
        0,
        "abandoned payment untaps mana source"
    );
    assert_eq!(
        w.pool_total(seat),
        1,
        "abandoned payment restores pool to original {{R}}"
    );
    assert_eq!(
        w.g.seats[usize::from(seat)].life,
        life,
        "abandoned payment restores the life the mana ability cost"
    );
    assert_eq!(w.log.count(K::TurnFaceUp), 0, "no TurnFaceUp emitted");
    assert_eq!(armed.disarm(), 0);
}

#[test]
fn f_turn_face_up_trigger_watcher_triggers() {
    let mut w = World::new(14);
    let armed = gx_alloc::check::arm();
    let seat = w.first_priority_seat();
    let _watcher = w.create_in(WATCHER, seat, zone::battlefield(4));
    let c = w.put_face_down(WISP, seat, MANIFEST);
    let g1 = w.create_in(GROVE, seat, zone::battlefield(4));
    let dec = w.main1_for(seat);
    let dec = w.pick(&dec, code(class::MANA, activate::operand(g1.slot, 0)));
    let life_before = w.g.seats[usize::from(seat)].life;
    // Turning face up emits TurnFaceUp; CR 708.8 watcher triggers and goes onto
    // the stack during CR 117.5 before seat gets priority again.
    let mut dec = w.pick(&dec, turn_up_code(c.slot));
    assert_eq!(dec.kind, DecisionKind::Priority);
    assert_eq!(dec.seat, seat);
    assert_eq!(w.stack_len(), 1, "CR 708.8: TurnFaceUp watcher triggered");
    // Pass around all 4 seats so the trigger resolves and gains 3 life.
    for _ in 0..4 {
        dec = w.pick(&dec, code(class::PASS, 0));
    }
    assert_eq!(w.stack_len(), 0);
    assert_eq!(w.g.seats[usize::from(seat)].life, life_before + 3);
    assert_eq!(armed.disarm(), 0);
}

#[test]
fn g_canonical_legal_order_stays_ascending_by_slot() {
    let mut w = World::new(15);
    let armed = gx_alloc::check::arm();
    let seat = w.first_priority_seat();
    // Interleave slots: face-down permanent, land in hand, face-down permanent, land in hand.
    let fd1 = w.put_face_down(WISP, seat, MANIFEST);
    let land1 = w.create_in(GROVE, seat, zone::hand(usize::from(seat)));
    let fd2 = w.put_face_down(WISP, seat, MANIFEST);
    let land2 = w.create_in(GROVE, seat, zone::hand(usize::from(seat)));
    let g1 = w.create_in(GROVE, seat, zone::battlefield(4));
    assert!(fd1.slot < land1.slot);
    assert!(land1.slot < fd2.slot);
    assert!(fd2.slot < land2.slot);
    let dec = w.main1_for(seat);
    let dec = w.pick(&dec, code(class::MANA, activate::operand(g1.slot, 0)));
    let list = w.legal(&dec);
    let want = [
        turn_up_code(fd1.slot),
        code(class::SPECIAL, land::operand(land1.slot, 0)),
        turn_up_code(fd2.slot),
        code(class::SPECIAL, land::operand(land2.slot, 0)),
    ];
    let mut pos = 0usize;
    for &c in list {
        if legal::class_of(c) == class::SPECIAL {
            assert_eq!(c, want[pos], "SPECIAL codes must ascend by slot");
            pos += 1;
        }
    }
    assert_eq!(pos, want.len());
    for pair in list.windows(2) {
        assert!(
            pair[0] < pair[1],
            "legal list not strictly ascending: {pair:#x?}"
        );
    }
    let (count, disorder) = w.check_order(&dec);
    assert_eq!(count, u32::from(dec.count));
    assert_eq!(disorder, 0, "canonical order disorder must be 0");
    assert_eq!(armed.disarm(), 0);
}
