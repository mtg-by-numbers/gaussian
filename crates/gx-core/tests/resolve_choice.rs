//! Resolution that waits on a replacement choice (05 "Resolve"; CR 608.3c,
//! 614.1a, 616.1, 111.1; AUDIT-w6 W6-10, fx5-resolve F7): an Aura spell whose
//! entry meets an optional "enter the battlefield" effect, and a token
//! creation that meets it. The stub permanent is `stub::MAY_ENTER`: it
//! rewrites nothing, so only its choice shows. Every run is armed and
//! allocates nothing.

gx_alloc::install!();

use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Spell, Target, Timing};
use gx_state::event::{EmitStore, Event, EventKind as K, mana};
use gx_state::journal::{FullLog, FullLogError, FullMark, NoJournal};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

const ROUTINE: u16 = 7;
const PERMANENT: [Target; 1] = [Target {
    zones: 1 << 2,
    types: 0,
    players: false,
    filter: gx_prog::filter::Filter::ANY,
}];

/// Every card is the same spell: `{R}{1}` plus an additional `{1}`.
struct Book {
    ops: [Op; 8],
    n: usize,
    targets: &'static [Target],
    timing: Timing,
    /// The face's card types (02-signature bits); 0 is a typeless spell.
    types: u16,
    /// The face's keywords (`chars::kw` bits).
    keywords: u64,
    /// Whether `spell_by_routine` finds the routine; false models a card
    /// with no compiled routine (a stub).
    compiled: bool,
    /// The deck cards' attach profile (`ce::part::attach`): 1 an Aura.
    attach: u8,
}

impl Book {
    fn new(text: &str, targets: &'static [Target]) -> Self {
        let mut ops = [Op::ZERO; 8];
        let n = assemble(text, &mut ops).unwrap() + 1;
        Self {
            ops,
            n,
            targets,
            timing: Timing::Instant,
            types: 0,
            keywords: 0,
            compiled: true,
            attach: 0,
        }
    }
    fn spell(&self) -> Spell<'_> {
        Spell {
            cost: [0, 0, 0, 1, 0, 0, 0, 1],
            additional: [0, 0, 0, 0, 0, 0, 0, 1],
            targets: self.targets,
            timing: self.timing,
            ops: &self.ops[..self.n],
            consts: &[],
            regs: 1,
            routine: ROUTINE,
            ..Spell::EMPTY
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        // A 1/1 when a creature, so no state-based action moves it (704.5f).
        Face {
            types: self.types,
            keywords: self.keywords,
            // Only the deck's cards are Auras: a stub host is not, or an
            // unattached one would go to the graveyard (704.5m).
            attach: if card == DECK[0] { self.attach } else { 0 },
            power: 1,
            toughness: 1,
            ..Face::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell(&self, _: u16, _: u8) -> Option<Spell<'_>> {
        Some(self.spell())
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == ROUTINE && self.compiled).then(|| self.spell())
    }
}

struct NoLog;
impl FullLog for NoLog {
    fn append(&mut self, _: &Event) {}
    fn mark(&self) -> FullMark {
        FullMark::ZERO
    }
    fn check(&self, _: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
    fn restore(&mut self, _: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
}

const DECK: [u16; 20] = [1; 20];

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
}

impl World {
    fn new(book: Book) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book,
        };
        w.g.set_rng(&Xoshiro256::from_seed(3));
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            game::start(
                cx,
                &Setup {
                    decks: &decks,
                    life: 20,
                    format: 0,
                },
            )
            .unwrap();
        });
        w
    }
    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, NoLog, St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = NoLog;
        let mut cx =
            Ctx::<J, NoLog, St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }
    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        step::<J, NoLog, St, StoreRng>(&mut self.g, &mut self.d, &mut NoLog, &mut env).unwrap()
    }
    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<J, NoLog, St, StoreRng>(&mut self.g, &mut self.d, &mut NoLog, &mut env, d.tag, i)
            .unwrap()
    }
    fn add_mana(&mut self, seat: u8) {
        self.with(|cx| {
            let b = cx.batch().unwrap();
            for (ty, n) in [(3u8, 1u8), (5, 2)] {
                let key = mana::key(0, ty, mana::GENERIC);
                let ev = Event::new(K::AddMana, b)
                    .with_seat(seat)
                    .with_c(mana::word(key, n));
                cx.emit_with(&ev, &[]).unwrap();
            }
        });
    }
    fn stack_len(&self) -> usize {
        let z = &self.g.zones[zone::stack(4) as usize];
        z.len as usize
    }
    /// Passes (entry 0) until a priority decision that lists a cast.
    fn until_cast(&mut self) -> Decision {
        let mut o = self.step();
        for _ in 0..2000 {
            let Outcome::Decision(d) = o else {
                panic!("{o:?}")
            };
            if d.kind == DecisionKind::Priority {
                if d.count > 1 {
                    return d;
                }
                for s in 0..4 {
                    self.add_mana(s);
                }
            }
            o = self.apply(&d, 0);
        }
        panic!("no cast offered");
    }
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

