# Writing a bot and registering it, step by step

There are two ways to put your own player at a gaussian table. You can write a **heuristic
bot**: start from the default bot, keep what it does well and replace the decisions you care
about with your own rules. Or you can plug into the **evaluation interface**: supply an
encoder, a signal, a mixer or a net, and let a search or a policy call it. This page writes
one bot and seats it at a four-seat table through gaussian's own interface: the
`gx_policy::Policy` trait, the encoder registry and the net header. What a bot is, its
trait and its determinism rules are on [Bots and policies](policies.md#what-a-bot-is);
the design is [Policies](hld/26-policies.md), [Encoders](hld/22-encoders.md),
and, for the leaf evaluator and the net contract, [The search bot and its nets](search-bot.md).

There are two tracks. In **track A** the bot lives in the gaussian tree, as a contributor's
does. In **track B** it lives in a crate of your own, built against a pinned gaussian commit.
Every command and listing on this page was run at commit `d2a0409e3` (track B's B1 and B4 at
`596cdf8f7`), and each step says what does not work yet.

<figure class="strip"><ol>
<li><b>Write the bot</b><span>one trait, one file</span></li>
<li class="hi"><b>Give it a name</b><span>where the tracks differ</span></li>
<li><b>Hold it to the rules</b><span>no allocation, same game twice</span></li>
<li><b>Play paired games</b><span>each seat in turn, same deals</span></li>
<li><b>Add an encoder and weights</b><span>if it carries a net</span></li>
</ol><figcaption>Both tracks take the same five steps. They differ at the second: a bot in the tree is added to the registry's source, a bot in a crate of your own is registered into a registry value.</figcaption></figure>

<!-- main-table -->

| Step | Track A: in the tree | Track B: your own crate |
|---|---|---|
| implement `Policy` | a file in `crates/gx-policy/src/` | the same file with `gx_policy::` imports |
| a name the paired harness seats | yes, by the registry lines | yes: register it into a `Policies` value ([B4](#b4-register-it-check-it-play-it)) |
| the bot conformance checks | yes, the series test of A3 | yes: `gx_run::botkit::check` ([B4](#b4-register-it-check-it-play-it)) |
| a seat at a served table | yes, as `native-<name>` | no |
| a name in a run file | yes: `[[seat]] policy = "<name>"`, once the name is in the registry ([A6](#a6-where-else-the-name-works)) | yes: build a `Policies` and pass it to the runner's `RunFile::read` and `execute` |
| your own encoder, held to the kit | yes | yes: the encoder registry is a value you build |
| a net | `gx_infer::Model` and `gxnet/2` (`mlp/1`, `mlp/2`, `mlp/3`, `attn/1`) or `UdsBatchClient` ([Using and training nets](net-howto.md)) | the same, plus custom `Arch` in `Archs` |

The seams that turn each remaining "no" into a "yes" are designed and not built ([the planned seam](#the-planned-seam)).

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

## The example: `berserk`

The default bot is `gx_policy::Hbot`. It is a public type, it is `Copy`, and it is itself
a `Policy`, so your bot can hold one and ask it. That is what inheriting means today: you
own whole decisions, and the default bot answers the rest. This bot plays as the default
bot does, except that every creature that can attack does:

```rust
//! `berserk`: the default bot, except that every creature that can attack does.

use gx_core::control::DecisionKind;
use gx_core::legal::{class, class_of};
use gx_encode::{Pending, SeatView};

use crate::{Ctx, Hbot, Info, Policy, Tier};

/// The default bot with one stage replaced.
#[derive(Clone, Copy, Debug)]
pub struct Berserk {
    inner: Hbot,
}

/// `berserk`'s description: what the default bot needs, under a new name.
pub static INFO: Info = Info {
    name: "berserk",
    tier: Tier::Experimental,
    needs_autopay: true,
    needs_chars: true,
    memory_bytes: core::mem::size_of::<Berserk>() as u16,
};

impl Berserk {
    /// A fresh `berserk`.
    pub const fn new() -> Self {
        Berserk { inner: Hbot::new() }
    }
}

impl Default for Berserk {
    fn default() -> Self {
        Berserk::new()
    }
}

impl Policy for Berserk {
    fn info(&self) -> &'static Info {
        &INFO
    }

    fn reset(&mut self, seed: u64, seat: u8) {
        self.inner.reset(seed, seat);
    }

    fn choose(&mut self, v: &SeatView<'_>, p: &Pending<'_>, cx: &Ctx) -> u16 {
        // Ask the default bot at every decision, so its memory stays in step.
        let base = self.inner.choose(v, p, cx);
        if p.kind != DecisionKind::DeclareAttackers {
            return base;
        }
        // CR 508.1: declare the first listed attacker; when none is left, finish.
        let pick = |k: u8| p.codes.iter().position(|&c| class_of(c) == k);
        pick(class::ATTACK)
            .or_else(|| pick(class::DONE))
            .and_then(|i| u16::try_from(i).ok())
            .unwrap_or(base)
    }
}
```

Two things in it are the pattern, not this bot. **Ask the inner bot at every decision, even
the ones you override**: the default bot keeps memory across a turn (its block plan, what it
has activated), and a bot that is skipped goes stale. The trait's `forced` hook, which a
search walk offers a decision with one legal action, defaults to `false`, so such a decision
is asked too; override it only to forward to the inner bot. And **read the decision, not the
engine**: `p.kind` says what is asked, `class_of(code)` what each listed action is, and
attackers are posed one creature at a time, so "attack with everything" is "take the first
attack listed until none is". A7 lists what else a wrapper copies and keeps.

**What inheriting cannot do yet.** The default bot's stages (which land to play, how casts
are ranked, how blocks are planned) and the board tables they share are private to its
module. You can replace a whole kind of decision, as above; you cannot replace one stage's
ranking and keep the rest of that stage, or reuse its tables in your own rule. The seam
that would allow it, public stage hooks on the default bot that read shared signals, is
proposed and not on main ([the leaf evaluator](search-bot.md#the-leaf-evaluator) has the signals).

## Track A: a bot in the gaussian tree

The example is `berserk`, above: the default bot, except that every creature that can attack does.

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

On main today the same `impl` also forwards `forced` (since #2571). `berserk` does not override it, and the trait's default answers `false` ("ask as usual"), so at `d2a0409e3` the nine lines above are enough. On main the `match` in `Baseline::forced` names every variant, so a new bot also needs a tenth line there: `Baseline::Berserk(p) => p.forced(kind),`.

</details>

### A3. Add it to the tests that pin the names

Two tests list every registered name, so that a name cannot appear without a test. With
only the lines of A2 they fail:

```text
thread 'every_baseline_has_a_series_test' panicked at crates/gx-policy/tests/game.rs:80:5:
assertion `left == right` failed
  left: ["first", "random", "fixed", "fixed-commander", "heuristic", "hbot", "hbot-v1", "hbot-v3", "berserk"]
 right: ["first", "random", "fixed", "fixed-commander", "heuristic", "hbot", "hbot-v1", "hbot-v3"]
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
cargo test --release -p gx-policy --test tests -- \
  the_registry_names_every_baseline every_baseline_has_a_series_test berserk_plays_alone
```

```text
test every_baseline_has_a_series_test ... ok
test berserk_plays_alone_as_in_a_series_shard_f ... ok
test the_registry_names_every_baseline ... ok
```

Test only the crate you changed; the pull request check runs the rest. The same checks, and a replay
of the first game, are also one public call, `gx_run::botkit::check`; B4 runs it on a bot
in a crate of its own.

### A5. Play paired games

```sh
cargo run --release -p gx-run --bin pair -- \
  --self-check berserk --seeds 1..3 --commit $(git rev-parse --short HEAD)
cargo run --release -p gx-run --bin pair -- \
  --candidate berserk --field hbot --seeds 1..10 --commit $(git rev-parse --short HEAD)
```

The first command seats the bot against itself and checks the pairing: every seat must
score exactly the null. The second is the comparison. Their last lines (from before the
#6251 re-baseline of game seeds; a later build plays other games for seeds 1..10, see
[seeding](seeding.md#seeding-a-series-of-games)):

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

To put four different arms at one table, name them in seat order:

```sh
cargo run --release -p gx-run --bin pair -- \
  --seats hbot,heuristic,search-tree-25,search-tree-100 --seeds 1..10 --commit $(git rev-parse --short HEAD)
```

Each seed is played four times, the seat order turned one place each time, so every arm
plays every seat on the same deal. Each arm gets the two lines above (win share and place
against 0.25 and 2.5, then block spread, t interval and detectable), and `--seq DELTA` gives
each arm its own verdict, the run stopping once every arm has one. Every number of that read
is a setting, today's value its default, given as a flag (`--seq-alpha`, `--seq-beta`,
`--seq-start`, `--seq-cap`, `--seq-bounds wald|trunc` with `--seq-accept-at` and `--seq-cut-at`)
or as a key of a `[rule]` table (`--rule FILE`), never both
([the rule table](eval/README.md#the-rule-table)). The report,
`target/pair/seats-<W>-<X>-<Y>-<Z>-<A>-<B>.json`, has `"kind": "seats"` and one entry per arm
under `arms`, with its win share at each seat in `by_seat`. Identical arms rotate the
decks across seats by `(seed + rotation) % S` for self-play so no deck is pinned to one seat;
pass `--seats-self-check` to skip deck rotation and check the pairing, as `--self-check` does.
Pass `--game-seats S` (`2..=4`, default `4`) to play fewer seats on the same `n4` layout: the
first `S` fixed decks (or `S` `--lists` decks), `S` rotations, and nulls `1/S` and `(S + 1) / 2`
(`0.5` and `1.5` at two seats). `--candidate` and `--field` work as before and cannot be
combined with `--seats`.
Pass `--turns N` to end a game still going past turn `N` as capped (no cap by default),
`--count-allocs` to count the engine's allocations in every apply, and `--summary` to print,
as the last line, one JSON object of the run's games: `games`, `ended`, `deccap`, `turncap`,
`stalled` (an error or a halt), `capacity_stalled` (games in which the engine counted a
capacity stall), `allocs` and `max_turn_choices` (the most real choices one turn of any
game had, CR 733.3). `--summary` counts the process, so a `--batch` refuses it.
An engine error in `pair` or `play` lists the deck list, seed and rotation and fails the run
(capacity stalls remain counted stops). `pair --batch` runs several jobs in one process with card
data and repeated net files loaded once; `--record` and `--train-record` run in parallel under
`--jobs N` with the same output bytes as one job, and `--train-record` also records `clair-`
arms under `gxtrain/1.2` (recording seat views with the search sight in the header). `--cpu-limit`
warns when a game's dearest legal listing or apply exceeds the bound. While a run is active, `pair`
and `play` write `<out>.live.json`, queried by `live` or served read-only by `live --serve`.

### A6. Where else the name works

- **A served table.** `gx-server` accepts the seat kind `native-berserk` as soon as the name
  is in the registry, and answers for the seat in process from its own view
  (`crates/gx-server/src/table.rs`, `kind_ok`; `bot.rs`, `Policy::Native`).
- **A run file.** `play` seats any name of the registry, one per seat
  ([run files](../runs/README.md)):

```toml
[game]
autopay = true          # a bot whose Info::needs_autopay is set needs it

[[seat]]
policy = "berserk"
# three more [[seat]] entries, any registered names
```

  `runs/policy-smoke.toml` is the suite that plays one bot against three others. A name the
  registry does not hold is refused with the list of names:

```text
berserk.toml:12: unknown policy `berserk`; valid: commander, uniform, search, first, random, ...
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
gx-policy = { git = "https://github.com/mtg-by-numbers/gaussian", rev = "596cdf8f7" }
gx-encode = { git = "https://github.com/mtg-by-numbers/gaussian", rev = "596cdf8f7" }
gx-core = { git = "https://github.com/mtg-by-numbers/gaussian", rev = "596cdf8f7" }
gx-run = { git = "https://github.com/mtg-by-numbers/gaussian", rev = "596cdf8f7" }
gx-alloc = { git = "https://github.com/mtg-by-numbers/gaussian", rev = "596cdf8f7" }

[profile.release]
lto = "fat"
codegen-units = 1
```

`gx-policy`, `gx-encode` and `gx-core` are what a bot needs. `gx-run` has the runners and
the bot conformance kit, and `gx-alloc` the allocator that counts. Add `gx-infer` for the
net header of B5. Use the Rust version in gaussian's `rust-toolchain.toml`. The release
profile is copied from gaussian's own, because a profile is not inherited from a
dependency. Use the commit you pinned in "Before either track"; B4 was run at `596cdf8f7`.

### B2. The bot

`src/berserk.rs` is the file of track A with one line changed: `use crate::{...}` becomes
`use gx_policy::{Ctx, Hbot, Info, Policy, Tier};`. `cargo check` passes at this point.

### B3. Card data

A crate outside the tree has no `.cards` directory, so name the release directory that
`tools/cards/fetch.sh` printed (run it once in any gaussian checkout at the same commit):

```sh
export GX_ORACLE_DIR=$HOME/.cache/gaussian/oracle-grammar/<the directory fetch.sh printed>
```

### B4. Register it, check it, play it

The registry is a value, `gx_policy::Policies`: start from the built-in bots, register
yours, and hand the value to the paired harness. The same `main` runs the conformance kit,
`gx_run::botkit::check`, which plays real four-seat games with the bot in every seat and
fails on an allocation inside `choose`, an index past the legal list, a game that differs
when played alone and as one of a series, and a game that differs when played again.
The kit asks the bot as the paired harness does: when the bot's `Info` sets `needs_chars` it
gets the derived characteristics view (types, power, toughness), and every decision carries
the card-name shortlist and the printed card facts, so a bot that reads them is checked on
the game it plays. The kit calls `choose` itself, so an answer past the list is reported,
not clamped; the allocation arm covers `choose` only, and the characteristics pull before it
runs unarmed, as a driver's does.


```rust
//! `my-bot kit` holds the bot to the rules; any other arguments are the paired harness's.

gx_alloc::install!();

mod berserk;

use std::process::ExitCode;

use gx_run::botkit::{self, Cfg};

fn main() -> ExitCode {
    let mut policies = gx_policy::Policies::builtin();
    policies
        .register(|| Box::new(berserk::Berserk::new()))
        .expect("a free name");
    if std::env::args().nth(1).as_deref() == Some("kit") {
        let make = || policies.make("berserk").expect("registered above");
        return match botkit::check(&make, &Cfg::default()) {
            Ok(r) => {
                println!("kit: berserk passes: {} games, {} decisions, {} capped",
                    r.games, r.decisions, r.capped);
                ExitCode::SUCCESS
            }
            Err(f) => {
                eprintln!("kit: berserk fails: {f:?}");
                ExitCode::FAILURE
            }
        };
    }
    gx_run::pair::main_with(&policies)
}
```

`register` names the bot by its `Info`, and refuses an empty name or one already taken.
The kit needs the counting allocator, which is the `gx_alloc::install!();` line; without it
the kit refuses to run.

```sh
cargo run --release -- kit
cargo run --release -- --candidate berserk --field hbot --seeds 1..3 --commit 596cdf8f7
```

```text
kit: berserk passes: 7 games, 8781 decisions, 0 capped
pair: berserk vs hbot, seeds 1..3, 12 games (0 capped, 0 stalled, 46447 decisions),
  win share 0.1667 [0.0033, 0.3300] (null 0.25) spans the null;
  place 3.0833 [2.6512, 3.5155] (null 2.5) clears the null -> target/pair/berserk-vs-hbot-1-3.json
```

The second command is A5's, with the same flags, the same report file and the same
intervals; `--self-check berserk` works too. A name the registry does not hold is refused
with the list of every name it does.

### B5. An encoder of your own

An encoder turns a seat's view into rows of integers for a net. Its registry **is** a value
you build, so this half needs no workaround. `src/tally.rs` in the crate above is the
plug-in encoder of gaussian's own test, renamed (`crates/gx-encode/tests/conformance.rs`,
`Counts`: a `Schema` constant, `encode`, `encode_options`). Three calls put it to work, in a
`main` of your own (with `gx-infer` added for the header):

| Call | What it does |
|---|---|
| `Registry::builtin()` then `register_seat(Box::new(Tally))` | your registry: the built-in encoders `rows/1`, `rows/2` and `rows/4`, and yours |
| `NetHeader::new(TALLY.name, TALLY.hash()).resolve_seat(&encoders)` | what loading a net does: the name and schema hash a net was trained under must match a registered encoder, or the load is refused |
| `kit::check_seat(&Tally, store, None, Some(&pending), seed)` | the conformance kit at one decision, for every seat: bounds, refusals, no allocation, and the same bytes after every card the seat cannot see is shuffled |

At commit `d2a0409e3`, a table loop of its own made those calls, printed `encoder
mybot/tally resolves at hash 42e7e07fb4d8008d` and checked 52 seat views with no failure. The kit needs the counting allocator, which is the
`gx_alloc::install!();` line at the top of `main.rs`.

### B6. A net, on main

The `Model` trait (`gx_infer::Model`), the `gxnet/2` loader (`gx_infer::load`), built-in architectures (`uniform/1`, `mlp/1`, `mlp/2`, `mlp/3`, `attn/1`), the model conformance kit (`gx_infer::kit::check`) and the CPU trainer (`gx-train`) are all on main; [Using and training nets](net-howto.md) walks through seating an existing `.gxn`, training a built-in net, exporting from PyTorch, implementing a custom `Arch`, and attaching a GPU/Python model over `UdsBatchClient` or `gx-spellbench`.

If you instead want a minimal inline linear scorer inside a `Policy` with no net file at all, `src/linear.rs` shows the shape: a struct holding the default bot (`inner`) and `weights: [i32; W]`, one weight per column of an option row of the reference encoder (`W` is `gx_encode::rows::OPTION_W`, and `ROWS` is 1,024, the most rows it writes). Its `Info`, `reset` and constructor are `berserk`'s; this is its `choose`:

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
At commit `d2a0409e3`, a table loop played it and `berserk` on seeds 1..3 and recorded the
same answers, so the two bots played the same games, decision for decision. A real net replaces the
weights and the scoring loop and keeps the shape: fixed buffers, integers, no allocation.

## Plugging into the evaluation interface

A search does not ask a bot what to play; it asks an **evaluator** what a position is
worth and which options look promising. The evaluator is a composition: a belief about
hidden cards, a set of named signals, and a mixer
([the leaf evaluator](search-bot.md#the-leaf-evaluator)). A net is one possible part.

| Part | State | Where |
|---|---|---|
| `SeatEncoder`, `Schema`, `Registry`, the conformance kit, the reference encoder `rows/1` | on main | [Encoders](hld/22-encoders.md) |
| `NetHeader`: a net names its encoder and schema hash, checked at load | on main, types only | `crates/gx-infer/src/net.rs` |
| Leaf evaluator: seven signals, the `fixed` mixer, the `shares` normaliser; belief reserved | on main | `crates/gx-search/src/eval.rs`, [the leaf evaluator](search-bot.md#the-leaf-evaluator) |
| The `Model` trait, the `gxnet/2` file, `mlp/1`, `mlp/2`, `mlp/3`, `attn/1`, the trainer | on main | `crates/gx-infer`, `crates/gx-train`, [Using and training nets](net-howto.md) |
| Net as a search leaf signal and prior; `[seat.eval]` keys | on main, opt-in | [runs/README.md](../runs/README.md#search-settings) |

**What works today: your own encoder.** Implement `SeatEncoder`, describe its output in a
`Schema`, and register it into a `Registry` you are handed. The repository's own test does
exactly this with an encoder the built-in registry has never heard of, then runs the kit
over real four-seat games and resolves a net header against it:

```sh
cargo test --release -p gx-encode --test tests conformance::
cargo test --release -p gx-infer --test tests net_header::
```

At `d2a0409e3` the first runs three tests and the second five, and all pass. The kit is the bar an outside encoder has to clear: no allocation, every
bound kept, and the same bytes after every card the seat cannot see has been shuffled.

**What you would write once the rest lands.** A heuristic author writes a signal (one named
measurement per seat, seat on seat, or per option) or a mixer (weights by game stage or
archetype); a learned author wraps a model as a signal, or trains a mixer or a belief on game
results. Each part would register by name, a run file would pick the mix, and the paired
harness would measure one part on and off. The first step on the roadmap is the evaluator
interface with today's hand-written leaf as its first body.

## The planned seam

Still planned with no date: pluggable heuristic signals, custom mixers and belief models in the evaluator registry (beyond the built-in seven signals, `fixed` mixer and `net:<head>` slots), and an adapter for a bot written against another engine's own decision interface (which removes porting such a bot to `Policy` by hand). The `Model` trait, `gxnet/2` loader and `Archs` registry are already on main ([Using and training nets](net-howto.md)).

<details>
<summary>Where it lives</summary>

- The trait, `answer_with_facts` and the names: `crates/gx-policy/src/lib.rs`, `registry.rs`;
  the tests that pin them: `tests/game.rs`, `tests/random.rs`.
- The registry value: `crates/gx-policy/src/registry/policies.rs`; the bot conformance kit:
  `crates/gx-run/src/botkit.rs`.
- The paired harness: `crates/gx-run/src/pair/`; the `play` runner's names:
  `crates/gx-bench/examples/play/mod.rs`.
- Encoders, their registry and the kit: `crates/gx-encode/src/`; the net header:
  `crates/gx-infer/src/net.rs`; where a build looks for card data: `crates/gx-front/src/ogram.rs`.

</details>
