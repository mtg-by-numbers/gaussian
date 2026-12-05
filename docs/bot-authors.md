# Writing a bot

There are two ways to put your own player at a gaussian table. You can write a **heuristic
bot**: start from the default bot, keep what it does well and replace the decisions you
care about with your own rules. Or you can plug into the **evaluation interface**: supply
an encoder, a signal, a mixer or a net, and let a search or a policy call it. This page
walks through both, with code that was compiled and played at commit `7d3dc69f2`, and says
plainly which steps work on main today and which wait for a seam that is only designed.

<figure class="strip"><ol>
<li><b>Engine poses a decision</b><span>one seat, a legal list</span></li>
<li class="hi"><b>Your bot is asked</b><span>seat view, decision, context</span></li>
<li><b>The default bot is asked</b><span>inside yours, every time</span></li>
<li class="hi"><b>Your rule may override</b><span>only the decisions you own</span></li>
<li><b>Driver applies an index</b><span>clamped to the list</span></li>
</ol><figcaption>A bot that inherits is a bot that asks the default bot first and overrides the decisions it owns.</figcaption></figure>

| You want to | You write | Works on main today |
|---|---|---|
| change how the default bot plays some decisions | a `Policy` that wraps `Hbot` | yes, in a checkout; see sections 2 and 3 |
| ship a bot as your own crate | the same `Policy`, built against a pinned commit | it compiles; no runner seats it by name yet (section 4) |
| feed a search your own judgement of a position | a signal or a mixer | planned (section 5) |
| play a trained net | an encoder today; a model, a net file and run-file keys | the encoder half (section 5) |

The design behind this page is [Policies](hld/26-policies.md), [Encoders](hld/22-encoders.md),
[One interface for many nets](blog/24-one-interface-for-nets.md) and, for what an evaluation
is made of, [What a position is worth](blog/25-belief-signals-mixing.md).

## 1. What a bot is

A bot implements one trait, `gx_policy::Policy`. It is asked one decision at a time and
answers with the index of one legal action.

```rust
pub trait Policy {
    fn info(&self) -> &'static Info;
    fn reset(&mut self, seed: u64, seat: u8);
    fn choose(&mut self, v: &SeatView<'_>, p: &Pending<'_>, cx: &Ctx) -> u16;
}
```

| Argument | What it holds |
|---|---|
| `SeatView` | what your seat may know: every public zone, your own hand, counts for the rest |
| `Pending` | the decision: its kind and topic, and the legal action codes in a fixed order |
| `Ctx` | the game seed, your seat, how many decisions you have answered, the turn |
| `Info` | your name, and what you need from the driver: automatic payment, derived numbers, bytes of memory |

Four rules come with the trait, and the drivers and tests hold a bot to them:

- **No hidden cards.** A `SeatView` has no path to another hand or a library. A bot that
  looks is a different trait, `ClairvoyantPolicy`, and no live table seats one.
- **No randomness of your own.** The only random number is `gx_policy::draw`, a pure
  function of the game seed, your seat and the decision's number ([Seeding](seeding.md)).
- **No allocation, no clock, no panic** inside `choose`. Memory between decisions is a
  fixed size, counted in `Info::memory_bytes` and cleared by `reset`.
- **An index, always.** Return a position in `p.codes`; return the default's answer when
  in doubt. The driver clamps an index past the end.

## 2. A bot that inherits from the default bot

The default bot is `gx_policy::Hbot`. It is a public type, it is `Copy`, and it is itself
a `Policy`, so your bot can hold one and ask it. That is what inheriting means today: you
own whole decisions, and the default bot answers the rest.

This bot plays as the default bot does, except that every creature that can attack does:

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

Three things in it are the pattern, not this bot:

- **Ask the inner bot at every decision, even the ones you override.** The default bot
  keeps memory across a turn (its block plan, what it has activated). It does the same
  with the older heuristic it falls back to. A bot that is skipped goes stale.
- **Copy the inner bot's needs into your `Info`.** The default bot needs automatic payment
  and the derived numbers; so does anything that wraps it.
