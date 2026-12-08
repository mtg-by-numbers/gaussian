//! Mana spent to cast a spell (`gx-core::mana::spent`; CR 601.2h, 207.2c,
//! 105.4, 400.7): exact per-colour counts, distinct colours, maximum per
//! colour, snow mana, colourless vs coloured, carrying from stack to
//! battlefield, entering counter counts, and cast-trigger intervening "if".

gx_alloc::install!();

use gx_compile::layout::types::{CREATURE, INSTANT};
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::step::id as step_id;
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, cast, step};
use gx_core::legal::{self, class, code};
use gx_prog::enter::{Entry, counted};
use gx_prog::filter::{Filter, cmp, mana_spent as q, prop};
use gx_prog::op::{assemble, d02_ir_program_filters::Op};
use gx_prog::spell::{Cond, On, Pips, Spell, Timing, Trigger, cond, mana_spent as cond_ms};
use gx_state::event::{Event, EventKind as K, mana};
use gx_state::facts;
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Program};
use gx_view::sba_cand::counter;

type S = n4::Store;
type D = n4::Derived;
type C<'a, 'e> = Ctx<'a, 'e, Undo, (), S, StoreRng>;

const DECK: [u16; 20] = [1; 20];

fn asm(text: &str) -> Vec<Op> {
    let mut buf = [Op::ZERO; 16];
    let n = assemble(text, &mut buf).expect("valid ops");
    buf[..n].to_vec()
}

/// Spell routine that queries `GET #MANA_SPENT` with `arg` and makes its
/// controller lose that much life, so the test reads the exact value directly.
fn lose_spent_ops(arg: u8) -> Vec<Op> {
    let imm = u16::from(prop::MANA_SPENT) | (u16::from(arg) << 8);
    asm(&format!(
        "GET r0, ctx.self, #{imm}\nLOSE_LIFE ctx.controller, r0\nRET"
    ))
}

struct Book {
    ops_2: Vec<Op>,
    ops_3: Vec<Op>,
    ret_op: Vec<Op>,
    trig_ops: Vec<Op>,
}

impl Book {
    fn new(arg_2: u8, arg_3: u8) -> Self {
        Self {
            ops_2: lose_spent_ops(arg_2),
            ops_3: lose_spent_ops(arg_3),
            ret_op: asm("RET"),
            trig_ops: asm("GAIN_LIFE ctx.controller, #5\nRET"),
        }
    }
    fn cast_trig(&self) -> Trigger<'_> {
        Trigger {
            on: On::Cast,
            seat: gx_prog::spell::seat::ANY,
            this: 0,
            filter: Filter::ANY,
            effect: Spell {
                timing: Timing::Instant,
                ops: &self.trig_ops,
                regs: 1,
                routine: 90,
                ..Spell::EMPTY
            },
        }
    }
}

impl Program for Book {
    fn has_mana_spent(&self) -> bool {
        true
    }
    fn has_entries(&self) -> bool {
        true
    }
    fn has_triggers(&self) -> bool {
        true
    }
    fn face(&self, c: u16, _: u8) -> Face {
        let (types, p, t) = match c {
            2 | 3 => (INSTANT, 0, 0),
            4 => (CREATURE, 1, 1),
            5 => (CREATURE, 2, 2),
            _ => (0, 0, 0),
        };
        Face {
            types,
            power: p,
            toughness: t,
            ..Face::default()
        }
    }
    fn spell(&self, c: u16, f: u8) -> Option<Spell<'_>> {
        if f != 0 {
            return None;
        }
        let (cost, ops, regs): (Pips, &[Op], u8) = match c {
            2 => ([0, 0, 0, 1, 0, 0, 0, 3], &self.ops_2, 1),
            3 => ([0, 0, 0, 0, 0, 0, 0, 3], &self.ops_3, 1),
            4 => ([0, 0, 0, 0, 0, 0, 0, 4], &self.ret_op, 1),
            5 => ([0, 0, 0, 0, 0, 0, 0, 1], &self.ret_op, 1),
            _ => return None,
        };
        Some(Spell {
            cost,
            timing: Timing::Instant,
            ops,
            regs,
            routine: 60 + c,
            ..Spell::EMPTY
        })
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        self.spell(r.checked_sub(60)?, 0)
    }
    fn entry(&self, c: u16, f: u8) -> Entry {
        if c == 4 && f == 0 {
            let mut e = Entry::NONE;
            e.counters[0] = (counter::PLUS_ONE, 0);
            e.conds[1] = Cond {
                kind: cond::COUNT,
                filter: Filter::ANY,
                cmp: counted::MANA_SPENT,
                value: i16::from(q::COLOURS),
            };
            e
        } else {
            Entry::NONE
        }
    }
    fn trigger(&self, c: u16, f: u8, i: u8) -> Option<Trigger<'_>> {
        (c == 5 && f == 0 && i == 0).then(|| self.cast_trig())
    }
    fn trigger_by_routine(&self, r: u16) -> Option<Trigger<'_>> {
        (r == 90).then(|| self.cast_trig())
    }
    fn trigger_cond(&self, r: u16) -> Cond {
        if r == 90 {
            cond_ms(u16::from(q::ANY) | q::EVENT_SUBJECT, cmp::GE, 4)
        } else {
            Cond::NONE
        }
    }
}

