# Building with agents

gaussian is written by an agent pipeline: one orchestrating session plans, briefs,
reviews and merges; worker agents write the code and docs. The method below holds as
long as three things do: agents work on disjoint files, a gate decides every merge, and
an independent review reads every change after it lands.

The article describes the first waves. Landing has moved on since: a pull request check (`pr`) and a merge
queue batch gate (`gate`) replace the single strict-protection gate and the rebase loop below
([23 merge queue](../hld/23-merge-queue.md), [AGENTS.md](../../AGENTS.md)).

Sources: the merged pull requests, their bodies and handoffs, and the
[dev agent feedback](../history/README.md).

## The loop

<figure class="strip"><ol>
<li><b>Plan</b><span>waves and owners, in a decision journal</span></li>
<li><b>Briefs</b><span>one per agent</span></li>
<li><b>Agents in worktrees</b><span>each writes a PR and a handoff</span></li>
<li class="hi"><b>Gate, then auto-merge</b><span>a failed gate goes back to its agent</span></li>
<li><b>Independent review</b><span>findings return as fix-forward PRs</span></li>
</ol><figcaption>Every wave runs the same loop; review comes after the merge, and what it finds goes into the next plan.</figcaption></figure>

<details>
<summary>Full numbers: the loop, 9 rows</summary>

| Piece | Rule |
|---|---|
| wave | parallel agents on **disjoint files**: one crate, frame family or view each |
| brief | self-contained: goal, files to read, files owned, done-when, the doc rules |
| handoff | a file per agent: what landed, gate result, ledger count before and after, what is left |
| gate | `tools/gate.sh` on the PR's final tree; branch protection requires it, strict |
| merge | squash auto-merge once the gate is green |
| review | an independent reviewer from a different model family, after each wave and per PR |
| fix-forward | findings become new PRs; reviews do not block merges |
| journal | every judgment call: when, call, why, "revisit if", status |
| signing | agents sign with a self-generated id such as `gx-a7f3`, never a model name |

</details>

Rules from [AGENTS.md](https://github.com/mtg-by-numbers/gaussian/blob/2eb1c23c251d97400f3e1542a61384c8fe13c918/AGENTS.md); each
PR body ends with its agent's id.

## What reviews catch

Reviews do not block a merge; their findings are fixed forward. The blockers they find
are of a few kinds:

| Kind of blocker | Example | Why it mattered |
|---|---|---|
| a missing door | `emit` had no way to write frames, and rollback left frame bytes | the control stack could not be built on it |
| replay drift | replay skipped `emit`, so it could not replay what `emit` records | logs would not round-trip |
| a lying test | a scenario passed without proving its rule | the ledger would count it |
| interface gaps | `step` and `apply` took no random source, views or working memory | every later frame would change their signatures |
| arithmetic | amounts had no sign rule; one op wrapped | negative damage or draws |

## Fix-forward, not hold

Holding every agent for one fix stalls the whole build. A blocker holds only the
agents that build on the broken interface: when `step` and `apply` lacked a random
source and views, the cast, trigger and SBA-frame agents waited; the layer and turn
agents kept going.

## What broke, and what fixed it

<!-- main-table -->
| Incident | Effect | Fix |
|---|---|---|
| strict branch protection: every merge stales the other PRs' gate results | PRs waited on gates for trees that no longer existed | the landing loop rebases every open PR before polling, and waits 45 s after each push |
| out-of-order merges | a PR merged ahead of its dependency's rebase | the same loop; merge order written into the plan |
| three agents in `derive` and `emit` at once | about 640 lines of conflicts between two designs | a fixed landing order, then a briefed integrator agent that edits files while the orchestrator drives git |
| the report job (coverage, mutants) ran on every PR | it held both self-hosted runners; gates queued behind report-only work | [#226](https://github.com/mtg-by-numbers/gaussian/pull/226): report runs on main only, one run at a time |
| a test race in the allocator pool tests | random red gates on every PR | [#208](https://github.com/mtg-by-numbers/gaussian/pull/208): serialize the pool tests |
| a spec claim stronger than the math | "one changed row always changes the hash" is false for 128 bits into 64 | corrected to one changed 8-byte word in #209 ([events and journal](../hld/03-events-journal.md#worked-example-one-door-one-cast)) |
| two agents picked the same self-generated id | a confusing PR trail | ids kept; uniqueness to be enforced when claims and leases arrive |
| agents near their context limit | a resumed agent restarts at full context | wrap up with a handoff; unfinished items go to a new, re-briefed agent |
| code written before the static gate | 165 baseline items at the pin | the ratchet admits it once; no PR may add a line ([Proving the rules](07-proving-the-rules.md)) |
| the store's first layout was `packed(4)` because doc totals were not multiples of 8 | unaligned hot fields | docs gained named padding rows; the store became `align(64)` ([#210](https://github.com/mtg-by-numbers/gaussian/pull/210)) |

## What the journal is for

| Column | Why it exists |
|---|---|
| call | the decision, in one line |
| why | the reason, so a reviewer can disagree with the reason, not the outcome |
| revisit if | the condition that would make the call wrong |
| status | `open` for calls worth a maintainer's look, `settled` otherwise |

Examples of calls it holds: accept a temporary packed store layout, admit the ratchet
baseline once, size slots from a worst-case four-seat Commander board, and land a fix in
the orchestrator itself when it is one file and blocks every PR.
