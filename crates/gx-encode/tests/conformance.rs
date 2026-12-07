//! The conformance kit (`gx_encode::kit`) over real four-seat Commander
//! games: `gx-bench::real_cmdr`'s four decks of real cards, a commander per
//! seat (CR 903.6, 903.7), driven by a fixed seeded policy. At sampled
//! decisions from turn 2 on, every seat's view is checked for each encoder:
//! the reference `rows/1`, a plug-in seat encoder defined here (the path a
//! downstream crate takes: implement the trait, register into the registry
//! it is handed), and a hidden encoder defined here, the negative control
//! whose output the hidden-card permutation must change. Counts only, no
//! card names; skips, saying so, when the release is absent.

gx_alloc::install!();

use gx_bench::real_cmdr::{self, RealCmdr};
use gx_core::control::commander;
use gx_core::control::game::{Options, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, Topic, apply, step};
use gx_core::legal::{self, class, class_of};
use gx_encode::kit::{self, Report};
use gx_encode::schema::{Block, Col, Elem, Rows, Schema};
use gx_encode::view::{Board, Named, Pending, SeatView};
use gx_encode::{EncodeError, HiddenEncoder, Out, Registry, Resolved, SeatEncoder};
use gx_state::event::EmitStore;
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone;
use gx_view::ce::part::Program;

type St = n4::Store;
type Dv = n4::Derived;
const N: usize = n4::N;

// ------------------------------------------------------------ plug-ins

/// A downstream seat encoder with its own layout: the viewer's numbers, and
/// per listed object its card, controller and status.
struct Counts;

const COUNTS_ME: [Col; 4] = [
    Col::new("life", Elem::Num),
    Col::new("hand", Elem::Num),
    Col::new("library", Elem::Num),
    Col::new("objects", Elem::Num),
];

const COUNTS_BOARD: [Col; 3] = [
    Col::new("card", Elem::Id),
    Col::new("controller", Elem::Id),
    Col::new("status", Elem::Bits),
];

const COUNTS_OPTS: [Col; 2] = [Col::new("class", Elem::Id), Col::row("subject", "board")];

const COUNTS_BLOCKS: [Block; 2] = [
    Block {
        name: "me",
        cols: &COUNTS_ME,
        rows: Rows::Fixed(1),
    },
    Block {
        name: "board",
        cols: &COUNTS_BOARD,
        rows: Rows::Max(512),
    },
];

const COUNTS: Schema = Schema {
    name: "plugin/counts",
    version: 1,
    blocks: &COUNTS_BLOCKS,
    options: Block {
        name: "options",
        cols: &COUNTS_OPTS,
        rows: Rows::Max(1024),
    },
    hidden: false,
};

impl SeatEncoder for Counts {
    fn schema(&self) -> &Schema {
        &COUNTS
    }
    fn encode(&self, v: &SeatView<'_>, out: &mut Out<'_>) -> Result<(), EncodeError> {
        out.check(&COUNTS)?;
        let n = v.object_count();
        if n > 512 {
            return Err(EncodeError::Capacity { block: 1 });
        }
        let me = v.seat_facts(0);
        let (head, board) = out.cells.split_at_mut(4);
        head.copy_from_slice(&[me.life, i32::from(me.hand), i32::from(me.library), n as i32]);
        for (o, row) in v.objects().zip(board.as_chunks_mut::<3>().0) {
            row.copy_from_slice(&[
                i32::from(o.card),
                i32::from(o.controller),
                i32::from(o.status),
            ]);
        }
        // The contract's cheap clearing: only the rows a smaller view no
        // longer fills are zeroed.
        out.set_rows(&COUNTS, 0, 1)?;
        out.set_rows(&COUNTS, 1, n)?;
        Ok(())
    }
    fn encode_options(
        &self,
        v: &SeatView<'_>,
        p: &Pending<'_>,
        out: &mut [i32],
    ) -> Result<usize, EncodeError> {
        let o = v.options(p)?;
        gx_encode::encoder::check_options(&COUNTS, o.len(), out)?;
        for (a, row) in o.iter().zip(out.as_chunks_mut::<2>().0) {
            let subject = match a.subject {
                Named::Object(i) => i32::from(i),
                _ => -1,
            };
            row.copy_from_slice(&[i32::from(a.class), subject]);
        }
        Ok(o.len())
    }
}