- **Read the decision, not the engine.** `p.kind` and `p.topic` say what is being asked;
  `class_of(code)` says what each listed action is. Attackers are posed one creature at a
  time, so "attack with everything" is "take the first attack listed until none is".

**What inheriting cannot do yet.** The default bot's stages (which land to play, how casts
are ranked, how blocks are planned) and the board tables they share are private to its
module. You can replace a whole kind of decision, as above; you cannot replace one stage's
ranking and keep the rest of that stage, or reuse its tables in your own rule. The seam
that would allow it, public stage hooks on the default bot that read shared signals, is
proposed and not on main ([page 25](blog/25-belief-signals-mixing.md) has the signals).

## 3. Register it and play it

A runner seats a bot by name, and names come from one table, `gx_policy::registry`. Today
that table is a closed list in the gaussian tree, so this step is done in a checkout:

1. Save the bot as `crates/gx-policy/src/berserk.rs` and add `pub mod berserk;` to
   `crates/gx-policy/src/lib.rs`.
2. Add it to `crates/gx-policy/src/registry.rs`.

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

Then fetch the card data once and play paired games against the default bot:

```sh
bash tools/cards/fetch.sh
cargo run --release -p gx-search --example pair -- \
  --candidate berserk --field hbot --seeds 1..10 \
  --commit $(git rev-parse --short HEAD)
```

The run's last line is the result. This is the run made for this page:

```text
pair: berserk vs hbot, seeds 1..10, 40 games
  (0 capped, 0 stalled, 165144 decisions),
  win share 0.2250 [0.1370, 0.3130] (null 0.25) spans the null;
  place 2.9000 [2.6784, 3.1216] (null 2.5) clears the null
  -> target/pair/berserk-vs-hbot-1-10.json
```

| Field | Meaning |
|---|---|
| 40 games | ten seeds, and for each seed the candidate takes each of the four seats on the same deal |
| capped, stalled | games cut off at the decision cap, and games dropped for an engine error; both should be 0 |
| win share, null 0.25 | the candidate's share of wins; a bot equal to the field gets a quarter |
| place, null 2.5 | its mean finishing place, 1 best; an equal bot gets 2.5 |
| the interval | mean plus or minus 1.96 standard errors over the seeds; "spans the null" means no difference shown |

So over ten seeds this bot does not win more or less often than the default bot by a
margin the run can show, and it finishes in worse places. The full report is the JSON file
under `target/`, which is never committed.

**A run file cannot name it yet.** The `play` runner's `[[seat]] policy` accepts
`commander`, `uniform` and `search` today and refuses every other name
([run files](../runs/README.md)). Seating a registered bot from a run file is planned.

## 4. The same bot as your own crate

The trait is public and the crates build as dependencies, so the same file compiles in a
crate of your own, pinned to a gaussian commit:

```toml
[dependencies.gx-policy]
git = "https://github.com/mtg-by-numbers/gaussian"
rev = "7d3dc69f2"

[dependencies.gx-encode]
git = "https://github.com/mtg-by-numbers/gaussian"
rev = "7d3dc69f2"

[dependencies.gx-core]
git = "https://github.com/mtg-by-numbers/gaussian"
rev = "7d3dc69f2"
```

In the file, `use crate::{...}` becomes `use gx_policy::{...}`. A crate with these three
dependencies at that commit and that one change passed `cargo check` for this page.

What a crate of your own does not get today is a runner. No runner takes a policy it was
not built with, so you either add the registry lines in a checkout, as above, or bring your
own loop around `gx_policy::answer_with_facts`: start a game, list the legal codes, ask the
bot, apply the index. `crates/gx-bench/examples/policy_cost.rs` is that loop in one file.
The seam that removes this step is a registry passed to the runners as a value, the way
the encoder registry already is. It is proposed and not on main.

## 5. Plugging into the evaluation interface

A search does not ask a bot what to play; it asks an **evaluator** what a position is
worth and which options look promising. The evaluator is a composition: a belief about
hidden cards, a set of named signals, and a mixer
([page 25](blog/25-belief-signals-mixing.md)). A net is one possible part.

