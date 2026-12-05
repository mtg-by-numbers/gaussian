# Registering a bot and a net, step by step

[Writing a bot](bot-authors.md) says what a bot is and shows one. This page is the checklist
that seats it at a four-seat table through gaussian's own interface: the `gx_policy::Policy`
trait, the encoder registry and the net header. There are two tracks. In **track A** the bot
lives in the gaussian tree, as a contributor's does. In **track B** it lives in a crate of
your own, built against a pinned gaussian commit. Every command and listing on this page was
run at commit `d2a0409e3`, and each step says what does not work yet.

<figure class="strip"><ol>
<li><b>Write the bot</b><span>one trait, one file</span></li>
<li class="hi"><b>Give it a name</b><span>where the tracks differ</span></li>
<li><b>Hold it to the rules</b><span>no allocation, same game twice</span></li>
<li><b>Play paired games</b><span>each seat in turn, same deals</span></li>
<li><b>Add an encoder and weights</b><span>if it carries a net</span></li>
</ol><figcaption>Both tracks take the same five steps. They differ at the second: today only a bot in the tree gets a name the runners know.</figcaption></figure>

<!-- main-table -->

| Step | Track A: in the tree | Track B: your own crate |
|---|---|---|
| implement `Policy` | a file in `crates/gx-policy/src/` | the same file with `gx_policy::` imports |
| a name the paired harness seats | yes, by the registry lines | no: a table loop in your crate ([B4](#b4-seat-it-a-table-loop-of-your-own)) |
| a seat at a served table | yes, as `native-<name>` | no |
| a name in a run file | no: `play` refuses it | no |
| your own encoder, held to the kit | yes | yes: the encoder registry is a value you build |
| a net | a bot that holds its weights; no model trait or net file yet | the same |

The seams that turn each "no" into a "yes" are designed and not built:
[the planned seam](#the-planned-seam).

## Before either track

```sh
git clone https://github.com/mtg-by-numbers/gaussian
cd gaussian
git checkout d2a0409e3     # pin it: rules and legal lists change between commits
bash tools/cards/fetch.sh  # card data, once; its last line is the release directory
```

The toolchain is pinned in `rust-toolchain.toml`; `rustup` installs it at the first `cargo`
call. Card data is fetched once into a cache and linked at `.cards/oracle-grammar`; every
test and runner that plays real cards reads it from there.

## Track A: a bot in the gaussian tree

The example is `berserk`, the bot of [Writing a bot, section 2](bot-authors.md#2-a-bot-that-inherits-from-the-default-bot):
the default bot, except that every creature that can attack does.

### A1. Add the file

Save the bot as `crates/gx-policy/src/berserk.rs` and add `pub mod berserk;` to
`crates/gx-policy/src/lib.rs`. The file's `Info` gives the name (`"berserk"`), the tier
(`Tier::Experimental` for anything new) and what the bot needs from a driver.

### A2. Add the registry lines

Names come from one table, `crates/gx-policy/src/registry.rs`. It is an enum, so that a
driver holds a bot by value and copies it without allocating; a new bot is a new arm.

<details>
<summary>Full listing: the registry lines, 9 lines in 8 places</summary>

```rust
// with the imports
use crate::berserk::{self, Berserk};
// in `enum Baseline`
    Berserk(Berserk),
// in `names()`
        "berserk",
// in `baseline()`
        "berserk" => Some(Baseline::Berserk(Berserk::new())),
// in `info()`
        "berserk" => Some(&berserk::INFO),
// in `impl Policy for Baseline`: info, reset, choose, note
            Baseline::Berserk(p) => p.info(),
            Baseline::Berserk(p) => p.reset(seed, seat),
            Baseline::Berserk(q) => q.choose(v, p, cx),
            Baseline::Berserk(p) => p.note(),
```

</details>

### A3. Add it to the tests that pin the names

Two tests list every registered name, so that a name cannot appear without a test. With
only the lines of A2 they fail:

```text
thread 'every_baseline_has_a_series_test' panicked at crates/gx-policy/tests/game.rs:80:5:
assertion `left == right` failed
  left: ["first", "random", "fixed", "fixed-commander", "heuristic", "hbot", "berserk"]
 right: ["first", "random", "fixed", "fixed-commander", "heuristic", "hbot"]
```

| File | Test | What to add |
|---|---|---|
| `crates/gx-policy/tests/game.rs` | `every_baseline_has_a_series_test` | `"berserk"` at the end of the list |
| `crates/gx-policy/tests/game.rs` | a new test, below | the bot's own series |
| `crates/gx-policy/tests/random.rs` | `the_registry_names_every_baseline` | `"berserk"` in the list, in the `Experimental` tier line and in the line that says which bots keep memory |
| `crates/gx-policy/BUILD.bazel` | `shards = {"game": [...]}` | the new test's letter, `"f"`, so the Bazel build gives it its own target |

```rust
#[test]
fn berserk_plays_alone_as_in_a_series_shard_f() {
    plays_alone_as_in_a_series("berserk");
}
```

That one line is the bot's conformance test. It plays three seeds of a real four-seat game
with the bot in every seat and fails on an allocation inside `choose`, on an index past the
legal list, and on a game that differs when it is played alone and as one of a series (so
`reset` clears everything and nothing but the inputs decides an answer).

### A4. Run the checks

```sh
cargo fmt --all --check
cargo clippy -p gx-policy --all-targets -- -D warnings
cargo test --release -p gx-policy --test random --test game -- \
  the_registry_names_every_baseline every_baseline_has_a_series_test berserk_plays_alone
```

```text
test every_baseline_has_a_series_test ... ok
test berserk_plays_alone_as_in_a_series_shard_f ... ok
test the_registry_names_every_baseline ... ok
```

Test only the crate you changed; the merge queue runs the rest.

### A5. Play paired games

```sh
cargo run --release -p gx-search --example pair -- \
  --self-check berserk --seeds 1..3 --commit $(git rev-parse --short HEAD)
cargo run --release -p gx-search --example pair -- \
  --candidate berserk --field hbot --seeds 1..10 --commit $(git rev-parse --short HEAD)
```

The first command seats the bot against itself and checks the pairing: every seat must
score exactly the null. The second is the comparison. Their last lines:

```text
pair: self-check berserk: OK, 3 seeds, win share 0.2500 [0.2500, 0.2500], place 2.5000 [2.5000, 2.5000]

pair: berserk vs hbot, seeds 1..10, 40 games (0 capped, 0 stalled, 165144 decisions),
  win share 0.2250 [0.1370, 0.3130] (null 0.25) spans the null;
  place 2.9000 [2.6784, 3.1216] (null 2.5) clears the null
  -> target/pair/berserk-vs-hbot-1-10.json
pair: win share over 10 seed blocks, block sd 0.1419; t interval [0.1235, 0.3265]; detectable 0.3515
```

| Field | Meaning |
|---|---|
| 40 games | ten seeds, and for each seed the candidate takes each of the four seats on the same deal; capped and stalled games (cut off at the decision cap, or dropped for an engine error) should both be 0 |
| win share, null 0.25 | the candidate's share of wins; a bot equal to the field gets a quarter |
| place, null 2.5 | its mean finishing place, 1 best; an equal bot gets 2.5 |
| the interval | mean plus or minus 1.96 standard errors over the seeds; "spans the null" means no difference shown |
| block sd, t interval, detectable | the spread of the per-seed scores, the interval by Student's t for that many seeds, and the smallest win share this many seeds could have told apart from a quarter |

Over ten seeds this bot does not win more or less often than the default bot by a margin the
run can show, and it finishes in worse places. Ten seeds show that a bot runs; they do not
rank it: this run could only have shown a win share of 0.35 or more. The report is the
JSON file under `target/`, which is never committed.

### A6. Where else the name works

- **A served table.** `gx-server` accepts the seat kind `native-berserk` as soon as the name
  is in the registry, and answers for the seat in process from its own view
  (`crates/gx-server/src/table.rs`, `kind_ok`; `bot.rs`, `Policy::Native`).
- **A run file: not yet.** The `play` runner has its own short list of names
  ([run files](../runs/README.md)), and a run file that names the bot is refused:

```text
berserk.toml:12: unknown policy `berserk`; valid: commander, uniform, search
```

### A7. What a reviewer checks

- The `Info` is honest: a bot that wraps another copies its `needs_autopay` and
  `needs_chars`, and `memory_bytes` is the size of the struct.
- A wrapped bot is asked at every decision, also where its answer is thrown away, so its
  memory stays in step.
- Nothing in `choose` allocates, reads a clock or draws a random number of its own; the
  only draw is `gx_policy::draw`.
- The series test of A3 is there, with both name lists, and the paired line of A5 is in
  the pull request with the commit it was played at.

An encoder that ships with gaussian is a file in `crates/gx-encode/src/`, one more
`register_seat` call in `Registry::builtin()` and one more encoder in
`crates/gx-encode/tests/conformance.rs`. Most encoders should start in a crate of their own
(B5) and move in when a net that plays needs them.

## Track B: a bot in your own crate

Nothing in gaussian is edited on this track. The crate below holds the same bot, an encoder
and a bot shaped like a net, and it plays them.

### B1. Depend on a pinned commit

```toml
# Cargo.toml: after a [package] table with edition = "2024"
[dependencies]
gx-policy = { git = "https://github.com/mtg-by-numbers/gaussian", rev = "d2a0409e3" }
gx-encode = { git = "https://github.com/mtg-by-numbers/gaussian", rev = "d2a0409e3" }
gx-infer = { git = "https://github.com/mtg-by-numbers/gaussian", rev = "d2a0409e3" }
gx-core = { git = "https://github.com/mtg-by-numbers/gaussian", rev = "d2a0409e3" }
gx-state = { git = "https://github.com/mtg-by-numbers/gaussian", rev = "d2a0409e3" }
gx-prog = { git = "https://github.com/mtg-by-numbers/gaussian", rev = "d2a0409e3" }
gx-view = { git = "https://github.com/mtg-by-numbers/gaussian", rev = "d2a0409e3" }
gx-bench = { git = "https://github.com/mtg-by-numbers/gaussian", rev = "d2a0409e3" }
gx-alloc = { git = "https://github.com/mtg-by-numbers/gaussian", rev = "d2a0409e3" }

[profile.release]
lto = "fat"
codegen-units = 1
```

The first three crates are what a bot needs. `gx-infer` has the net header. The rest are
for the table loop of B4: the fixed decks (`gx-bench`), the engine's stores and views, and
the allocator that counts. Use the Rust version in gaussian's `rust-toolchain.toml`. The
release profile is copied from gaussian's own, because a profile is not inherited from a
dependency.

### B2. The bot

`src/berserk.rs` is the file of track A with one line changed: `use crate::{...}` becomes
`use gx_policy::{Ctx, Hbot, Info, Policy, Tier};`. `cargo check` passes at this point.

### B3. Card data

A crate outside the tree has no `.cards` directory, so name the release directory that
`tools/cards/fetch.sh` printed (run it once in any gaussian checkout at the same commit):

```sh
export GX_ORACLE_DIR=$HOME/.cache/gaussian/oracle-grammar/<the directory fetch.sh printed>
```

### B4. Seat it: a table loop of your own

**No runner takes a bot it was not built with.** The paired harness and `play` read their
names from tables inside gaussian, so from outside there is no registration by name today.
The workaround is the loop every driver is made of, in your own `src/main.rs`: start a
game, list the legal codes, ask the seat's bot, apply the index. The listing also holds the
bot to the rules the tree's series test does: it counts allocations inside every call and
plays every game twice.

<details>
<summary>Full listing: src/main.rs, a four-seat table for an outside crate</summary>

```rust
//! `my-bot NAME FIRST_SEED LAST_SEED`: four-seat Commander games on the fixed
//! decks, NAME in each seat in turn and the default bot in the other three.

gx_alloc::install!();

use std::process::ExitCode;

use gx_bench::real_cmdr::{self, RealCmdr};
use gx_core::control::game::{Options, Setup};
use gx_core::control::{Ctx, Decision, Env, Outcome, StoreRng, apply, commander, step};
use gx_core::legal;
use gx_encode::facts::CardFacts;
use gx_encode::{Pending, Registry, kit};
use gx_infer::net::NetHeader;
use gx_policy::seed::decision_seed;
use gx_policy::{Attach, Hbot, Policy, answer_with_facts};
use gx_prog::format::FormatId;
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::store::n4;
use gx_view::ce::part::Program;
use gx_view::derive::Buffer;
use my_bot::berserk::Berserk;
use my_bot::linear::Linear;
use my_bot::tally::{TALLY, Tally};

type St = n4::Store;
type Dv = n4::Derived;
const N: usize = n4::N;
/// Decisions after which a game counts as capped.
const CAP: u64 = 20_000;
/// The encoder kit runs at every `EVERY`th decision.
const EVERY: u64 = 997;

/// The names this crate can seat: its own registry.
fn bot(name: &str) -> Option<Box<dyn Policy>> {
    match name {
        "berserk" => Some(Box::new(Berserk::new())),
        "linear" => Some(Box::new(Linear::new())),
        "hbot" => Some(Box::new(Hbot::new())),
        _ => None,
    }
}

/// `candidate` in `seat`, the default bot in the other seats.
fn table(candidate: &str, seat: usize) -> Result<[Box<dyn Policy>; N], String> {
    let mut v = Vec::with_capacity(N);
    for s in 0..N {
        let name = if s == seat { candidate } else { "hbot" };
        v.push(bot(name).ok_or_else(|| format!("no bot called {name}"))?);
    }
    v.try_into().map_err(|_| "four seats".to_owned())
}

/// What one game left behind.
struct Played {
    decisions: u64,
    capped: bool,
    /// One bit per winning seat; 0 for a draw.
    winners: u8,
    /// A hash of every (seat, answer): one game twice gives one value.
    answers: u64,
    /// Seat views the encoder kit checked.
    kit_views: u32,
}

/// The legal list of `dec`.
fn codes(g: &mut St, d: &mut Dv, x: &mut Scratch, book: &impl Program, dec: &Decision) -> Vec<u32> {
    if let Some(c) = legal::posed(&*x, &*g, dec) {
        return c.to_vec();
    }
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, book, &mut *x);
    let mut log = ();
    let mut cx = Ctx::<NoJournal, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
    let Some(f) = cx.frame(dec.frame) else {
        return Vec::new();
    };
    let mut out = vec![0u32; usize::from(dec.count)];
    legal::enumerate(&mut cx, f, dec.kind, &mut legal::Sink::all(&mut out));
    out
}

/// Plays `seed` with `pols` seated by index; with `check_kit`, also runs the
/// encoder kit over `Tally` at sampled decisions.
fn play(
    c: &RealCmdr,
    facts: &CardFacts,
    seed: u64,
    pols: &mut [Box<dyn Policy>; N],
    check_kit: bool,
) -> Result<Played, String> {
    for (s, p) in pols.iter_mut().enumerate() {
        p.reset(seed, s as u8);
    }
    let (mut g, mut d, mut x) = (
        Box::new(St::EMPTY),
        Box::new(Dv::ZERO),
        Box::new(Scratch::ZERO),
    );
    g.set_rng(&Xoshiro256::from_seed(seed));
    let decks: [&[u16]; N] = core::array::from_fn(|i| c.decks[i].as_slice());
    let cmds: [&[u16]; N] = core::array::from_fn(|i| core::slice::from_ref(&c.commanders[i]));
    // Life 0: the format row's starting life for the seat count (CR 903.7).
    let setup = Setup {
        decks: &decks,
        life: 0,
        format: FormatId::Commander as u8,
    };
    {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &c.book, &mut *x);
        let mut log = ();
        let mut cx = Ctx::<NoJournal, (), St, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);
        commander::start_with(&mut cx, &setup, &cmds, Options { autopay: true })
            .map_err(|e| format!("start refused: {e:?}"))?;
    }
    let mut next = {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &c.book, &mut *x);
        step::<NoJournal, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env)
    };
    let mut ordinal = [0u32; N];
    let mut out = Played {
        decisions: 0,
        capped: false,
        winners: 0,
        answers: 0xcbf2_9ce4_8422_2325,
        kit_views: 0,
    };
    loop {
        let dec = match next {
            Ok(Outcome::Decision(dec)) => dec,
            Ok(Outcome::Over) => {
                out.winners = g.header.seat_fields[core::mem::offset_of!(SeatHeader, winners)];
                return Ok(out);
            }
            Ok(Outcome::Halt(k)) => return Err(format!("halted at {k:?}")),
            Err(e) => return Err(format!("the engine refused: {e:?}")),
        };
        if out.decisions >= CAP {
            out.capped = true;
            return Ok(out);
        }
        let seat = usize::from(dec.answerer);
        let list = codes(&mut g, &mut d, &mut x, &c.book, &dec);
        if check_kit && out.decisions.is_multiple_of(EVERY) {
            let p = Pending::of(&dec, &list);
            let r = kit::check_seat::<St, Dv>(&Tally, &mut *g, None, Some(&p), out.decisions)
                .map_err(|f| format!("kit: {} seat {}: {}", f.encoder, f.seat, f.what))?;
            out.kit_views += r.views;
        }
        let cx = gx_policy::Ctx {
            seed: decision_seed(seed, dec.answerer, u64::from(ordinal[seat])),
            seat: dec.answerer,
            ordinal: ordinal[seat],
            turn: g.turn_plan.turn_no,
        };
        // The derived numbers, for a bot whose `Info::needs_chars` is set.
        let chars = if pols[seat].info().needs_chars {
            gx_view::chars::pull(&*g, &mut *d, &c.book, &mut *x)
                .ok()
                .map(|_| d.view())
        } else {
            None
        };
        let attach = Attach {
            names: c.book.choosable_names(),
            facts: Some(facts),
        };
        // The rule "no allocation inside `choose`", checked at every call.
        let armed = gx_alloc::check::arm();
        let i = answer_with_facts(&mut *pols[seat], &mut *g, chars, &dec, &list, &cx, attach);
        if armed.disarm() != 0 {
            return Err(format!("seat {seat} allocated inside choose"));
        }
        ordinal[seat] += 1;
        out.decisions += 1;
        out.answers = (out.answers ^ (u64::from(dec.answerer) << 16 | u64::from(i)))
            .wrapping_mul(0x0100_0000_01b3);
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &c.book, &mut *x);
        next = apply::<NoJournal, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env, dec.tag, i);
    }
}

fn run(candidate: &str, lo: u64, hi: u64) -> Result<(), String> {
    // A net names its encoder and schema hash; loading it resolves both
    // against a registry this crate builds and owns.
    let mut encoders = Registry::builtin();
    encoders
        .register_seat(Box::new(Tally))
        .map_err(|e| format!("register: {e:?}"))?;
    let enc = NetHeader::new(TALLY.name, TALLY.hash())
        .resolve_seat(&encoders)
        .map_err(|e| format!("net header: {e:?}"))?;
    let (name, hash) = (enc.schema().name, enc.schema().hash());
    println!("encoder {name} resolves at hash {hash:016x}");

    let c = real_cmdr::load_fixed()
        .map_err(|m| format!("card data is {m:?}: set GX_ORACLE_DIR to the release directory"))?;
    let facts = CardFacts::build(&c.book, u16::try_from(c.book.len()).unwrap_or(u16::MAX));
    let (mut games, mut capped, mut share, mut views) = (0u32, 0u32, 0f64, 0u32);
    for seed in lo..=hi {
        for seat in 0..N {
            let p = play(&c, &facts, seed, &mut table(candidate, seat)?, seat == 0)?;
            // The same game again, alone, gives the same answers.
            let q = play(&c, &facts, seed, &mut table(candidate, seat)?, false)?;
            if q.answers != p.answers {
                return Err(format!("seed {seed} seat {seat}: the replay differs"));
            }
            games += 1;
            capped += u32::from(p.capped);
            views += p.kit_views;
            if p.winners & (1 << seat) != 0 {
                share += 1.0 / f64::from(p.winners.count_ones());
            }
            let won: Vec<usize> = (0..N).filter(|s| p.winners & (1 << s) != 0).collect();
            println!(
                "seed {seed}, {candidate} in seat {seat}: {} decisions, won by seat {won:?}, answers {:016x}",
                p.decisions, p.answers
            );
        }
    }
    println!(
        "{candidate} vs hbot, seeds {lo}..{hi}: {games} games, {capped} capped, win share {:.4}; \
         every game replayed the same; kit: {views} encoder views, 0 failures",
        share / f64::from(games)
    );
    Ok(())
}

fn main() -> ExitCode {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let (Some(name), Some(lo), Some(hi)) = (
        a.first(),
        a.get(1).and_then(|s| s.parse().ok()),
        a.get(2).and_then(|s| s.parse().ok()),
    ) else {
        eprintln!("usage: my-bot <berserk|linear|hbot> FIRST_SEED LAST_SEED");
        return ExitCode::from(2);
    };
    match run(name, lo, hi) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("my-bot: {e}");
            ExitCode::FAILURE
        }
    }
}
```

</details>

```sh
cargo run --release -- berserk 1 3
```

```text
encoder mybot/tally resolves at hash 42e7e07fb4d8008d
seed 1, berserk in seat 0: 3296 decisions, won by seat [3], answers 67f2181b87f02fc4
seed 1, berserk in seat 1: 3132 decisions, won by seat [3], answers 4338eae7eb865b89
... ten more games ...
berserk vs hbot, seeds 1..3: 12 games, 0 capped, win share 0.1667;
  every game replayed the same; kit: 52 encoder views, 0 failures
```

The last line is the result: twelve games on three seeds, none capped, every game the same
when played again, and the encoder of B5 clean. This loop reports a win share and nothing
more. For the intervals, the places and the report file of A5, copy the bot into a checkout
and follow A1 to A5 there without opening a pull request; that is the second workaround.

### B5. An encoder of your own

An encoder turns a seat's view into rows of integers for a net. Its registry **is** a value
you build, so this half needs no workaround. `src/tally.rs` in the crate above is the
plug-in encoder of gaussian's own test, renamed (`crates/gx-encode/tests/conformance.rs`,
`Counts`: a `Schema` constant, `encode`, `encode_options`). Three calls put it to work, all
in the listing of B4:

| Call | What it does |
|---|---|
| `Registry::builtin()` then `register_seat(Box::new(Tally))` | your registry: the reference encoder `rows/1` and yours |
| `NetHeader::new(TALLY.name, TALLY.hash()).resolve_seat(&encoders)` | what loading a net does: the name and schema hash a net was trained under must match a registered encoder, or the load is refused |
| `kit::check_seat(&Tally, store, None, Some(&pending), seed)` | the conformance kit at one decision, for every seat: bounds, refusals, no allocation, and the same bytes after every card the seat cannot see is shuffled |

The run of B4 printed `encoder mybot/tally resolves at hash 42e7e07fb4d8008d` and checked
52 seat views with no failure. The kit needs the counting allocator, which is the
`gx_alloc::install!();` line at the top of `main.rs`.

### B6. A net, today

gaussian has no model trait and no net file loader yet ([Writing a bot, section 5](bot-authors.md#5-plugging-into-the-evaluation-interface)).
What works today is a bot that holds its weights: it encodes inside `choose` into a buffer
of fixed size, scores the rows and answers the best one. `src/linear.rs` is a struct with
the default bot (`inner`) and `weights: [i32; W]`, one weight per column of an option row
of the reference encoder (`W` is `gx_encode::rows::OPTION_W`, and `ROWS` is 1,024, the most
rows it writes). Its `Info`, `reset` and constructor are `berserk`'s; this is its `choose`:

```rust
fn choose(&mut self, v: &SeatView<'_>, p: &Pending<'_>, cx: &Ctx) -> u16 {
    let base = self.inner.choose(v, p, cx);
    if p.kind != DecisionKind::DeclareAttackers {
        return base;
    }
    // A fixed buffer on the stack: `choose` never allocates.
    let mut cells = [0i32; ROWS * W];
    let Ok(n) = Rows1.encode_options(v, p, &mut cells) else {
        return base;
    };
    let mut best = (i64::MIN, base);
    for (i, row) in cells.as_chunks::<W>().0.iter().take(n).enumerate() {
        let score: i64 = row
            .iter()
            .zip(&self.weights)
            .map(|(&c, &w)| i64::from(c) * i64::from(w))
            .sum();
        // Strictly greater: the first of equal rows wins.
        if score > best.0 {
            best = (score, u16::try_from(i).unwrap_or(base));
        }
    }
    best.1
}
```

The one weight that is not zero is -1 on the `class` column, which makes an attack row
outscore the row that ends the declaration: `berserk`, written as a scorer.
`cargo run --release -- linear 1 3` printed the same twelve `answers` values as the run in
B4, so the two bots played the same games, decision for decision. A real net replaces the
weights and the scoring loop and keeps the shape: fixed buffers, integers, no allocation.

## The planned seam

Nothing below is on main, and nothing here has a date.

| Seam | What it removes |
|---|---|
| a policy registry that is a value, handed to the runners, and the paired harness as a library | B4's listing: your `main` registers the bot and calls the harness |
| `[[seat]] policy = "<name>"` for any registered bot, one policy per seat | the "no" in the run-file row for both tracks |
| the bot checks of A3 as one public call | the armed loop and the replay you copy today |
| the model trait, the net file and the evaluator ([page 24](blog/24-one-interface-for-nets.md), [page 25](blog/25-belief-signals-mixing.md), [roadmap](roadmap.md)) | B6's hand-held weights |
| an adapter for a bot written against another engine's own decision interface | porting such a bot to `Policy` by hand |

<details>
<summary>Where it lives</summary>

- The trait, `answer_with_facts` and the names: `crates/gx-policy/src/lib.rs`, `registry.rs`;
  the tests that pin them: `tests/game.rs`, `tests/random.rs`.
- The paired harness: `crates/gx-search/examples/pair/`; the `play` runner's names:
  `crates/gx-bench/examples/play/mod.rs`.
- Encoders, their registry and the kit: `crates/gx-encode/src/`; the net header:
  `crates/gx-infer/src/net.rs`; where a build looks for card data: `crates/gx-front/src/ogram.rs`.

</details>