/// A hidden encoder: every seat's hand and library card ids in zone order,
/// folded into one number per zone. Reads exactly what a seat must not.
struct Omniscient;

const OMNI_COLS: [Col; 2] = [Col::new("hand", Elem::Num), Col::new("library", Elem::Num)];
const OMNI_OPTS: [Col; 1] = [Col::new("code", Elem::Id)];

const OMNI_BLOCKS: [Block; 1] = [Block {
    name: "hidden",
    cols: &OMNI_COLS,
    rows: Rows::Max(8),
}];

const OMNI: Schema = Schema {
    name: "test/omniscient",
    version: 1,
    blocks: &OMNI_BLOCKS,
    options: Block {
        name: "options",
        cols: &OMNI_OPTS,
        rows: Rows::Max(1024),
    },
    hidden: true,
};

fn fold(b: &Board<'_>, z: u8) -> i32 {
    let slots = b.slots();
    b.zone(z).iter().enumerate().fold(0i32, |h, (i, &s)| {
        let card = slots.get(usize::from(s)).map_or(0, |x| x.card);
        h.wrapping_mul(31)
            .wrapping_add(i32::from(card) * (i as i32 + 1))
    })
}

impl HiddenEncoder for Omniscient {
    fn schema(&self) -> &Schema {
        &OMNI
    }
    fn encode(&self, b: &Board<'_>, _seat: u8, out: &mut Out<'_>) -> Result<(), EncodeError> {
        out.check(&OMNI)?;
        let k = b.seats().min(8);
        for (s, row) in out
            .cells
            .as_chunks_mut::<2>()
            .0
            .iter_mut()
            .take(k)
            .enumerate()
        {
            row.copy_from_slice(&[fold(b, zone::hand(s)), fold(b, zone::library(s))]);
        }
        out.set_rows(&OMNI, 0, k)?;
        Ok(())
    }
    fn encode_options(
        &self,
        _b: &Board<'_>,
        p: &Pending<'_>,
        out: &mut [i32],
    ) -> Result<usize, EncodeError> {
        gx_encode::encoder::check_options(&OMNI, p.codes.len(), out)?;
        for (&c, o) in p.codes.iter().zip(out.iter_mut()) {
            *o = i32::from(class_of(c));
        }
        Ok(p.codes.len())
    }
}

// ------------------------------------------------------------ the game

struct Gen(u64);

impl Gen {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

struct Game<'c> {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    c: &'c RealCmdr,
    rng: Gen,
    mana_run: u32,
}

