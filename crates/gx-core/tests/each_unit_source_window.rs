//! A mana ability that gives its source up and adds units each of a colour picked as it resolves
//! ("add two mana in any combination of colours"), with or without a mana cost of its own, in the
//! payment window (CR 106.1, 601.2g, 601.2h, 605.3a; #6240). The listing counts it through the
//! potential's flexible units, so the window must offer it once the pool pays its cost, and a
//! window that lists no source still offers abandon: a payment decision always has an option.
//! Invented cards only; zero allocations while the game runs.

gx_alloc::install!();

use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, game, step};
use gx_core::legal::{self, class, class_of};
use gx_prog::op::{OPTION_BASE, assemble, d02_ir_program_filters::Op};
use gx_prog::spell::{Ability, GENERIC, Leg, Spell, leg, mana_bit};
use gx_state::event::{Event, mana};
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_state::{journal::Undo, rng::Xoshiro256, scratch::n4::Scratch, store::n4};
use gx_view::ce::part::{Face, Program, features::Features};

const SPELL: u16 = 1; // instant costing `Book.2` white pips
const BLOOM: u16 = 2; // enchantment: "Sacrifice this: Add {G}{G}"
const PRISM: u16 = 3; // artifact: "{2}, {T}, sacrifice this: Add two mana in any combination of colours"
const CHARM: u16 = 4; // artifact: "Sacrifice this: Add two mana in any combination of colours"

const fn unit(ty: u8, n: u8) -> u32 {
    mana::word(mana::key(0, ty, mana::GENERIC), n)
}
const GREEN: [u32; 1] = [unit(4, 2)];
/// One unit of each colour, W U B R G, as the compiler lays them out.
const FIVE: [u32; 5] = [unit(0, 1), unit(1, 1), unit(2, 1), unit(3, 1), unit(4, 1)];
/// `DONE`'s abandon operand (`control::pay::ABANDON`).
const ABANDON: u32 = 1;
const EACH_OPS: usize = 2 * 18 + 1;

const SELF: [Leg; 1] = [Leg { kind: leg::SACRIFICE_SELF, n: 1, filter: gx_prog::filter::Filter::ANY }];

/// `n` choices of one unit among the five colours, each a `CHOOSE_VALUE` then a chain of
/// tests and jumps with one `ADD_MANA` per colour (`gx-compile::routine::mana`'s layout).
fn each_text(n: usize) -> String {
    let mut out = Vec::new();
    for _ in 0..n {
        out.push(format!("CHOOSE_VALUE r0, #{}, ctx.controller", OPTION_BASE + 5));
        let end = out.len() + 4 * 4 + 1;
        for i in 0..5 {
            if i < 4 {
                let next = out.len() + 4;
                out.push(format!("EQ r1, r0, #{i}"));
                out.push(format!("JUMP_IF_NOT r1, #{next}"));
                out.push(format!("ADD_MANA ctx.controller, k{i}"));
                out.push(format!("JUMP #{end}"));
            } else {
                out.push(format!("ADD_MANA ctx.controller, k{i}"));
            }
        }
    }
    out.push("RET".into());
    out.join("\n")
}

/// The two routines and the spell's white pips.
struct Book([Op; 2], [Op; EACH_OPS], u8);
impl Book {
    fn new(white: u8) -> Self {
        let (mut add, mut each) = ([Op::ZERO; 2], [Op::ZERO; EACH_OPS]);
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
        assemble(&each_text(2), &mut each).unwrap();
        Self(add, each, white)
    }
}
impl Program for Book {
    fn face(&self, c: u16, _: u8) -> Face {
        let mut f = Face::default();
        f.types = match c {
            BLOOM => gx_compile::layout::types::ENCHANTMENT,
            PRISM | CHARM => gx_compile::layout::types::ARTIFACT,
            _ => return f,
        };
        f.name = u32::from(c);
        f
    }
    fn spell(&self, c: u16, _: u8) -> Option<Spell<'_>> {
        let mut s = (c == SPELL).then_some(Spell::EMPTY)?;
        s.cost[0] = self.2;
        (s.ops, s.regs, s.routine) = (&self.0[1..], 1, SPELL);
        Some(s)
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        if i != 0 || !(BLOOM..=CHARM).contains(&card) {
            return None;
        }
        let mut a = Ability::default();
        (a.mana, a.costs, a.effect.routine) = (mana_bit(false, true, false, false), &SELF, 100 + card);
        if card == BLOOM {
            (a.effect.ops, a.effect.consts) = (&self.0, &GREEN);
        } else {
            (a.effect.ops, a.effect.consts, a.effect.regs) = (&self.1, &FIVE, 2);
        }
        if card == PRISM {
            (a.tap, a.cost[GENERIC]) = (true, 2);
        }
        Some(a)
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        self.spell(r, 0)
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        self.ability(r.checked_sub(100)?, 0, 0)
    }
    fn features(&self) -> Features {
        Features::NONE
    }
}

type St = n4::Store;

#[derive(Debug, PartialEq, Eq)]
enum End {
    /// The cast is not listed.
    Unlisted,
    /// The spell is on the stack.
    Cast,
    /// The window offered abandon first, and it was taken.
    Abandoned,
    /// A decision with no option.
    Bare,
}

/// The first seat to get priority, with `cards` on the battlefield and the spell in hand, casts
/// it, answering each decision with its first option (a source, the first colour, `DONE`).
fn cast(cards: &[u16], white: u8) -> End {
    run(cards, white, None)
}

