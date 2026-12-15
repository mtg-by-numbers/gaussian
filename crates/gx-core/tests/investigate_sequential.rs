//! End-to-end runtime test for sequential unbatched `Investigate` (CR 701.16a):
//! investigating N times performs N separate sequential "Create a Clue token"
//! actions, so a batch (`this::BATCH`) "whenever one or more artifacts enter"
//! trigger fires N times rather than once.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{
    self,
    types::{ARTIFACT, ENCHANTMENT},
};
use gx_core::act;
use gx_core::control::game::{self, Setup};
use gx_core::control::step::id;
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::exec::{Context, Exec, Routine, Work};
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_prog::filter::{Filter, sig};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Arg, Instr, Opcode, assemble};
use gx_prog::spell::{On, Spell, Trigger, seat, this};
use gx_state::event::{EmitStore, Event};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Program, Static};
use gx_view::derive::PullCx;

type St = n4::Store;
type Dv = n4::Derived;

const FILL: u16 = 1;
const WATCHER: u16 = 10;
const CLUE_TOKEN: u16 = 20;
const DECK: [u16; 30] = [FILL; 30];

const RT_BATCH_ENTER: u16 = 0x6101;

fn face_rec(card_json: &str) -> FaceRec {
    let v = json::parse(card_json.as_bytes()).expect("valid json");
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Test".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: v,
    }
}

fn compile_investigate(times: i32, actor_json: &str) -> (Vec<Op>, Vec<u32>) {
    let raw = format!(
        r#"{{
            "characteristics": {{
                "card_types": ["Sorcery"],
                "supertypes": [],
                "subtypes": [],
                "mana_cost": [{{"Generic": 2}}, {{"Color": "Blue"}}],
                "power_toughness": null
            }},
            "abilities": [{{
                "kind": "Spell",
                "args": {{
                    "announcement": {{"modes": null, "targets": []}},
                    "body": {{"instructions": [{{
                        "kind": "Effect",
                        "args": {{
                            "result": 4294967295,
                            "operation": {{
                                "kind": "Keyword",
                                "args": {{
                                    "action": {{"Investigate": {{"times": {{"kind": "Constant", "args": {times}}}}}}},
                                    "actor": {actor_json}
                                }}
                            }}
                        }}
                    }}]}}
                }}
            }}]
        }}"#
    );
    let card = lower::lower(&face_rec(&raw)).expect("investigate lowers");
    let mut row = layout::compile(&card, &Subtypes::default()).expect("investigate compiles");
    assert!(
        !row.tokens.spell.is_empty(),
        "investigate must emit at least one Clue token face"
    );
    for op in &mut row.ops {
        let Ok(mut ins) = Instr::decode(*op) else {
            continue;
        };
        if ins.op == Opcode::CreateToken {
            let Some(Arg::Imm(j)) = ins.args.get(1).copied() else {
                panic!("token placeholder is not an immediate");
            };
            assert!(
                usize::from(j) < row.tokens.spell.len(),
                "token placeholder #{j} out of bounds"
            );
            assert_eq!(row.tokens.spell[usize::from(j)].name, "Clue Token");
            ins.args[1] = Arg::Imm(CLUE_TOKEN);
            *op = ins.encode().expect("re-encode CREATE_TOKEN");
        }
    }
    (row.ops, row.words)
}

struct Book {
    batch_enter_ops: [Op; 4],
}

impl Book {
    fn new() -> Self {
        let mut batch_enter_ops = [Op::ZERO; 4];
        assemble("GAIN_LIFE ctx.controller, #1\nRET", &mut batch_enter_ops)
            .expect("batch_enter_ops");
        Self { batch_enter_ops }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _face: u8) -> Face {
        let types = match card {
            WATCHER => ENCHANTMENT,
            CLUE_TOKEN => ARTIFACT,
            _ => return Face::default(),
        };
        Face {
            types,
            name: u32::from(card),
            ..Face::default()
        }
    }

    fn statics(&self, _card: u16, _face: u8) -> &[Static] {
        &[]
    }

    fn features(&self) -> Features {
        Features {
            triggers: true,
            ..Features::NONE
        }
    }