impl<'c> Game<'c> {
    /// A Commander game of `c`'s decks at `seed`, stepped to its first
    /// decision (as `gx-server::real::commander_setup` seats it).
    fn start(c: &'c RealCmdr, seed: u64) -> (Self, Decision) {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut w = Game {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            c,
            rng: Gen(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1),
            mana_run: 0,
        };
        let decks: [&[u16]; N] = core::array::from_fn(|i| c.decks[i].as_slice());
        let lists: [&[u16]; N] = core::array::from_fn(|i| core::slice::from_ref(&c.commanders[i]));
        let setup = Setup {
            decks: &decks,
            life: commander::starting_life(0, N).unwrap_or(40),
            format: 0,
        };
        {
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, &c.book, &mut *w.x);
            let mut log = ();
            let mut cx =
                Ctx::<NoJournal, (), St, StoreRng>::new(&mut w.g, &mut w.d, &mut log, &mut env);
            commander::start_with(&mut cx, &setup, &lists, Options { autopay: true })
                .expect("start");
        }
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &c.book, &mut *w.x);
        let o = step::<NoJournal, (), St, StoreRng>(&mut w.g, &mut w.d, &mut (), &mut env)
            .expect("first step");
        let Outcome::Decision(d) = o else {
            panic!("no first decision: {o:?}")
        };
        (w, d)
    }

    /// The posed decision's legal list.
    fn codes(&mut self, d: &Decision) -> Vec<u32> {
        if let Some(c) = legal::posed(&*self.x, &*self.g, d) {
            return c.to_vec();
        }
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.c.book, &mut *self.x);
        let mut log = ();
        let mut cx =
            Ctx::<NoJournal, (), St, StoreRng>::new(&mut self.g, &mut self.d, &mut log, &mut env);
        let Some(f) = cx.frame(d.frame) else {
            return Vec::new();
        };
        let mut out = vec![0u32; usize::from(d.count)];
        let mut sink = legal::Sink::all(&mut out);
        legal::enumerate(&mut cx, f, d.kind, &mut sink);
        out
    }

    /// The fixed policy: keep; play a land, else cast a listed spell half
    /// the time, else pass; attack and block at random; pay in listed
    /// order and abandon a window that will not close; any other choice at
    /// random.
    fn choose(&mut self, d: &Decision, codes: &[u32]) -> u16 {
        let find = |c: u8| codes.iter().position(|&x| class_of(x) == c);
        let pick = |rng: &mut Gen, c: u8| {
            let all: Vec<usize> = (0..codes.len())
                .filter(|&i| class_of(codes[i]) == c)
                .collect();
            (!all.is_empty()).then(|| all[rng.below(all.len())])
        };
        if d.topic != Topic::Mana {
            self.mana_run = 0;
        }
        let i = match d.kind {
            DecisionKind::Mulligan => find(class::KEEP),
            // Activations too, so cost and target choices of abilities are
            // sampled.
            DecisionKind::Priority => find(class::SPECIAL).or_else(|| match self.rng.below(4) {
                0 | 1 => pick(&mut self.rng, class::CAST),
                2 => pick(&mut self.rng, class::ACTIVATE),
                _ => None,
            }),
            DecisionKind::Choose if d.topic == Topic::Mana => {
                self.mana_run += 1;
                if self.mana_run > 24 {
                    codes.iter().position(|&x| {
                        x == legal::code(class::DONE, gx_core::control::cast::ABANDON)
                    })
                } else {
                    find(class::DONE).or_else(|| find(class::MANA))
                }
            }
            DecisionKind::DeclareAttackers if self.rng.below(2) == 0 => {
                pick(&mut self.rng, class::ATTACK)
            }
            DecisionKind::DeclareBlockers if self.rng.below(3) == 0 => {
                pick(&mut self.rng, class::BLOCK)
            }
            DecisionKind::DeclareAttackers | DecisionKind::DeclareBlockers => find(class::DONE),
            DecisionKind::TriggerOrder => Some(0),
            DecisionKind::Choose => Some(self.rng.below(codes.len())),
        };
        i.unwrap_or(0) as u16
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.c.book, &mut *self.x);
        apply::<NoJournal, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, i)
            .expect("apply")
    }

    fn turn(&self) -> u32 {
        self.g.turn_plan.turn_no
    }
}

/// The first seed, and the most games played: games run from `FIRST_SEED`
/// until every required property is seen (`unseen`), never past
/// `FIRST_SEED + MAX_SEEDS`. A bound, not a target. Decisions between
/// samples (a decision other than priority is sampled more often),
/// samples per game, the last turn.
const FIRST_SEED: u64 = 11;
const MAX_SEEDS: u64 = 16;
const EVERY: u64 = 37;
const SAMPLES: usize = 24;
const TURNS: u32 = 80;

/// What the sampled positions held, so the kit is known to have seen a
/// real board and not an empty one.
#[derive(Default, Debug)]
struct Seen {
    positions: u32,
    with_stack: u32,
    max_objects: usize,
    max_permanents: usize,
    option_kinds: [u32; 6],
    /// Activation cost choices sampled (`Operand::Object { base: 16 }`).
    cost_lists: u32,
    /// Every decision played from turn 2, by topic; activations chosen.
    all_topics: [u32; 10],
    activations: u32,
}