struct W {
    g: Box<S>,
    d: Box<D>,
    x: Box<Scratch>,
    b: Book,
}

impl W {
    fn start(book: Book, seed: u64) -> (Self, Decision) {
        let mut w = Self {
            g: Box::new(S::EMPTY),
            d: Box::new(D::ZERO),
            x: Box::new(Scratch::ZERO),
            b: book,
        };
        w.g.set_rng(&Xoshiro256::from_seed(seed));
        let dk: [&[u16]; 4] = [&DECK; 4];
        let setup = Setup {
            decks: &dk,
            life: 40,
            format: 0,
        };
        w.cx(|c| game::start_with(c, &setup, Options { autopay: true }).unwrap());
        let d = w.main1(0);
        (w, d)
    }

    fn cx<T>(&mut self, f: impl FnOnce(&mut C<'_, '_>) -> T) -> T {
        let (mut r, mut l) = (StoreRng, ());
        let mut e = Env::new(&mut r, &self.b, &mut *self.x);
        f(&mut Ctx::new(&mut *self.g, &mut *self.d, &mut l, &mut e))
    }

    fn run(&mut self, act: Option<(&Decision, u16)>) -> Decision {
        let mut r = StoreRng;
        let mut e = Env::new(&mut r, &self.b, &mut *self.x);
        let o = match act {
            Some((d, i)) => {
                apply::<Undo, (), _, _>(&mut *self.g, &mut *self.d, &mut (), &mut e, d.tag, i)
            }
            None => step::<Undo, (), _, _>(&mut *self.g, &mut *self.d, &mut (), &mut e),
        };
        let Outcome::Decision(d) = o.unwrap() else {
            panic!("game ended unexpectedly")
        };
        d
    }

    fn pick(&mut self, d: &Decision, want: u32) -> Decision {
        let listed: Vec<u32> = (0..d.count)
            .map(|i| {
                self.cx(|c| {
                    let f = c.frame(d.frame).unwrap();
                    legal::nth(c, f, d.kind, u32::from(i)).unwrap()
                })
            })
            .collect();
        let i = listed
            .iter()
            .position(|&x| x == want)
            .unwrap_or_else(|| panic!("want {want:#x} not in {listed:#x?} (kind={:?})", d.kind));
        self.run(Some((d, i as u16)))
    }

    fn main1(&mut self, seat: u8) -> Decision {
        let (mut d, sk) = (self.run(None), zone::stack(4) as usize);
        while (
            d.kind,
            self.g.turn_plan.cursor,
            self.g.turn_plan.active,
            d.seat,
            self.g.zones[sk].len,
        ) != (DecisionKind::Priority, step_id::MAIN1, seat, seat, 0)
        {
            d = self.run(Some((&d, 0)));
        }
        d
    }

    fn add_mana(&mut self, seat: u8, ty: u8, attr: u8, n: u8) {
        self.cx(|cx| {
            let b = cx.batch().unwrap();
            let w = mana::word(mana::key(0, ty, attr), n);
            let ev = Event::new(K::AddMana, b).with_seat(seat).with_c(w);
            cx.emit_with(&ev, &[]).unwrap();
        });
    }

    fn put_card(&mut self, card: u16, dest: u8, seat: u8) -> usize {
        self.cx(|cx| {
            let b = cx.batch().unwrap();
            let sl = (0..cx.g.slots.len())
                .find(|&i| cx.g.slots[i].zone == zone::NONE)
                .expect("free slot");
            let ev = Event::zone_move(b, sl as u32, pack_dest(dest, Pos::Top), Cause::Create)
                .with_b(u32::from(card) | (u32::from(seat) << 24));
            cx.emit_with(&ev, &[]).unwrap().slot as usize
        })
    }

    fn cast_and_resolve(&mut self, sl: usize) {
        self.g.control.flags = 0;
        let d = self.run(None);
        let mut d = self.pick(&d, code(class::CAST, cast::operand(sl as u16, 0, 0)));
        let sk = zone::stack(4) as usize;
        loop {
            if d.kind == DecisionKind::Priority && d.seat == 0 && self.g.zones[sk].len == 0 {
                return;
            }
            d = self.run(Some((&d, 0)));
        }
    }
}