/// Puts a card with id `card` onto the battlefield in a free slot, under `seat`.
fn put_card(w: &mut World, slot: u32, card: u16, seat: u8) -> ObjRef {
    let o = w.with(|cx| {
        let b = cx.batch().unwrap();
        let to = pack_dest(zone::battlefield(4), Pos::Bottom);
        let ev = Event::zone_move(b, slot, to, Cause::Create).with_b(u32::from(card));
        cx.emit_with(&ev, &[]).unwrap()
    });
    w.g.slots[o.slot as usize].set_controller(seat);
    o
}

/// Answers every decision (entry 0) until the stack is empty again and a
/// priority decision is posed; returns it and the `Choose` decisions seen.
fn resolve_all(w: &mut World, p: Decision) -> (Decision, u32) {
    let (mut d, mut choices) = (p, 0);
    for _ in 0..64 {
        let o = w.apply(&d, 0);
        d = decision(o);
        if d.kind == DecisionKind::Choose {
            choices += 1;
        } else if d.kind == DecisionKind::Priority && w.stack_len() == 0 {
            return (d, choices);
        }
    }
    panic!("the resolution never ended");
}

/// CR 608.3c, 614.1a, 616.1 (AUDIT-w6 W6-10): an Aura spell whose entry
/// waits on a replacement choice (an optional "enter the battlefield"
/// effect) still enters attached to its target: the host is kept through
/// the choice, and the Aura is attached when the move finishes, not left on
/// the battlefield unattached for the next state-based check to put into
/// the graveyard (704.5m).
///
/// Defect at this base: the resolve frame sets `LEAVING` on the suspended
/// move and, on re-entry, only pops, so the Aura enters with nothing
/// attached. The fix (fx5-resolve F5: the `Attach` joins the entry batch) is
/// not on this base.
#[test]
fn an_aura_whose_entry_waits_on_a_choice_enters_attached() {
    use gx_view::repl_index::stub;
    let mut book = Book::new("RET", &PERMANENT);
    book.types = 1 << 5;
    book.attach = 1;
    let mut w = World::new(book);
    let armed = gx_alloc::check::arm();
    // The stub permanent is the only target, so a cast is offered at all.
    let host = put_card(&mut w, 300, stub::MAY_ENTER, 0);
    let d = w.until_cast();
    let t = decision(w.apply(&d, 1));
    let p = decision(w.apply(&t, 0));
    let spell = w.with(|cx| {
        let r = cx.g.regions();
        zone::segment(r.order, r.zones, r.index, zone::stack(4))[0]
    });
    let (_, choices) = resolve_all(&mut w, p);
    assert!(choices >= 1, "the entry waited on a choice");
    let aura = w.g.slots[spell as usize];
    assert_eq!(aura.zone, zone::battlefield(4), "it entered");
    assert_eq!(aura.attached, host.to_u32(), "attached to its target");
    assert_eq!(armed.disarm(), 0);
}

/// CR 111.1, 614.1a, 616.1 (fx5-resolve F7, "the suspended-creation half has
/// no test"): `CREATE_TOKEN` whose entering token waits on a replacement
/// choice. After the choice the token exists once, and the creation left it
/// in the destination register: the next op (`TAP r0`) reaches it.
///
/// Defect at this base: a creation suspended in a `Replace` frame is not
/// restarted as done, so the register `a` is not set to the new token. The fix (fx5-resolve F7:
/// `exec::restart` handles `CreateToken`, creations search past the staged
/// ones) is not on this base. (Measured: one token is made, not two, but
/// `TAP r0` finds nothing: the register is lost.)
#[test]
#[ignore = "defect: a token creation suspended on a replacement choice is not restarted as done"]
fn a_token_creation_that_waits_on_a_choice_makes_one_token() {
    use gx_state::zone::status;
    use gx_view::repl_index::stub;
    let mut w = World::new(Book::new(
        "CREATE_TOKEN r0, #8, ctx.controller\nTAP r0\nRET",
        &[],
    ));
    let armed = gx_alloc::check::arm();
    let d = w.until_cast();
    let caster = d.seat;
    put_card(&mut w, 300, stub::MAY_ENTER, caster);
    let p = decision(w.apply(&d, 1));
    let (_, choices) = resolve_all(&mut w, p);
    assert!(choices >= 1, "the creation waited on a choice");
    let tokens: Vec<u16> =
        w.g.zone_slots(zone::battlefield(4))
            .iter()
            .copied()
            .filter(|&s| w.g.slots[s as usize].status & status::TOKEN != 0)
            .collect();
    assert_eq!(tokens.len(), 1, "one token, made once: {tokens:?}");
    assert_ne!(
        w.g.slots[tokens[0] as usize].status & status::TAPPED,
        0,
        "the register held the new token"
    );
    assert_eq!(armed.disarm(), 0);
}