/// The kit's `chars`: a `derived` and a `Scratch` of its own, rebuilt from
/// nothing for the store as the kit leaves it.
struct KitChars {
    d: Box<Dv>,
    x: Box<Scratch>,
}

impl KitChars {
    fn new() -> Self {
        KitChars {
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
        }
    }

    /// Runs the kit over registered encoder `e` at the store of `w`.
    fn check(
        &mut self,
        w: &mut Game<'_>,
        e: &gx_encode::Entry,
        p: &Pending<'_>,
        k: u64,
    ) -> Result<Report, kit::Failure> {
        let book = &w.c.book;
        let x = &mut *self.x;
        let mut pull = |g: &St, d: &mut Dv| {
            *d = Dv::ZERO;
            gx_view::chars::pull(g, d, book, x).is_ok()
        };
        let mut ch = kit::Chars {
            d: &mut *self.d,
            pull: &mut pull,
        };
        match e {
            gx_encode::Entry::Seat(e) => {
                kit::check_seat(&**e, &mut *w.g, Some(&mut ch), Some(p), k)
            }
            gx_encode::Entry::Hidden(e) => {
                kit::check_hidden(&**e, &mut *w.g, Some(&mut ch), Some(p), k)
            }
        }
    }
}

/// `rows/1`'s option rows say what the view decodes: class, subject and
/// target (kind, value), ability, face, mode, value, topic, decision kind.
fn rows1_options_match(w: &mut Game<'_>, p: &Pending<'_>) {
    let mut out = vec![0i32; p.codes.len() * usize::from(gx_encode::rows::OPTION_W)];
    let v = SeatView::new(Board::new(&mut *w.g, None), p.answerer);
    assert_eq!(
        gx_encode::rows::Rows1.encode_options(&v, p, &mut out),
        Ok(p.codes.len())
    );
    let o = v.options(p).expect("the answerer");
    let kv = |n: Named| match n {
        Named::None => [0, -1],
        Named::Seat(s) => [1, i32::from(s)],
        Named::Object(i) => [2, i32::from(i)],
        Named::Unlisted => [3, -1],
        Named::Card { card, nth } => [4, i32::from(card) | i32::from(nth) << 16],
        Named::NameRange { first, .. } => [gx_encode::rows::NAME_RANGE, first as i32],
    };
    for (a, row) in o
        .iter()
        .zip(out.chunks_exact(usize::from(gx_encode::rows::OPTION_W)))
    {
        let [sk, sv] = kv(a.subject);
        let [tk, tv] = kv(a.target);
        let want = [
            i32::from(a.class),
            sk,
            sv,
            tk,
            tv,
            i32::from(a.ability),
            i32::from(a.face),
            i32::from(a.mode),
            a.value,
            p.topic as i32,
            p.kind as i32,
        ];
        assert_eq!(row, want, "rows/1 option row for {a:?}");
    }
    // Two distinct legal actions never share an option row: a net could not
    // tell them apart (a land's or a spell's face and mode included).
    let w = usize::from(gx_encode::rows::OPTION_W);
    let rows: Vec<&[i32]> = out.chunks_exact(w).collect();
    for (i, a) in rows.iter().enumerate() {
        for (j, b) in rows.iter().enumerate().skip(i + 1) {
            assert!(
                a != b || p.codes.get(i) == p.codes.get(j),
                "actions {:#x} and {:#x} encode to one option row {a:?}",
                p.codes.get(i).copied().unwrap_or(0),
                p.codes.get(j).copied().unwrap_or(0),
            );
        }
    }
}