    fn trigger(&self, card: u16, _face: u8, i: u8) -> Option<Trigger<'_>> {
        if i != 0 || card != WATCHER {
            return None;
        }
        let mut artifact_filter = Filter::ANY;
        artifact_filter.n = 1;
        artifact_filter.clauses[0].mask = u128::from(ARTIFACT) << sig::TYPES;
        artifact_filter.clauses[0].want = artifact_filter.clauses[0].mask;
        Some(Trigger {
            on: On::Enter,
            seat: seat::ANY,
            this: this::ANY | this::BATCH,
            filter: artifact_filter.with_reads(),
            effect: Spell {
                ops: &self.batch_enter_ops,
                routine: RT_BATCH_ENTER,
                regs: 0,
                ..Spell::EMPTY
            },
        })
    }

    fn trigger_by_routine(&self, routine: u16) -> Option<Trigger<'_>> {
        match routine {
            RT_BATCH_ENTER => self.trigger(WATCHER, 0, 0),
            _ => None,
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
    fn new(seed: u64, book: &'a Book) -> Self {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut d = Box::new(Dv::ZERO);
        let mut x = Box::new(Scratch::ZERO);
        let decks: [&[u16]; 4] = [&DECK, &DECK, &DECK, &DECK];
        let mut src = StoreRng;
        let mut log = ();
        let mut env = Env::new(&mut src, book, &mut *x);
        let mut cx = Ctx::<NoJournal, (), St, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);
        game::start(
            &mut cx,
            &Setup {
                decks: &decks,
                life: 20,
                format: 0,
            },
        )
        .expect("start");
        Self { g, d, x, book }
    }

    fn apply_zero(&mut self, tag: u32) -> Decision {
        match apply::<NoJournal, (), St, StoreRng>(
            &mut *self.g,
            &mut *self.d,
            &mut (),
            &mut Env::new(&mut StoreRng, self.book, &mut *self.x),
            tag,
            0,
        )
        .expect("apply")
        {
            Outcome::Decision(d) => d,
            other => panic!("unexpected {other:?}"),
        }
    }

    fn main1(&mut self) -> u8 {
        let Outcome::Decision(mut d) = step::<NoJournal, (), St, StoreRng>(
            &mut *self.g,
            &mut *self.d,
            &mut (),
            &mut Env::new(&mut StoreRng, self.book, &mut *self.x),
        )
        .expect("step") else {
            panic!("expected decision");
        };
        for _ in 0..20_000 {
            if d.kind == DecisionKind::Priority && self.g.turn_plan.cursor == id::MAIN1 {
                return self.g.turn_plan.active;
            }
            d = self.apply_zero(d.tag);
        }
        panic!("drive limit");
    }

    fn spawn(&mut self, owner: u8, card: u16) -> ObjRef {
        let slot = (0..self.g.slots.len())
            .find(|&i| zone::bit(&self.g.free, i))
            .expect("free slot");
        let b = u32::from(card) | (u32::from(owner) << 24);
        let ev = Event::zone_move(
            0,
            slot as u32,
            pack_dest(zone::battlefield(n4::N), Pos::Bottom),
            Cause::Create,
        )
        .with_b(b);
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
        .expect("spawn");
        ObjRef {
            slot: slot as u16,
            incarnation: self.g.slots[slot].incarnation,
        }
    }

    fn pending_count(&mut self) -> usize {
        let r = self.g.regions();
        (0..r.pending.len())
            .filter(|&i| !zone::bit(r.pending_free, i))
            .count()
    }

    fn clue_count(&mut self) -> usize {
        let r = self.g.regions();
        zone::segment(r.order, r.zones, r.index, zone::battlefield(r.n))
            .iter()
            .filter(|&&slot| r.slots[usize::from(slot)].card == CLUE_TOKEN)
            .count()
    }

    fn stack_len(&mut self) -> usize {
        let r = self.g.regions();
        zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).len()
    }

    fn resolve_all(&mut self) {
        let Outcome::Decision(mut d) = step::<NoJournal, (), St, StoreRng>(
            &mut *self.g,
            &mut *self.d,
            &mut (),
            &mut Env::new(&mut StoreRng, self.book, &mut *self.x),
        )
        .expect("step") else {
            panic!("expected decision");
        };
        for _ in 0..64 {
            d = self.apply_zero(d.tag);
            if self.stack_len() == 0 && self.pending_count() == 0 {
                return;
            }
        }
        panic!("stack did not drain");
    }

    fn run_routine(&mut self, controller: u8, ops: &[Op], consts: &[u32]) {
        let routine = Routine { ops, consts };
        let mut log = ();
        let mut rng = StoreRng;
        let mut srng = StoreRng;
        let armed = gx_alloc::check::arm();
        let ctx = Context::seats(controller, controller);
        let mut env = Env::new(&mut srng, self.book, &mut *self.x);
        let mut ex = Exec::new(ctx, Work::from_env(&mut env));
        ex.run::<NoJournal, _, _, _>(
            &mut *self.g,
            &mut *self.d,
            &mut log,
            &mut rng,
            &routine,
            128,
        )
        .expect("routine executes");
        assert_eq!(
            armed.disarm(),
            0,
            "zero allocations during routine execution"
        );
    }
}

/// CR 701.16a: investigating twice performs two separate sequential "Create a
/// Clue token" actions, so a batch (`this::BATCH`) trigger fires twice.
#[test]
fn investigate_twice_fires_batch_trigger_twice() {
    let (ops, consts) = compile_investigate(
        2,
        r#"{"kind": "One", "args": {"kind": "AbilityController"}}"#,
    );
    let book = Book::new();
    let mut w = World::new(201, &book);
    let s0 = w.main1();
    w.spawn(s0, WATCHER);
    assert_eq!(w.pending_count(), 0);

    w.run_routine(s0, &ops, &consts);

    assert_eq!(w.clue_count(), 2, "two Clue tokens should enter");
    assert_eq!(
        w.pending_count(),
        2,
        "CR 701.16a: batch trigger must pend twice for two sequential Clue creations"
    );

    w.resolve_all();
    assert_eq!(w.g.regions().seats[usize::from(s0)].life, 22);
}

/// CR 701.16a + CR 101.4: "Each player investigates twice" performs 2
/// sequential steps, each a simultaneous Clue creation across the seats. CR
/// 701.16a makes the two investigate actions sequential (2 batches); CR 101.4
/// makes the four seats simultaneous within each step (one trigger per step).
#[test]
fn investigate_twice_each_player_fires_the_batch_trigger_once_per_step() {
    let (ops, consts) = compile_investigate(2, r#"{"kind": "All"}"#);
    let book = Book::new();
    let mut w = World::new(202, &book);
    let s0 = w.main1();
    w.spawn(s0, WATCHER);
    assert_eq!(w.pending_count(), 0);

    w.run_routine(s0, &ops, &consts);

    assert_eq!(w.clue_count(), 8, "two Clue tokens per seat (4 seats)");
    assert_eq!(
        w.pending_count(),
        2,
        "CR 101.4: one batch per investigate step, four seats' tokens in each"
    );

    w.resolve_all();
    assert_eq!(w.g.regions().seats[usize::from(s0)].life, 22);
}