<figure class="strip"><ol>
<li><b>Encoder</b><span>seat view to rows</span></li>
<li><b>The kit</b><span>nothing hidden is read</span></li>
<li><b>Net header</b><span>names encoder and hash</span></li>
<li class="off"><b>Signal, mixer, model</b><span>your judgement</span></li>
<li class="off"><b>Run-file keys</b><span>pick parts by name</span></li>
</ol><figcaption>The encoder half of the interface (solid) is on main and testable today; the parts that carry a judgement (dashed) are designed and not built.</figcaption></figure>

| Part | State | Where |
|---|---|---|
| `SeatEncoder`, `Schema`, `Registry`, the conformance kit, the reference encoder `rows/1` | on main | [Encoders](hld/22-encoders.md) |
| `NetHeader`: a net names its encoder and schema hash, checked at load | on main, types only | `crates/gx-infer/src/net.rs` |
| Evaluator interface | an empty module; a [roadmap](roadmap.md) row | `crates/gx-infer/src/evaluator.rs` |
| Signals, mixers, belief, the model trait, the net file format | designed | pages [24](blog/24-one-interface-for-nets.md) and [25](blog/25-belief-signals-mixing.md) |
| Net as a search leaf and prior; `[seat.net]` and `[seat.eval]` keys | planned; roadmap rows | [roadmap](roadmap.md) |

**What works today: your own encoder.** Implement `SeatEncoder`, describe its output in a
`Schema`, and register it into a `Registry` you are handed. The repository's own test does
exactly this with an encoder the built-in registry has never heard of, then runs the kit
over real four-seat games and resolves a net header against it:

```sh
cargo test --release -p gx-encode --test conformance
cargo test --release -p gx-infer --test net_header
```

At `7d3dc69f2` the first runs three tests and the second five, and all pass. The kit is the bar an outside encoder has to clear: no allocation, every
bound kept, and the same bytes after every card the seat cannot see has been shuffled.

**What you would write once the rest lands.**

| Author | Writes | Reads |
|---|---|---|
| heuristic | a signal: one named measurement per seat, seat on seat, or per option | the seat view, printed card facts, the belief's chances |
| heuristic | a mixer: weights, by game stage or by archetype | the signals' outputs |
| learned | a model wrapped as a signal: a value per seat or a prior per option | an encoder's rows |
| learned | a mixer or a belief trained on game results | signals, or the view and public history |

Each part would register by name, a run file would pick the mix, and the paired harness of
section 3 would measure one part on and off. The first step on the roadmap is the
evaluator interface with today's hand-written leaf as its first body. Nothing here has a
date.

## 6. Checks before you trust a result

- **Same game alone and in a batch.** A bot that is a pure function of its inputs plays
  the same game whatever runs beside it; the repository's own bots are tested for it.
- **Paired, not pooled.** Compare two bots on the same deals with the candidate in each
  seat in turn. Ten seeds show that a bot runs; they do not rank it.
- **Pin the commit.** Rules and legal lists change between commits, and so do a bot's
  games. A result names the commit it was played at.

<details>
<summary>Where it lives</summary>

- The trait, `answer` and its variants: `crates/gx-policy/src/lib.rs`; the names: `registry.rs`.
- The default bot and its stages: `crates/gx-policy/src/hbot.rs`, `hbot/`; the heuristic it
  falls back to: `heuristic.rs`. A wrapper already in the tree: `with_facts.rs`.
- What a bot reads: `crates/gx-encode/src/view.rs` (`SeatView`, `Pending`),
  `crates/gx-encode/src/facts.rs` (printed card facts), `crates/gx-core/src/legal.rs` (action classes).
- The paired harness: `crates/gx-search/examples/pair/`; a whole driver loop in one file:
  `crates/gx-bench/examples/policy_cost.rs`.
- Encoders and the kit: `crates/gx-encode/src/encoder.rs`, `registry.rs`, `kit.rs`,
  `tests/conformance.rs`; the net header: `crates/gx-infer/src/net.rs`, `tests/net_header.rs`.

</details>