/// The required properties the games so far have not shown: each of the
/// four topics in the seat encoders' reports, a stack, an activation, a
/// non-priority decision and a board of eight permanents.
fn unseen(reports: &[Report; 4], seen: &Seen) -> Vec<String> {
    let mut out = Vec::new();
    for (n, r) in reports[..3].iter().enumerate() {
        for t in [
            Topic::Plain,
            Topic::Target,
            Topic::Announce,
            Topic::StateBased,
        ] {
            if r.topics[t as usize] == 0 {
                out.push(format!("topic {t:?} in seat encoder {n}"));
            }
        }
    }
    if seen.with_stack == 0 {
        out.push("a position with a stack".into());
    }
    if seen.activations == 0 {
        out.push("an activation".into());
    }
    if seen.option_kinds[1..].iter().sum::<u32>() == 0 {
        out.push("a non-priority decision".into());
    }
    if seen.max_permanents < 8 {
        out.push(format!(
            "a board of 8 permanents (max {})",
            seen.max_permanents
        ));
    }
    out
}

/// Plays games until `unseen` is empty or `MAX_SEEDS` are played; returns
/// the reports, what was seen, and the number of games played.
fn play(c: &RealCmdr, reg: &Registry) -> ([Report; 4], Seen, u64) {
    let mut reports = [Report::default(); 4];
    let mut seen = Seen::default();
    let mut kc = KitChars::new();
    let mut games = 0;
    for seed in FIRST_SEED..FIRST_SEED + MAX_SEEDS {
        if games > 0 && unseen(&reports, &seen).is_empty() {
            break;
        }
        games += 1;
        let (mut w, mut d) = Game::start(c, seed);
        let mut decisions = 0u64;
        let mut samples = 0;
        let mut topics = [false; 10];
        while samples < SAMPLES && w.turn() <= TURNS {
            let codes = w.codes(&d);
            let other = d.kind != DecisionKind::Priority && decisions.is_multiple_of(5);
            let new_topic = !topics[d.topic as usize];
            if w.turn() >= 2 && (decisions.is_multiple_of(EVERY) || other || new_topic) {
                topics[d.topic as usize] = true;
                let p = Pending::of(&d, &codes)
                    .with_names(c.book.choosable_names())
                    .with_name_count(c.book.name_count());
                let k = seed ^ decisions;
                for (r, e) in reports.iter_mut().zip(reg.list()) {
                    let got = kc.check(&mut w, e, &p, k);
                    r.add(
                        &got.unwrap_or_else(|f| panic!("seed {seed} decision {decisions}: {f:?}")),
                    );
                }
                rows1_options_match(&mut w, &p);
                let v = SeatView::new(Board::new(&mut *w.g, None), d.answerer);
                let op = v.options(&p).map(|o| o.operand());
                seen.cost_lists += u32::from(op == Ok(gx_encode::Operand::Object { base: 16 }));
                seen.positions += 1;
                seen.with_stack += u32::from(v.stack_len() > 0);
                seen.max_objects = seen.max_objects.max(v.object_count());
                let bf = v
                    .objects()
                    .filter(|o| o.place == gx_encode::view::Place::Battlefield)
                    .count();
                seen.max_permanents = seen.max_permanents.max(bf);
                seen.option_kinds[d.kind as usize % 6] += 1;
                samples += 1;
            }
            let i = w.choose(&d, &codes);
            if w.turn() >= 2 {
                seen.all_topics[d.topic as usize] += 1;
                let act = codes
                    .get(usize::from(i))
                    .is_some_and(|&c| class_of(c) == class::ACTIVATE);
                seen.activations += u32::from(act);
            }
            match w.apply(&d, i) {
                Outcome::Decision(next) => d = next,
                _ => break,
            }
            decisions += 1;
        }
    }
    (reports, seen, games)
}

