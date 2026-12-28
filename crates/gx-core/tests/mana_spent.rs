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
use gx_view::ce::part::features::Features;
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
    fn features(&self) -> Features {
        Features { triggers: true, ..Features::NONE }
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

/// The used link rows of `owner`.
fn rows_of(w: &W, owner: u32) -> usize {
    gx_core::marks::used_rows(&w.g.links_free, w.g.links.len())
        .filter(|&i| w.g.links[i].owner == owner)
        .count()
}

fn used(w: &W) -> usize {
    gx_core::marks::used_rows(&w.g.links_free, w.g.links.len()).count()
}

/// Casts a creature spell paid with four mana; returns the permanent's
/// `ObjRef` and the owner of the spell's own (now gone) spend record.
fn cast_creature(w: &mut W) -> (u32, u32) {
    let sl = w.put_card(4, zone::hand(0), 0);
    w.add_mana(0, 0, mana::GENERIC, 1);
    w.add_mana(0, 1, mana::GENERIC, 3);
    w.cast_and_resolve(sl);
    let now = gx_state::store::ObjRef {
        slot: sl as u16,
        incarnation: w.g.slots[sl].incarnation,
    }
    .to_u32();
    let spell = gx_core::marks::used_rows(&w.g.links_free, w.g.links.len())
        .map(|i| w.g.links[i].owner)
        .find(|&o| o != now)
        .expect("the spell's own spend record");
    (now, spell)
}

fn sweep(w: &mut W) {
    w.cx(|cx| gx_core::control::activate::clear_turn_marks(cx).unwrap());
}

/// CR 400.7: when a turn begins the spend record of a spell that is gone is
/// freed, the one of the permanent it became stays.
#[test]
fn the_turn_sweep_frees_a_gone_spells_spend_record_only() {
    let (mut w, _) = W::start(Book::new(q::ANY, q::ANY), 13);
    let (now, spell) = cast_creature(&mut w);
    assert_eq!(rows_of(&w, now), 1, "carried to the permanent");
    assert!(rows_of(&w, spell) > 0, "the spell's own row is still there");
    sweep(&mut w);
    assert_eq!(rows_of(&w, now), 1, "the live permanent keeps its record");
    assert_eq!(rows_of(&w, spell), 0, "the spell's row is freed");
}

/// CR 603.7c, 608.2h: a delayed trigger that names the gone spell may read
/// the mana spent on it on a later turn, so the row stays until the record
/// ends.
#[test]
fn a_delayed_trigger_of_a_gone_spell_still_reads_the_mana_spent_next_turn() {
    let (mut w, _) = W::start(Book::new(q::ANY, q::ANY), 13);
    let (_, spell) = cast_creature(&mut w);
    let before = rows_of(&w, spell);
    assert!(before > 0);
    let mut d = w.g.delayed[0];
    d.source = spell;
    w.g.delayed[0] = d;
    w.g.delayed_free[0] &= !1;
    sweep(&mut w);
    assert_eq!(rows_of(&w, spell), before, "kept while the record waits");
    w.g.delayed_free[0] |= 1;
    sweep(&mut w);
    assert_eq!(rows_of(&w, spell), 0, "freed once the record has ended");
}

/// CR 603.10a: a dies trigger reads the mana spent on the permanent that
/// just left; nothing frees the row before a turn begins.
#[test]
fn a_dies_trigger_reads_the_mana_spent_on_the_dead_permanent() {
    let (mut w, _) = W::start(Book::new(q::ANY, q::ANY), 13);
    let (now, _) = cast_creature(&mut w);
    w.cx(|cx| {
        let b = cx.batch().unwrap();
        let ev = Event::zone_move(
            b,
            now,
            pack_dest(zone::graveyard(0), Pos::Top),
            Cause::Destroy,
        );
        cx.emit_with(&ev, &[]).unwrap();
    });
    assert_eq!(rows_of(&w, now), 1, "the row stays after the move");
}

/// CR 734.1: undoing over a turn start brings the swept rows back.
#[test]
fn an_undo_over_the_turn_start_brings_the_rows_back() {
    let (mut w, _) = W::start(Book::new(q::ANY, q::ANY), 13);
    let (_, spell) = cast_creature(&mut w);
    let before = w.g.clone();
    let rows = used(&w);
    let m = gx_state::event::open_mark::<Undo, (), S>(&mut w.g, &()).unwrap();
    sweep(&mut w);
    assert!(used(&w) < rows, "the sweep freed rows");
    gx_state::event::rollback::<Undo, (), S>(&mut w.g, &mut w.d, &mut (), m, &mut [], &[])
        .unwrap();
    assert_eq!(used(&w), rows);
    assert!(rows_of(&w, spell) > 0);
    assert!(*w.g == *before, "byte-equal after the undo");
}

// The marks that last as long as their object. Each is set by hand on a card
// in a zone and the turn sweep is run: it keeps the row while the object is
// that one and frees it once the object is gone (CR 400.7).

/// The reference to the object now in `sl`.
fn obj(w: &W, sl: usize) -> u32 {
    gx_state::store::ObjRef {
        slot: sl as u16,
        incarnation: w.g.slots[sl].incarnation,
    }
    .to_u32()
}

fn mark(w: &mut W, owner: u32, link: u16, value: u16) {
    w.cx(|cx| {
        let b = cx.batch().unwrap();
        let ev = Event::new(K::LinkSet, b)
            .with_a(owner)
            .with_b(u32::from(link) | u32::from(value) << 16);
        cx.emit_with(&ev, &[]).unwrap();
    });
}

fn leave(w: &mut W, sl: usize, dest: u8) {
    let o = obj(w, sl);
    w.cx(|cx| {
        let b = cx.batch().unwrap();
        let ev = Event::zone_move(b, o, pack_dest(dest, Pos::Top), Cause::Destroy);
        cx.emit_with(&ev, &[]).unwrap();
    });
}

/// The four marks of a permanent or its copy that no reader finds again once
/// the object is gone: the chosen size (read by `chars` for a permanent), an alternative cost's
/// haste (`ce::riot` needs the incarnation to match), the
/// mana rider (read as the spell enters) and the prepared copy's tag (read for
/// a copy in exile).
#[test]
fn the_sweep_frees_an_object_mark_of_a_gone_object_and_keeps_a_live_ones() {
    use gx_core::marks::link;
    let marks = [
        link::CHOSEN_SIZE,
        link::ALT_HASTE,
        link::MANA_RIDER,
        link::PREPARED_COPY,
    ];
    let (mut w, _) = W::start(Book::new(q::ANY, q::ANY), 13);
    let sl = w.put_card(4, zone::battlefield(4), 0);
    let o = obj(&w, sl);
    for &l in &marks {
        mark(&mut w, o, l, 1);
    }
    let base = used(&w);
    sweep(&mut w);
    assert_eq!(rows_of(&w, o), marks.len(), "a live object keeps its marks");
    assert_eq!(used(&w), base);
    leave(&mut w, sl, zone::graveyard(0));
    assert_eq!(rows_of(&w, o), marks.len(), "nothing frees them before a turn");
    sweep(&mut w);
    assert_eq!(rows_of(&w, o), 0, "the sweep frees the gone object's marks");
}

/// CR 702.35a, 701.9a: the madness mark of a card in exile (value 0) says that it was discarded this
/// turn, and only that question reads it later (`act::tally::arrived`). Its trigger, and that of a card
/// with rebound (702.88a, the seat + 1), read the row of the batch that wrote it. So the sweep frees the
/// mark of a card that stayed in exile, whatever its value.
#[test]
fn a_madness_or_rebound_mark_ends_with_its_turn_though_its_card_stays_in_exile() {
    use gx_core::marks::link;
    for value in [0, 1] {
        let (mut w, _) = W::start(Book::new(q::ANY, q::ANY), 13);
        let sl = w.put_card(4, zone::exile(4), 0);
        let o = obj(&w, sl);
        mark(&mut w, o, link::MADNESS, value);
        assert_eq!(rows_of(&w, o), 1, "kept until the turn ends");
        sweep(&mut w);
        assert_eq!(rows_of(&w, o), 0, "another turn has begun");
        assert_eq!(obj(&w, sl), o, "the card is still there");
    }
}

/// A foretold, plotted or warped card is freed by the exile permit sweep, not
/// the object rule: its card is live in exile and its mark means something
/// there; it goes once the card is another object (CR 400.7, 702.143a,
/// 702.170d, 702.185a).
#[test]
fn a_foretold_plotted_or_warped_mark_ends_when_its_card_leaves_exile() {
    use gx_core::marks::link;
    let (mut w, _) = W::start(Book::new(q::ANY, q::ANY), 13);
    let sl = w.put_card(4, zone::exile(4), 0);
    let o = obj(&w, sl);
    let turn = w.g.turn_plan.turn_no as u16;
    for l in [link::FORETOLD, link::PLOTTED, link::WARPED] {
        mark(&mut w, o, l, (turn << 3) & 0x1FFF);
    }
    sweep(&mut w);
    assert_eq!(rows_of(&w, o), 3, "kept while the card waits in exile");
    leave(&mut w, sl, zone::hand(0));
    sweep(&mut w);
    assert_eq!(rows_of(&w, o), 0, "freed once the card is a new object");
}
