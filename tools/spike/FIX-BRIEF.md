# Fix-wave brief (wave 2)

The 14 core topics were written in parallel and a review found them inconsistent.
You own a few of them and make them conform. Worktree (write only here):
the spike worktree your lead names.

Read first:
1. `tools/spike/BRIEF.md`: the original brief and hard rules (they still apply: no git,
   copy nothing, mention nothing outside the engine suite, never print the environment).
2. `docs/hld/00-decisions.md`: the lead decisions D1 to D19. They win over any doc.
3. `.spike/reports/review-r1.md`: the review findings with line references (lines may
   have moved; search for the quoted words). Fix every finding that names your docs.
4. `docs/README.md` rules 1 to 9, `docs/glossary.md`, `docs/hld/00-overview.md`.

How to fix:
- Change what the decisions and findings require; keep everything else, including
  references, verdicts and charts. Do not shrink the substance; tighten prose that the
  findings call out.
- Byte layouts (decision D19): replace every class diagram that lists fields and widths
  with a TOML spec in `docs/hld/layouts/NN-<record>.toml` (NN = your doc number),
  rendered by `python3 tools/spike/layout.py` to `docs/hld/img/NN-<record>.svg`, embedded
  as `![<record>, <size> bytes](img/NN-<record>.svg)`. Model: `docs/hld/layouts/slot.toml`
  and how `docs/hld/01-store-identity-zones.md` embeds it. A record's fields must sum to
  its size (the tool checks). Class diagrams stay only for relationships, not fields.
  Look at your rendered SVG once: `google-chrome --headless=new --disable-gpu --no-sandbox
  --hide-scrollbars --window-size=900,700 --screenshot=.spike/<name>.png file://$PWD/docs/hld/img/<name>.svg`
  then Read the png.
- No prose in diagrams (operator, 11-28: "wall of txt?"). Arrow and node labels are at
  most four words. A participant messaging itself is a step: draw a flowchart, not a
  sequence diagram. Use a sequence diagram only when three or more participants
  exchange messages. Draw data as data (cylinders), decisions as diamonds, and
  cadence or ownership as subgraphs. Detail goes in one to three sentences under the
  diagram, never in the arrows. Model: the Flow diagram in `docs/hld/02-ir-program-filters.md`.
- Charts: one series per xychart (several bar series overlap and have no legend); use a
  table when values are of different kinds.
- Mermaid: quote any label holding parentheses, braces, colons or semicolons
  (`A["x (615.5)"]`); no semicolons in sequence messages.
- Sizes: state the sizes of your own records only (in their TOML). The byte ledger in 01
  is rebuilt after this wave from every TOML spec; do not restate store or derived totals.
- Names: event kinds are 03's names plus the additions in D5, exactly as spelled there.
  Facets and terms follow D12 and D13. Modules follow D3 (`gx-state` holds store, zone,
  event, journal, rng; `gx-core` keeps exec, control, act, replace, trigger, legal).
- Glossary and module map: a term you add or rename is a row of `docs/glossary.md`, and a
  new module is a row of the module map in `docs/hld/00-overview.md`; both are the lead's
  files, so name each row in your handoff. Your doc has no "Glossary additions" or
  "Module map additions" section.
- Budget: about 90 tool calls. Then stop; if work remains, write
  `.spike/handoff/<agent>.md`.

Final message, at most 250 words: files changed and TOML specs added; findings you could
not fix and why; open questions (each a GitHub issue with the `question` label); any decision you think is wrong, with the reason.