/// Every registered encoder passes the kit on every seat of real four-seat
/// Commander positions: deterministic, inside its schema, typed refusals,
/// one option row per legal action, no allocation, and (the seat encoders)
/// unchanged when the other seats' hidden hand and library cards are
/// permuted, while the hidden encoder's output does change.
#[test]
fn every_encoder_passes_the_kit_on_real_commander_games() {
    let c = match real_cmdr::load() {
        Ok(c) => c,
        Err(gx_bench::real::Missing::Absent) => {
            println!("conformance: SKIP: {}", gx_front::ogram::ABSENT);
            return;
        }
        Err(gx_bench::real::Missing::Broken(e)) => panic!("{e}"),
    };
    let mut reg = Registry::builtin();
    reg.register_seat(Box::new(Counts))
        .expect("plug-in registers");
    reg.register_hidden(Box::new(Omniscient))
        .expect("hidden registers");
    let names: Vec<&str> = reg.list().iter().map(|e| e.schema().name).collect();
    let want = ["plugin/counts", "rows/1", "rows/2", "test/omniscient"];
    assert_eq!(names, want);
    let (reports, seen, games) = play(&c, &reg);
    println!("conformance: seeds {FIRST_SEED}..{}", FIRST_SEED + games);
    let missing = unseen(&reports, &seen);
    assert!(
        missing.is_empty(),
        "seeds {FIRST_SEED}..{} (MAX_SEEDS {MAX_SEEDS}) never showed: {}",
        FIRST_SEED + games,
        missing.join("; ")
    );
    for (name, r) in names.iter().zip(&reports) {
        println!("conformance: {name}: {r:?}");
    }
    println!("conformance: positions {seen:?}");
    let want = (games as usize * SAMPLES) as u32;
    assert_eq!(seen.positions, want, "every game reached its samples");
    assert!(seen.max_permanents >= 8, "a real board: {seen:?}");
    assert!(
        seen.with_stack > 0,
        "some sample with a spell or ability on the stack"
    );
    assert!(
        seen.option_kinds[1..].iter().sum::<u32>() > 0,
        "some sample at a decision other than priority"
    );
    for r in &reports {
        assert_eq!(r.views, want * N as u32, "four seat views per position");
        assert_eq!(
            r.option_lists, want,
            "the answering seat's options per position"
        );
        assert!(r.cards_moved > 0, "the permutation moved hidden cards");
    }
    // The seat encoders: every other seat refused, every action decoded
    // back to its code, and option lists of the topics the view decodes.
    for r in &reports[..3] {
        assert_eq!(
            r.refusals,
            want * (N as u32 - 1),
            "three refusals per position"
        );
        assert!(r.actions > 0);
        for t in [
            Topic::Plain,
            Topic::Target,
            Topic::Announce,
            Topic::StateBased,
        ] {
            assert!(r.topics[t as usize] > 0, "no {t:?} list sampled: {r:?}");
        }
    }
    // The policy activates abilities; these decks pose no activation cost
    // choice in these games, so `tests/view_fixes.rs` runs the kit over one
    // on a hand-built frame.
    assert!(seen.activations > 0, "no ability activated: {seen:?}");
    // Seat encoders never changed (the kit failed otherwise); the hidden
    // encoder changed under the same permutations: they reach hidden cards.
    assert!(reports[..3].iter().all(|r| r.hidden_changed == 0));
    assert!(
        reports[3].hidden_changed >= reports[3].views / 2,
        "the hidden encoder sees the permutation: {:?}",
        reports[3]
    );
}

/// The plug-in path: a downstream encoder registered into a handed
/// registry resolves for a seat by its schema hash, and the test hidden
/// encoder does not.
#[test]
fn a_plugin_resolves_through_a_handed_registry() {
    fn install(reg: &mut Registry) {
        reg.register_seat(Box::new(Counts)).expect("registers");
        reg.register_hidden(Box::new(Omniscient))
            .expect("registers");
    }
    let mut reg = Registry::builtin();
    install(&mut reg);
    assert!(reg.resolve_seat("plugin/counts", COUNTS.hash()).is_ok());
    assert!(matches!(
        reg.resolve("test/omniscient", OMNI.hash(), false),
        Ok(Resolved::Hidden(_))
    ));
    assert_eq!(
        reg.resolve("test/omniscient", OMNI.hash(), true).err(),
        Some(gx_encode::ResolveError::HiddenForSeat)
    );
}

