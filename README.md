# gaussian

**Site:** <https://mtg-by-numbers.github.io/gaussian/>: the design docs, the review
reports and the article series as HTML.

A rules-first Magic: The Gathering engine suite in Rust. Every rule of the
Comprehensive Rules (edition 2026-11-06) has exactly one home in the engine, and
every design decision is written down before the code.

- **Design:** [docs/README.md](docs/README.md): the glossary, the lead decisions,
  24 topic docs from HLD to LLD (`docs/hld/`), and one doc per CR rule group
  (all <!--num ledger.ids-->3,329<!--/num--> rule ids homed).
- **Work:** GitHub issues. Epics come from `docs/hld/`, stories from `docs/rules/`,
  each labelled by functional area.
- **Contribute:** [CONTRIBUTING.md](CONTRIBUTING.md): set up, build, test one crate and open a pull request.
- **Tools:** `tools/spike/` builds the rule index, checks that every rule id has one
  home, renders byte layouts, and runs the doc checks of the gate.

The engine is in active buildout and plays four-seat Commander games (see
[docs/roadmap.md](docs/roadmap.md) and [docs/analytics.md](docs/analytics.md) for
current rule coverage and card reach). Magic: The Gathering is a trademark of
Wizards of the Coast; this project is unofficial and not affiliated with it.

Licence: [Apache-2.0](LICENSE).