/// [`cast`], with the seat's `cards[k]` put into its graveyard by `gone = Some(k)` once the
/// first window is posed: the window then lists what is left.
fn run(cards: &[u16], white: u8, gone: Option<usize>) -> End {
    let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(n4::Derived::ZERO));
    let x = &mut *Box::new(Scratch::ZERO);
    let book = Book::new(white);
    let decks = [&[SPELL; 20][..]; 4];
    g.set_rng(&Xoshiro256::from_seed(5));
    let (mut src, mut log) = (StoreRng, ());
    let mut env = Env::new(&mut src, &book, x);
    let mut objs = [[None::<ObjRef>; 4]; 4];
    {
        let mut cx = Ctx::<Undo, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
        let setup = game::Setup { decks: &decks, life: 20, format: 0 };
        game::start(&mut cx, &setup).unwrap();
        let bf = pack_dest(zone::battlefield(4), Pos::Bottom);
        for s in 0..4u32 {
            for (k, &card) in cards.iter().enumerate() {
                let (b, id) = (cx.batch().unwrap(), 300 + 32 * s + k as u32);
                let ev = Event::zone_move(b, id, bf, Cause::Create).with_b(u32::from(card));
                let o = cx.emit_with(&ev, &[]).unwrap();
                cx.g.slots[usize::from(o.slot)].set_controller(s as u8);
                objs[s as usize][k] = Some(o);
            }
        }
    }
    let armed = gx_alloc::check::arm();
    let mut o = step::<Undo, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env).unwrap();
    let dec = |o: &Outcome| -> Decision {
        let Outcome::Decision(d) = o else { panic!("{o:?}") };
        *d
    };
    let first = loop {
        let p = dec(&o);
        if p.kind == DecisionKind::Priority {
            break p;
        }
        o = apply::<Undo, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env, p.tag, 0).unwrap();
    };
    let code = |g: &mut St, d: &mut n4::Derived, env: &mut Env<'_, StoreRng>, p: &Decision, i: u16| {
        let mut log = ();
        let mut cx = Ctx::<Undo, (), St, StoreRng>::new(g, d, &mut log, env);
        let f = cx.frame(p.frame).unwrap();
        legal::nth(&mut cx, f, p.kind, i.into()).unwrap()
    };
    let at = (0..first.count).find(|&i| class_of(code(&mut g, &mut d, &mut env, &first, i)) == class::CAST);
    let end = match at {
        None => End::Unlisted,
        Some(i) => {
            o = apply::<Undo, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env, first.tag, i).unwrap();
            let (mut end, mut first_window) = (End::Bare, true);
            for _ in 0..16 {
                let p = dec(&o);
                if p.kind == DecisionKind::Priority {
                    let on = g.zones[zone::stack(4) as usize].len;
                    end = if on == 1 { End::Cast } else { End::Abandoned };
                    break;
                }
                if let Some(o) = gone.and_then(|k| objs[usize::from(p.seat)][k]).filter(|_| first_window) {
                    let mut log = ();
                    let mut cx = Ctx::<Undo, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
                    let to = pack_dest(zone::graveyard(usize::from(p.seat)), Pos::Top);
                    let b = cx.batch().unwrap();
                    cx.emit_with(&Event::zone_move(b, o.to_u32(), to, Cause::Effect), &[]).unwrap();
                    let (f, mut out) = (cx.frame(p.frame).unwrap(), [0u32; 4]);
                    let mut sink = legal::Sink::all(&mut out);
                    legal::enumerate(&mut cx, f, p.kind, &mut sink);
                    let n = sink.count() as usize;
                    if out[..n] != [legal::code(class::DONE, ABANDON)] {
                        return End::Bare;
                    }
                }
                first_window = false;
                if p.count == 0 {
                    break;
                }
                o = apply::<Undo, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env, p.tag, 0).unwrap();
            }
            end
        }
    };
    assert_eq!(armed.disarm(), 0);
    end
}

/// CR 601.2g, 605.3a: sacrificing the enchantment makes {G}{G}, which pays the artifact's {2},
/// and the artifact's two units of any colour pay {W}{W}: the cast is listed and the window
/// offers the artifact once the pool holds its cost. Without the enchantment, or with a third
/// pip to pay, it is not listed.
#[test]
fn a_mana_costed_each_unit_source_is_offered_once_its_cost_is_in_the_pool() {
    assert_eq!(cast(&[BLOOM, PRISM], 2), End::Cast);
    assert_eq!(cast(&[PRISM], 2), End::Unlisted);
    assert_eq!(cast(&[BLOOM], 2), End::Unlisted);
    assert_eq!(cast(&[BLOOM, PRISM], 3), End::Unlisted);
}

/// CR 106.1, 605.3a: a cost-free source that sacrifices itself for two units of any colour pays
/// {W}{W} alone; three pips are not listed.
#[test]
fn a_free_each_unit_source_is_offered_when_it_alone_pays() {
    assert_eq!(cast(&[CHARM], 2), End::Cast);
    assert_eq!(cast(&[CHARM], 3), End::Unlisted);
    assert_eq!(cast(&[BLOOM, CHARM], 2), End::Cast);
}

/// A window the pool cannot pay whose sources are gone once it is posed (the artifact that
/// alone pays {W}{W} leaves; the enchantment's {G}{G} cannot) lists abandon, not nothing: a
/// payment decision always has an option, and taking it rolls the cast back (CR 601.2h, 734.1).
#[test]
fn a_window_that_lists_no_source_offers_abandon() {
    assert_eq!(run(&[BLOOM, CHARM], 2, Some(1)), End::Abandoned);
}