/// The hidden-information check reaches an object in a zone the viewer
/// lists whose identity it does not know: a card in
/// another seat's graveyard, its known mask narrowed to its owner as
/// `TurnFaceDown` narrows it, stands in for a face-down exiled card (CR
/// 406.3, 708.2). The kit swaps its identity with its owner's other hidden
/// cards and rebuilds `chars`; `rows/1` must not change. A view that showed
/// that object's card, or its `chars`, fails here.
#[test]
fn the_kit_permutes_hidden_objects_in_listed_zones() {
    let c = match real_cmdr::load() {
        Ok(c) => c,
        Err(gx_bench::real::Missing::Absent) => {
            println!("conformance: SKIP: {}", gx_front::ogram::ABSENT);
            return;
        }
        Err(gx_bench::real::Missing::Broken(e)) => panic!("{e}"),
    };
    let (mut w, mut d) = Game::start(&c, 11);
    let mut hidden = None;
    while hidden.is_none() && w.turn() <= TURNS {
        let codes = w.codes(&d);
        let i = w.choose(&d, &codes);
        match w.apply(&d, i) {
            Outcome::Decision(next) => d = next,
            _ => break,
        }
        if d.kind == DecisionKind::Priority && w.turn() >= 4 {
            hidden = (1..N).find_map(|s| {
                let r = w.g.regions();
                zone::segment(r.order, r.zones, r.index, zone::graveyard(s))
                    .first()
                    .copied()
            });
        }
    }
    let slot = usize::from(hidden.expect("a card in another seat's graveyard"));
    let r = w.g.regions();
    let s = &mut r.slots[slot];
    s.known = 1 << s.owner();
    let codes = w.codes(&d);
    let p = Pending::of(&d, &codes)
        .with_names(c.book.choosable_names())
        .with_name_count(c.book.name_count());
    let reg = Registry::builtin();
    let mut kc = KitChars::new();
    let rep = kc
        .check(&mut w, &reg.list()[0], &p, 7)
        .unwrap_or_else(|f| panic!("{f:?}"));
    println!("conformance: listed hidden: {rep:?}");
    assert!(
        rep.listed_moved > 0,
        "the hidden graveyard card was never permuted: {rep:?}"
    );
}

/// Runs the kit at up to eight positions of `seed`'s game after a seat has left; returns how many.
fn kit_samples_after_departure(c: &RealCmdr, seed: u64) -> u32 {
    let (reg, mut kc) = (Registry::builtin(), KitChars::new());
    let ((mut w, d), mut n, mut samples) = (Game::start(c, seed), 0u64, 0);
    let mut o = Outcome::Decision(d);
    while let (Outcome::Decision(d), true) = (o, samples < 8 && w.turn() <= TURNS) {
        let v = SeatView::new(Board::new(&mut *w.g, None), 0);
        let left = (0..v.seats() as u8).any(|r| v.seat_facts(r).left);
        let codes = w.codes(&d);
        if left && n.is_multiple_of(7) {
            let p = Pending::of(&d, &codes).with_names(c.book.choosable_names());
            let r = kc.check(
                &mut w,
                &reg.list()[0],
                &p.with_name_count(c.book.name_count()),
                n,
            );
            assert!(r.is_ok(), "seed {seed} decision {n}: {r:?}");
            samples += 1;
        }
        let i = w.choose(&d, &codes);
        (o, n) = (w.apply(&d, i), n + 1);
    }
    samples
}

/// Some seed in a window loses a seat by turn `TURNS` (not one seed: card changes move games).
#[test]
fn rows_1_passes_the_kit_after_a_seat_has_left() {
    let Ok(c) = real_cmdr::load() else { return };
    let best = (54..74)
        .map(|s| kit_samples_after_departure(&c, s))
        .find(|&k| k == 8);
    assert_eq!(best, Some(8), "positions after a departure by turn {TURNS}");
}