/// CR 601.2h, 207.2c: paying {3}{R} with {G}{G}{G}{R} sets 3 green and 1 red,
/// NOT 3 red — the shared adamant bit in `facts::SPENT` never fools red count.
#[test]
fn red_count_is_not_fooled_by_three_green_mana() {
    for (arg, want_loss) in [
        (1 << 3, 1),        // Red: 1 (not 3!)
        (1 << 4, 3),        // Green: 3
        (q::MAX_COLOUR, 3), // Max single colour: 3
        (q::COLOURS, 2),    // Distinct colours: 2 (R, G)
        (q::ANY, 4),        // Total mana spent: 4
    ] {
        let (mut w, _) = W::start(Book::new(arg, q::ANY), 9);
        let sl = w.put_card(2, zone::hand(0), 0);
        w.add_mana(0, 4, mana::GENERIC, 3); // 3 Green
        w.add_mana(0, 3, mana::GENERIC, 1); // 1 Red
        w.cast_and_resolve(sl);
        assert_eq!(
            40 - w.g.seats[0].life,
            want_loss,
            "query arg={arg:#x} should report {want_loss}"
        );
    }
}

/// CR 601.2h, 105.4, 107.4h: snow mana, colourless vs coloured, and distinct
/// colours ignore colourless mana.
#[test]
fn snow_and_colourless_mana_counted_accurately() {
    for (arg, want_loss) in [
        (q::ANY | q::SNOW, 2), // 1 snow Red + 1 snow Colourless
        (q::COLOURLESS, 2),    // 2 Colourless
        (q::COLOURED, 1),      // 1 Red
        (q::COLOURS, 1),       // 1 distinct colour (Red; Colourless is not a colour)
        (q::ANY, 3),           // 3 total
    ] {
        let (mut w, _) = W::start(Book::new(q::ANY, arg), 11);
        let sl = w.put_card(3, zone::hand(0), 0);
        w.add_mana(0, 3, mana::GENERIC | mana::SNOW, 1); // 1 snow Red
        w.add_mana(0, 5, mana::GENERIC | mana::SNOW, 1); // 1 snow Colourless
        w.add_mana(0, 5, mana::GENERIC, 1); // 1 plain Colourless
        w.cast_and_resolve(sl);
        assert_eq!(
            40 - w.g.seats[0].life,
            want_loss,
            "query arg={arg:#x} should report {want_loss}"
        );
    }
}

/// CR 601.2h, 702.44c, 603.4: a permanent spell carries its spend record from
/// stack to battlefield and enters with counters per colour spent; a permanent
/// put onto the battlefield without being cast gets 0 counters; and a cast
/// trigger's intervening "if" fires only when >= 4 mana was spent.
#[test]
fn permanent_carries_spent_and_cast_trigger_checks_event_subject() {
    let (mut w, _) = W::start(Book::new(q::ANY, q::ANY), 13);

    let _watcher = w.put_card(5, zone::battlefield(4), 0);
    let uncast = w.put_card(4, zone::battlefield(4), 0);
    assert_eq!(
        counter::counters_in(&w.g.counter_spill, &w.g.slots[uncast], counter::PLUS_ONE),
        0,
        "uncast permanent gets 0 sunburst counters"
    );

    // Cast card 3 ({3}) -> only 3 mana spent, watcher does NOT trigger (card 3
    // itself makes p0 lose 3 life, 40 -> 37).
    let small = w.put_card(3, zone::hand(0), 0);
    w.add_mana(0, 3, mana::GENERIC, 3);
    w.cast_and_resolve(small);
    assert_eq!(
        w.g.seats[0].life, 37,
        "3-mana spell does not fire >=4 trigger"
    );

    // Cast card 4 ({4}) with {W}{U}{B}{C} -> enters with 3 +1/+1 counters,
    // carries facts::SPENT = W|U|B (0b00111), AND watcher triggers (+5 life, 37 -> 42).
    let big = w.put_card(4, zone::hand(0), 0);
    w.add_mana(0, 0, mana::GENERIC, 1); // W
    w.add_mana(0, 1, mana::GENERIC, 1); // U
    w.add_mana(0, 2, mana::GENERIC, 1); // B
    w.add_mana(0, 5, mana::GENERIC, 1); // C
    w.cast_and_resolve(big);
    assert_eq!(w.g.seats[0].life, 42, "4-mana spell fires >=4 trigger");
    assert_eq!(w.g.slots[big].zone, zone::battlefield(4));
    assert_eq!(
        counter::counters_in(&w.g.counter_spill, &w.g.slots[big], counter::PLUS_ONE),
        3,
        "cast with WUBC enters with 3 counters"
    );
    assert_eq!(
        facts::get(w.g.facts[big], facts::SPENT),
        0b000111,
        "facts::SPENT carried W|U|B to battlefield"
    );
}
