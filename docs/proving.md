# How a rule is proven

A rule counts as `follows` in the [CR ledger](compliance.md) only when a passing scenario cites it and
a deliberately wrong engine breaks that scenario on an `[expect]` fact. That harness mutant proves the
scenario is wired to the rule, not that it tested the production change. This page sets out the proof
model and tracks how strong new proofs are, from red-first checks, claim-scoped mutants and production sweeps.

![How a new proof is checked: new scenarios are run red-first on the base (red, absent or vacuous), then a harness mutant must kill them for the ledger to say follows; a production mutant sweep runs beside it and reports its survivors](img/proving-how-strength-is-checked.svg)

Latest red-first row: commit `42d2205`, 2027-01-01 17:28; 590 merges recorded.

<div class="stats cols3"><a class="stat" href="#the-red-first-proof"><span class="stat-q">Red-first rate</span><span class="stat-v">no data yet</span><span class="stat-u">last 7 days</span><span class="stat-c">waiting on strength.json</span></a><a class="stat" href="#the-red-first-proof"><span class="stat-q">Vacuous rate</span><span class="stat-v">no data yet</span><span class="stat-u">measured scenarios</span><span class="stat-c">pass without the change</span></a><a class="stat" href="#the-red-first-proof"><span class="stat-q">Happy-path-only rate</span><span class="stat-v">no data yet</span><span class="stat-u">measured scenarios</span><span class="stat-c">fail only because base cannot run them</span></a><a class="stat" href="#the-red-first-proof"><span class="stat-q">Unmeasured (unrevertable)</span><span class="stat-v">no data yet</span><span class="stat-u">recorded scenarios</span><span class="stat-c">the base engine did not build</span></a><a class="stat" href="#the-red-first-proof"><span class="stat-q">Production changes with no scenario</span><span class="stat-v">2</span><span class="stat-u">of 2 recorded merges (0 unknown), last 7 days</span><span class="stat-c">all time: 246 of 590 merges</span></a><a class="stat" href="#the-production-sweep"><span class="stat-q">Production mutants</span><span class="stat-v">no data yet</span><span class="stat-u">latest sweep</span><span class="stat-c">waiting on mutants-survivors.tsv</span></a><a class="stat" href="#claim-scoped-mutants"><span class="stat-q">Scoped mutant rows</span><span class="stat-v">5,872</span><span class="stat-u">claim-scoped rows</span><span class="stat-c">of 6,695 harness mutants (823 rule-wide)</span></a><a class="stat" href="#what-proven-means-today"><span class="stat-q">Scenarios in corpus</span><span class="stat-v">21,930</span><span class="stat-u">scenarios in corpus</span><span class="stat-c">823 rule-wide, 5,872 scoped mutants</span></a></div>

## Strength over time

Weekly rates computed from `docs/hld/spec/strength.json` over behaviour-changing merges (merges that
touch both production crates and scenario files). No wall clock is read: the seven-day tiles above are
anchored to the latest recorded merge date.

![Weekly proof strength rates](img/proving-trend.svg)

<details>
<summary>Full numbers: per-merge red-first results, 590 rows</summary>

| Date | Commit | PR | Red | Absent | Vacuous | Unrevertable | Verdict | Kind |
|---|---|---|---|---|---|---|---|---|
| 2027-01-01 | `42d2205` | #8155 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-25 | `3c1a9cd` | #7576 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-25 | `ea59c91` | #7573 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-25 | `009a2a4` | #7571 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-25 | `e77e0f9` | #7569 | 0 | 5 | 1 | 0 | none-red | measured |
| 2026-12-25 | `6259a99` | #7562 | 0 | 0 | 2 | 0 | none-red | measured |
| 2026-12-25 | `48d2e32` | #7558 | 0 | 2 | 2 | 0 | none-red | measured |
| 2026-12-25 | `ff0a7e6` | #7553 | 0 | 14 | 0 | 0 | none-red | measured |
| 2026-12-25 | `9d04fcc` | #7550 | 0 | 0 | 0 | 30 | unrevertable | measured |
| 2026-12-25 | `9467f0e` | #7545 | 0 | 0 | 0 | 20 | unrevertable | measured |
| 2026-12-25 | `65c8438` | #7544 | 0 | 0 | 0 | 11 | unrevertable | measured |
| 2026-12-25 | `f90dfc2` | #7541 | 0 | 44 | 0 | 0 | none-red | measured |
| 2026-12-25 | `d929fbb` | #7535 | 0 | 10 | 0 | 0 | none-red | measured |
| 2026-12-25 | `8821bb6` | #7498 | 0 | 12 | 0 | 0 | none-red | measured |
| 2026-12-25 | `d49e9c3` | #7507 | 0 | 0 | 0 | 6 | unrevertable | measured |
| 2026-12-25 | `07b1dbe` | #7511 | 0 | 1 | 0 | 0 | none-red | measured |
| 2026-12-25 | `1fdba17` | #7487 | 0 | 2 | 0 | 0 | none-red | measured |
| 2026-12-25 | `02ddae9` | #7470 | 0 | 1 | 1 | 0 | none-red | measured |
| 2026-12-25 | `86b0b0a` | #7460 | 0 | 17 | 0 | 0 | none-red | measured |
| 2026-12-25 | `8853def` | #7447 | 0 | 4 | 0 | 0 | none-red | measured |
| 2026-12-25 | `d248b3c` | #7422 | 0 | 0 | 0 | 17 | unrevertable | measured |
| 2026-12-25 | `e9ead5d` | #7440 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-25 | `e4c2c65` | #7434 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-25 | `9b2d000` | #7423 | 0 | 15 | 0 | 0 | none-red | measured |
| 2026-12-25 | `a915127` | #7425 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-25 | `6d15e08` | #7413 | 0 | 0 | 0 | 3 | unrevertable | measured |
| 2026-12-25 | `94b43a3` | #7391 | 0 | 0 | 0 | 48 | unrevertable | measured |
| 2026-12-25 | `e72928f` | #7399 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-25 | `81dd036` | #7395 | 0 | 59 | 0 | 0 | none-red | measured |
| 2026-12-25 | `8bbd578` | #7393 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-25 | `7b3014c` | #7385 | 0 | 21 | 1 | 0 | none-red | measured |
| 2026-12-24 | `a240861` | #7373 | 2 | 10 | 1 | 0 | ok | measured |
| 2026-12-24 | `9022e85` | #7368 | 4 | 2 | 1 | 0 | ok | measured |
| 2026-12-24 | `e9a106c` | #7365 | 0 | 1 | 0 | 0 | none-red | measured |
| 2026-12-24 | `4231ae4` | #7360 | 0 | 9 | 0 | 0 | none-red | measured |
| 2026-12-24 | `0008461` | #7346 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-24 | `47956eb` | #7347 | 0 | 2 | 0 | 0 | none-red | measured |
| 2026-12-24 | `36e3a11` | #7341 | 0 | 2 | 0 | 0 | none-red | measured |
| 2026-12-24 | `edeccb4` | #7335 | 0 | 3 | 0 | 0 | none-red | measured |
| 2026-12-24 | `6ea3fad` | #7287 | 0 | 0 | 0 | 0 | skip | scenario-only |
| 2026-12-24 | `d623c12` | #7281 | 0 | 10 | 0 | 0 | none-red | measured |
| 2026-12-24 | `128bb81` | #7276 | 5 | 0 | 1 | 0 | ok | measured |
| 2026-12-24 | `fa7849e` | #7273 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-24 | `5111589` | #7271 | 0 | 13 | 1 | 0 | none-red | measured |
| 2026-12-24 | `653b9e1` | #7269 | 1 | 0 | 0 | 0 | ok | measured |
| 2026-12-24 | `4130ca4` | #7266 | 0 | 15 | 0 | 0 | none-red | measured |
| 2026-12-24 | `226c21e` | #7263 | 1 | 0 | 4 | 0 | ok | measured |
| 2026-12-24 | `7d332db` | #7252 | 4 | 21 | 1 | 0 | ok | measured |
| 2026-12-24 | `32d40ae` | #7259 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-24 | `781a8dc` | #7256 | 0 | 1 | 0 | 0 | none-red | measured |
| 2026-12-24 | `bf5436b` | #7254 | 3 | 13 | 8 | 0 | ok | measured |
| 2026-12-24 | `e233e45` | #7250 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-24 | `064992a` | #7247 | 0 | 2 | 2 | 0 | none-red | measured |
| 2026-12-24 | `57ee4eb` | #7245 | 5 | 0 | 0 | 0 | ok | measured |
| 2026-12-24 | `a171520` | #7243 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-24 | `53d9f97` | #7240 | 0 | 4 | 0 | 0 | none-red | measured |
| 2026-12-24 | `172e7f1` | #7234 | 6 | 3 | 6 | 0 | ok | measured |
| 2026-12-24 | `90b697b` | #7231 | 0 | 1 | 0 | 0 | none-red | measured |
| 2026-12-24 | `f9d785c` | #7229 | 0 | 2 | 0 | 0 | none-red | measured |
| 2026-12-24 | `69b99d5` | #7226 | 16 | 0 | 14 | 0 | ok | measured |
| 2026-12-24 | `764b5ad` | #7224 | 0 | 22 | 0 | 0 | none-red | measured |
| 2026-12-24 | `20e9b54` | #7220 | 0 | 17 | 0 | 0 | none-red | measured |
| 2026-12-23 | `3dbe90d` | #7218 | 3 | 1 | 3 | 0 | ok | measured |
| 2026-12-23 | `1f79e4a` | #7215 | 0 | 6 | 0 | 0 | none-red | measured |
| 2026-12-23 | `c98c740` | #7208 | 6 | 2 | 0 | 0 | ok | measured |
| 2026-12-23 | `dc2a868` | #7201 | 0 | 6 | 0 | 0 | none-red | measured |
| 2026-12-23 | `9e147d4` | #7196 | 0 | 0 | 1 | 0 | none-red | measured |
| 2026-12-23 | `eb1d568` | #7189 | 0 | 4 | 0 | 0 | none-red | measured |
| 2026-12-23 | `8d81171` | #7183 | 1 | 0 | 0 | 0 | ok | measured |
| 2026-12-23 | `6ab5ced` | #7176 | 0 | 4 | 0 | 0 | none-red | measured |
| 2026-12-23 | `3d721a0` | #7170 | 0 | 2 | 0 | 0 | none-red | measured |
| 2026-12-23 | `29a814e` | #7166 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-23 | `0f75e80` | #7159 | 0 | 5 | 0 | 0 | none-red | measured |
| 2026-12-23 | `e87907b` | #7149 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-23 | `9d8e274` | #7141 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-23 | `ecab65b` | #7129 | 0 | 2 | 0 | 0 | none-red | measured |
| 2026-12-23 | `e513b9a` | #7125 | 3 | 5 | 1 | 0 | ok | measured |
| 2026-12-23 | `5b975c4` | #7112 | 0 | 5 | 0 | 0 | none-red | measured |
| 2026-12-23 | `2326634` | #7109 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-23 | `31d5caa` | #7102 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-23 | `12ed330` | #7085 | 0 | 5 | 0 | 0 | none-red | measured |
| 2026-12-23 | `6df4cc6` | #7076 | 0 | 4 | 0 | 0 | none-red | measured |
| 2026-12-23 | `22a2a7a` | #7073 | 0 | 8 | 0 | 0 | none-red | measured |
| 2026-12-23 | `3f1bd93` | #7070 | 0 | 3 | 0 | 0 | none-red | measured |
| 2026-12-23 | `d166972` | #7067 | 2 | 0 | 1 | 0 | ok | measured |
| 2026-12-23 | `2432f70` | #7055 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-23 | `e6adf73` | #7051 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-23 | `d25110e` | #7043 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-23 | `499c9a0` | #7030 | 0 | 0 | 0 | 0 | skip | scenario-only |
| 2026-12-23 | `933858b` | #7023 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-22 | `0a099e1` | #7020 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-22 | `dde6506` | #7007 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-22 | `2275c96` | #7005 | 0 | 0 | 0 | 0 | skip | scenario-only |
| 2026-12-22 | `98da5b7` | #6996 | 0 | 2 | 0 | 0 | none-red | measured |
| 2026-12-22 | `3171f17` | #6989 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-22 | `c7fd4c9` | #6984 | 2 | 0 | 0 | 0 | ok | measured |
| 2026-12-22 | `0db655e` | #6980 | 2 | 4 | 0 | 0 | ok | measured |
| 2026-12-22 | `45cc748` | #6971 | 5 | 5 | 0 | 0 | ok | measured |
| 2026-12-22 | `150ea9a` | #6967 | 5 | 2 | 0 | 0 | ok | measured |
| 2026-12-22 | `3654e1d` | #6962 | 1 | 0 | 0 | 0 | ok | measured |
| 2026-12-22 | `43815d7` | #6954 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-22 | `baabf79` | #6947 | 0 | 7 | 0 | 0 | none-red | measured |
| 2026-12-22 | `00d3c38` | #6943 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-22 | `2a74485` | #6937 | 0 | 5 | 1 | 0 | none-red | measured |
| 2026-12-22 | `6e0c849` | #6934 | 1 | 1 | 0 | 0 | ok | measured |
| 2026-12-22 | `5dbfaa3` | #6928 | 0 | 4 | 0 | 0 | none-red | measured |
| 2026-12-22 | `190bbb1` | #6927 | 0 | 3 | 0 | 0 | none-red | measured |
| 2026-12-22 | `a83916b` | #6920 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-22 | `2c93e96` | #6919 | 0 | 2 | 0 | 0 | none-red | measured |
| 2026-12-22 | `c7eb3ef` | #6915 | 0 | 3 | 0 | 0 | none-red | measured |
| 2026-12-22 | `a65a38b` | #6912 | 0 | 3 | 0 | 0 | none-red | measured |
| 2026-12-22 | `124324c` | #6908 | 0 | 3 | 0 | 0 | none-red | measured |
| 2026-12-22 | `264e1b3` | #6902 | 0 | 3 | 0 | 0 | none-red | measured |
| 2026-12-22 | `410eb55` | #6897 | 0 | 3 | 0 | 0 | none-red | measured |
| 2026-12-22 | `6787940` | #6893 | 0 | 1 | 0 | 0 | none-red | measured |
| 2026-12-22 | `e937d6a` | #6886 | 0 | 2 | 0 | 0 | none-red | measured |
| 2026-12-22 | `786f3ff` | #6880 | 0 | 4 | 0 | 0 | none-red | measured |
| 2026-12-22 | `92d3865` | #6874 | 0 | 3 | 0 | 0 | none-red | measured |
| 2026-12-22 | `ab158de` | #6867 | 0 | 1 | 0 | 0 | none-red | measured |
| 2026-12-22 | `fa02765` | #6865 | 1 | 0 | 0 | 0 | ok | measured |
| 2026-12-22 | `fed3e5c` | #6862 | 0 | 5 | 0 | 0 | none-red | measured |
| 2026-12-22 | `1acd7be` | #6856 | 0 | 4 | 0 | 0 | none-red | measured |
| 2026-12-22 | `e5d3a1d` | #6851 | 0 | 1 | 0 | 0 | none-red | measured |
| 2026-12-22 | `7137ab1` | #6846 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-22 | `e3bed74` | #6843 | 0 | 7 | 0 | 0 | none-red | measured |
| 2026-12-22 | `0d4126b` | #6842 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-22 | `d5c7317` | #6838 | 0 | 0 | 0 | 0 | skip | scenario-only |
| 2026-12-22 | `034760d` | #6834 | 0 | 6 | 0 | 0 | none-red | measured |
| 2026-12-22 | `bf429ff` | #6832 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-22 | `042ddb5` | #6829 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-22 | `521e80c` | #6828 | 0 | 5 | 0 | 0 | none-red | measured |
| 2026-12-22 | `7d35939` | #6823 | 0 | 3 | 0 | 0 | none-red | measured |
| 2026-12-22 | `a2c1513` | #6809 | 0 | 0 | 0 | 3 | unrevertable | measured |
| 2026-12-22 | `fe05b9b` | #6805 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-22 | `d7486c3` | #6802 | 0 | 5 | 0 | 0 | none-red | measured |
| 2026-12-22 | `4316f0f` | #6797 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-22 | `5ab2170` | #6795 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-21 | `66187f0` | #6790 | 0 | 2 | 0 | 0 | none-red | measured |
| 2026-12-21 | `6783b12` | #6788 | 0 | 3 | 0 | 0 | none-red | measured |
| 2026-12-21 | `0cf615e` | #6784 | 0 | 2 | 0 | 0 | none-red | measured |
| 2026-12-21 | `d2e4aed` | #6748 | 0 | 5 | 0 | 0 | none-red | measured |
| 2026-12-21 | `457696f` | #6744 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-21 | `95d23b0` | #6703 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-21 | `98a12e3` | #6611 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-21 | `fa5b7ee` | #6700 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-21 | `2aa3073` | #6689 | 0 | 10 | 0 | 0 | none-red | measured |
| 2026-12-21 | `a49b6af` | #6693 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-21 | `d874147` | #6688 | 0 | 3 | 0 | 0 | none-red | measured |
| 2026-12-21 | `3cb8f73` | #6684 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-21 | `84a45d2` | #6680 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-21 | `9a1a91a` | #6671 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-21 | `8d689d0` | #6661 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-21 | `40d392d` | #6663 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-21 | `8ad4a34` | #6658 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-21 | `6ccf304` | #6635 | 0 | 1 | 0 | 0 | none-red | measured |
| 2026-12-21 | `5815954` | #6628 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-20 | `f88fc0f` | #6608 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-20 | `37fe9d0` | #6605 | 0 | 1 | 0 | 0 | none-red | measured |
| 2026-12-20 | `622e63a` | #6587 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-20 | `7b2eb44` | #6570 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-20 | `6dc46b9` | #6558 | 0 | 2 | 0 | 0 | none-red | measured |
| 2026-12-20 | `18bcb23` | #6554 | 0 | 1 | 0 | 0 | none-red | measured |
| 2026-12-20 | `d1f0fbe` | #6551 | 0 | 1 | 0 | 0 | none-red | measured |
| 2026-12-20 | `ce855b2` | #6548 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-20 | `65814ff` | #6545 | 0 | 3 | 0 | 0 | none-red | measured |
| 2026-12-20 | `4026c15` | #6540 | 0 | 1 | 0 | 0 | none-red | measured |
| 2026-12-20 | `3202f6a` | #6103 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-20 | `5bd8087` | #6535 | 0 | 3 | 0 | 0 | none-red | measured |
| 2026-12-20 | `558fd92` | #6532 | 0 | 2 | 0 | 0 | none-red | measured |
| 2026-12-20 | `f4317bf` | #6518 | 0 | 1 | 0 | 0 | none-red | measured |
| 2026-12-20 | `4c0a122` | #6519 | 0 | 1 | 0 | 0 | none-red | measured |
| 2026-12-20 | `1516d27` | #6515 | 0 | 3 | 0 | 0 | none-red | measured |
| 2026-12-20 | `081d1be` | #6513 | 0 | 1 | 0 | 0 | none-red | measured |
| 2026-12-20 | `e4e1bac` | #6501 | 0 | 1 | 0 | 0 | none-red | measured |
| 2026-12-20 | `03db650` | #6497 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-20 | `802813b` | #6495 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-20 | `2bf2256` | #6493 | 0 | 2 | 0 | 0 | none-red | measured |
| 2026-12-20 | `b629e75` | #6482 | 0 | 3 | 0 | 0 | none-red | measured |
| 2026-12-20 | `2fa8cf0` | #6477 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-19 | `e6ff416` | #6468 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-19 | `79a16e2` | #6463 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-19 | `e0db171` | #6456 | 0 | 4 | 0 | 0 | none-red | measured |
| 2026-12-19 | `266b9bb` | #6447 | 0 | 2 | 0 | 0 | none-red | measured |
| 2026-12-19 | `f9c7927` | #6439 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-19 | `8bb007b` | #6433 | 0 | 10 | 0 | 0 | none-red | measured |
| 2026-12-19 | `febe6d4` | #6415 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-19 | `1e7d1f1` | #6413 | 0 | 1 | 0 | 0 | none-red | measured |
| 2026-12-19 | `c333a3b` | #6394 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-19 | `752fc6f` | #6393 | 1 | 0 | 0 | 0 | ok | measured |
| 2026-12-19 | `f7701a5` | #6390 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-19 | `8cfc429` | #6388 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-19 | `f74c1fc` | #6377 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-19 | `d778e9c` | #6375 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-19 | `dcdeac9` | #6367 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-19 | `4af223f` | #6366 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-19 | `e722990` | #6364 | 0 | 1 | 0 | 0 | none-red | measured |
| 2026-12-19 | `4239197` | #6362 | 2 | 0 | 1 | 0 | ok | measured |
| 2026-12-19 | `4ad8dd6` | #6359 | 0 | 6 | 0 | 0 | none-red | measured |
| 2026-12-19 | `60f3460` | #6354 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-19 | `4495b61` | #6343 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-19 | `0252c32` | #6341 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-19 | `19d82b2` | #6339 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-19 | `99e7e0a` | #6334 | 1 | 0 | 0 | 0 | ok | measured |
| 2026-12-19 | `a476776` | #6329 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-19 | `1a480dd` | #6327 | 0 | 0 | 0 | 0 | skip | scenario-only |
| 2026-12-19 | `c73cd54` | #6320 | 1 | 0 | 0 | 0 | ok | measured |
| 2026-12-19 | `9f9281e` | #6316 | 0 | 1 | 0 | 0 | none-red | measured |
| 2026-12-19 | `0ba57f6` | #6312 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-19 | `68f3b58` | #6305 | 1 | 0 | 0 | 0 | ok | measured |
| 2026-12-19 | `c5efb07` | #6206 | 0 | 0 | 0 | 2 | unrevertable | measured |
| 2026-12-19 | `36e4241` | #6289 | 1 | 31 | 0 | 0 | ok | measured |
| 2026-12-18 | `81a6639` | #6276 | 2 | 0 | 1 | 0 | ok | measured |
| 2026-12-18 | `2e5ff6d` | #6248 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-18 | `4150843` | #6221 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-18 | `ae3fc7e` | #6212 | 1 | 0 | 0 | 0 | ok | measured |
| 2026-12-18 | `7a40dcb` | #6201 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-18 | `26bd393` | #6188 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-18 | `3a125b8` | #6173 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-18 | `9ca884a` | #6166 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-18 | `8a3e3f2` | #6153 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-18 | `2d44d00` | #6159 | 0 | 0 | 0 | 0 | skip | scenario-only |
| 2026-12-18 | `def5b64` | #6155 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-18 | `837e4c6` | #6151 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-18 | `96da8b8` | #6148 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-18 | `a3fb218` | #6146 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-17 | `1e47eb9` | #6142 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-17 | `1e6e655` | #5675 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-17 | `091cd76` | #6137 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-17 | `41f289a` | #5999 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-17 | `f8c2f69` | #5976 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-17 | `3c98aad` | #6116 | 0 | 2 | 0 | 0 | none-red | measured |
| 2026-12-17 | `c6a9ee3` | #6119 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-16 | `23ff851` | #6094 | 0 | 0 | 0 | 2 | unrevertable | measured |
| 2026-12-16 | `f322a7a` | #6083 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-16 | `42c257d` | #6082 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-16 | `18cdda6` | #6007 | 0 | 4 | 0 | 0 | none-red | measured |
| 2026-12-16 | `406cab0` | #5985 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-16 | `765e404` | #5979 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-16 | `dc71db6` | #5977 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-16 | `5004b74` | #5975 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-16 | `5ab5ba6` | #5969 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-16 | `189723b` | #5952 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-16 | `1f5a754` | #5940 | 0 | 3 | 0 | 0 | none-red | measured |
| 2026-12-16 | `4c1fcfa` | #5936 | 0 | 1 | 0 | 0 | none-red | measured |
| 2026-12-16 | `4b62de1` | #5924 | 1 | 0 | 0 | 0 | ok | measured |
| 2026-12-16 | `59a0dc7` | #5920 | 0 | 0 | 0 | 0 | skip | scenario-only |
| 2026-12-16 | `e5b862d` | #5899 | 0 | 2 | 0 | 0 | none-red | measured |
| 2026-12-16 | `7b5ea84` | #5888 | 0 | 4 | 0 | 0 | none-red | measured |
| 2026-12-16 | `49ab37c` | #5872 | 0 | 1 | 0 | 0 | none-red | measured |
| 2026-12-16 | `002f441` | #5866 | 0 | 2 | 0 | 0 | none-red | measured |
| 2026-12-16 | `fec196a` | #5825 | 0 | 1 | 0 | 0 | none-red | measured |
| 2026-12-15 | `f5af2ae` | #5794 | 0 | 3 | 0 | 0 | none-red | measured |
| 2026-12-15 | `60c05a4` | #5693 | 0 | 3 | 0 | 0 | none-red | measured |
| 2026-12-15 | `7942aec` | #5663 | 0 | 2 | 0 | 0 | none-red | measured |
| 2026-12-15 | `efc2dd0` | #5603 | 1 | 0 | 0 | 0 | ok | measured |
| 2026-12-15 | `21023fb` | #5556 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-15 | `1ebd80f` | #5558 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-14 | `cc059d4` | #5496 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-14 | `1c50838` | #5480 | 0 | 1 | 0 | 0 | none-red | measured |
| 2026-12-14 | `6875913` | #5449 | 0 | 0 | 0 | 0 | skip | scenario-only |
| 2026-12-14 | `1ebe89a` | #5422 | 0 | 0 | 0 | 4 | unrevertable | measured |
| 2026-12-14 | `77bec28` | #5379 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-14 | `58bf75c` | #5373 | 0 | 2 | 0 | 0 | none-red | measured |
| 2026-12-14 | `00cbe30` | #5335 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-14 | `882ae6a` | #5321 | 0 | 3 | 0 | 0 | none-red | measured |
| 2026-12-14 | `5367aa7` | #5316 | 0 | 8 | 0 | 0 | none-red | measured |
| 2026-12-14 | `046d9aa` | #5278 | 0 | 2 | 0 | 0 | none-red | measured |
| 2026-12-14 | `855cb3f` | #5199 | 0 | 0 | 0 | 0 | skip | scenario-only |
| 2026-12-14 | `a68e768` | #5178 | 0 | 4 | 0 | 0 | none-red | measured |
| 2026-12-14 | `cdb51a2` | #5168 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-14 | `f773f2b` | #5166 | 0 | 4 | 0 | 0 | none-red | measured |
| 2026-12-14 | `7b76dd7` | #5158 | 0 | 2 | 0 | 0 | none-red | measured |
| 2026-12-13 | `cafe925` | #5127 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-13 | `825c96e` | #5068 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-13 | `37fec23` | #5057 | 0 | 5 | 0 | 0 | none-red | measured |
| 2026-12-12 | `fe19b97` | #4780 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-12 | `b717f8b` | #4609 | 0 | 0 | 0 | 2 | unrevertable | measured |
| 2026-12-11 | `f66c99f` | #4222 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-11 | `636fece` | #4221 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-11 | `b148879` | #4209 | 1 | 1 | 1 | 0 | ok | measured |
| 2026-12-11 | `a4ba43b` | #4201 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-11 | `7c85073` | #4202 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-11 | `e270178` | #4189 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-11 | `db8d220` | #4182 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-11 | `6febe78` | #4172 | 0 | 3 | 0 | 0 | none-red | measured |
| 2026-12-11 | `6fcca7e` | #4167 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-11 | `dfa0d91` | #4163 | 0 | 1 | 0 | 0 | none-red | measured |
| 2026-12-11 | `8898918` | #4140 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-11 | `96449da` | #4158 | 0 | 2 | 0 | 0 | none-red | measured |
| 2026-12-11 | `2493bb9` | #4149 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-11 | `e17002f` | #4006 | 1 | 0 | 0 | 0 | ok | measured |
| 2026-12-11 | `36dd5e1` | #4005 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-11 | `9cb2446` | #4118 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-11 | `43670a3` | #4116 | 0 | 0 | 0 | 0 | skip | scenario-only |
| 2026-12-11 | `07b1707` | #4083 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-11 | `156904e` | #4103 | 0 | 2 | 0 | 0 | none-red | measured |
| 2026-12-11 | `37e2e7f` | #4100 | 0 | 2 | 0 | 0 | none-red | measured |
| 2026-12-11 | `409a82a` | #4096 | 0 | 2 | 0 | 0 | none-red | measured |
| 2026-12-11 | `84e78c7` | #4093 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-11 | `6aa8202` | #4088 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-11 | `c3d667d` | #4082 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-11 | `04bb4dc` | #4066 | 0 | 4 | 0 | 0 | none-red | measured |
| 2026-12-11 | `0005e7e` | #4041 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-11 | `02f7d42` | #4043 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-11 | `0cd9f8d` | #4056 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-11 | `0791e77` | #4049 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-11 | `b42e6b3` | #4035 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-11 | `a267cc2` | #4046 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-11 | `7279de3` | #4026 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-11 | `450d9f6` | #3979 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-11 | `d70bf14` | #4034 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-11 | `a7e4c8b` | #4023 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-10 | `cdfe80b` | #3987 | 0 | 2 | 0 | 0 | none-red | measured |
| 2026-12-10 | `444ae66` | #3986 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-10 | `fa4f843` | #3977 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-10 | `68b77a8` | #3961 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-10 | `832edb2` | #3916 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-10 | `dc533c5` | #3892 | 0 | 2 | 0 | 0 | none-red | measured |
| 2026-12-10 | `a58bb1c` | #3873 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-10 | `ca77aa2` | #3858 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-10 | `2b339bb` | #3842 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-10 | `7fc5a8d` | #3853 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-10 | `51632e7` | #3848 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-10 | `b1b0f6c` | #3851 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-10 | `cc38979` | #3844 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-10 | `c163e26` | #3833 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-10 | `b66fd32` | #3835 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-10 | `8a445b1` | #3838 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-10 | `aac563a` | #3834 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-10 | `247e137` | #3826 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-10 | `9fb85b7` | #3812 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-09 | `ab770c4` | #3806 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-09 | `fa63720` | #3765 | 0 | 2 | 0 | 0 | none-red | measured |
| 2026-12-08 | `a734e70` | #3786 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-08 | `4f0a251` | #3757 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-08 | `7f06b82` | #3750 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-08 | `ff8aec0` | #3688 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-08 | `b2d89b8` | #3738 | 0 | 2 | 0 | 0 | none-red | measured |
| 2026-12-08 | `18f80ab` | #3725 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-08 | `a0c45be` | #3719 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-08 | `3b005ac` | #3701 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-08 | `de1f75f` | #3715 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-08 | `14591ff` | #3670 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-08 | `c3c5fbf` | #3658 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-08 | `5866bed` | #3703 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-08 | `037d6a8` | #3700 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-08 | `0496a67` | #3704 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-08 | `f8fd05b` | #3662 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-08 | `00aa4a4` | #3681 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-08 | `8763e23` | #3672 | 0 | 1 | 0 | 0 | none-red | measured |
| 2026-12-08 | `7ef061b` | #3584 | 0 | 0 | 0 | 2 | unrevertable | measured |
| 2026-12-08 | `35dd9c1` | #3663 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-08 | `832da11` | #3668 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-08 | `178e7ba` | #3646 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-08 | `1fb9963` | #3665 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-08 | `a424ebf` | #3651 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-08 | `3088fda` | #3647 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-08 | `585e04d` | #3648 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-08 | `822ffd2` | #3650 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-08 | `cbb04ff` | #3638 | 0 | 1 | 0 | 0 | none-red | measured |
| 2026-12-08 | `8c34993` | #3621 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-08 | `df4d636` | #3580 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-08 | `426cba1` | #3562 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-08 | `328e9e2` | #3528 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-08 | `adf9a18` | #3542 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-08 | `8e4c8bd` | #3534 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-08 | `1dc17e8` | #3467 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-08 | `fc480e6` | #3490 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-07 | `339d2fb` | #3461 | 0 | 0 | 0 | 0 | skip | scenario-only |
| 2026-12-07 | `4c4c526` | #3455 | 0 | 0 | 0 | 0 | skip | scenario-only |
| 2026-12-07 | `c34e3a0` | #3433 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-07 | `5be7ca4` | #3421 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-07 | `2ea9d84` | #3406 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-07 | `12833ac` | #3352 | 0 | 1 | 0 | 0 | none-red | measured |
| 2026-12-07 | `ad4624d` | #3340 | 0 | 0 | 0 | 0 | skip | scenario-only |
| 2026-12-07 | `f6dfa72` | #3329 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-07 | `c1dcfd8` | #3320 | 0 | 1 | 0 | 0 | none-red | measured |
| 2026-12-07 | `e815827` | #3310 | 0 | 0 | 0 | 0 | skip | scenario-only |
| 2026-12-07 | `0fc117a` | #3302 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-07 | `4c0dc3d` | #3287 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-07 | `338cc9f` | #3282 | 0 | 2 | 0 | 0 | none-red | measured |
| 2026-12-07 | `a6e5526` | #3277 | 0 | 0 | 1 | 0 | none-red | measured |
| 2026-12-07 | `cf22ad3` | #3266 | 0 | 0 | 0 | 2 | unrevertable | measured |
| 2026-12-06 | `b81ddf3` | #3101 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-06 | `5a564fc` | #3083 | 0 | 1 | 0 | 0 | none-red | measured |
| 2026-12-06 | `6a88d55` | #3038 | 0 | 1 | 0 | 0 | none-red | measured |
| 2026-12-06 | `beecc0e` | #2958 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-06 | `162827d` | #3029 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-06 | `596e627` | #2993 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-06 | `ac6315e` | #3000 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-06 | `2ddd297` | #2963 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-06 | `8747aed` | #2980 | 0 | 4 | 0 | 0 | none-red | measured |
| 2026-12-06 | `d345119` | #2977 | 0 | 0 | 0 | 0 | skip | scenario-only |
| 2026-12-06 | `a88ca63` | #2970 | 0 | 4 | 0 | 0 | none-red | measured |
| 2026-12-06 | `c9df44f` | #2959 | 0 | 5 | 0 | 0 | none-red | measured |
| 2026-12-06 | `436063a` | #2957 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-06 | `cd50e39` | #2937 | 0 | 0 | 0 | 1 | unrevertable | measured |
| 2026-12-06 | `0cf2cc4` | #2891 | 0 | 0 | 8 | 0 | none-red | measured |
| 2026-12-06 | `9cd33de` | #2877 | 0 | 1 | 2 | 0 | none-red | measured |
| 2026-12-06 | `b42db97` | #2858 | 0 | 0 | 1 | 0 | none-red | measured |
| 2026-12-06 | `8a6fad5` | #2825 | 0 | 0 | 0 | 3 | unrevertable | measured |
| 2026-12-06 | `bc4324f` | #2831 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-06 | `9b60c1d` | #2716 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-06 | `e5d6012` | #2704 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-06 | `d729bac` | #2662 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-06 | `65c4237` | #2661 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-06 | `976d7aa` | #2651 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-06 | `51250d0` | #2640 | 0 | 1 | 0 | 0 | none-red | measured |
| 2026-12-06 | `6638e5f` | #2633 | 0 | 4 | 0 | 0 | none-red | measured |
| 2026-12-06 | `8452ea5` | #2630 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-06 | `015e705` | #2628 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-06 | `594f3ff` | #2606 | 0 | 2 | 0 | 0 | none-red | measured |
| 2026-12-05 | `9518579` | #2599 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-05 | `51fafff` | #2579 | 0 | 3 | 0 | 0 | none-red | measured |
| 2026-12-05 | `1973271` | #2572 | 0 | 3 | 0 | 0 | none-red | measured |
| 2026-12-05 | `90969c0` | #2545 | 0 | 1 | 0 | 0 | none-red | measured |
| 2026-12-05 | `81a3d86` | #2547 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-05 | `ec1d75e` | #2540 | 0 | 0 | 0 | 3 | unrevertable | measured |
| 2026-12-05 | `d91980f` | #2538 | 0 | 2 | 0 | 0 | none-red | measured |
| 2026-12-05 | `44ac20c` | #2536 | 0 | 1 | 0 | 0 | none-red | measured |
| 2026-12-05 | `0f4a481` | #2519 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-05 | `afe096a` | #2516 | 2 | 0 | 0 | 0 | ok | measured |
| 2026-12-05 | `94645d2` | #2485 | 0 | 1 | 0 | 0 | none-red | measured |
| 2026-12-05 | `7800c20` | #2491 | 0 | 3 | 0 | 0 | none-red | measured |
| 2026-12-05 | `856d114` | #2508 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-05 | `9cbee98` | #2503 | 0 | 1 | 0 | 0 | none-red | measured |
| 2026-12-05 | `7f23326` | #2499 | 0 | 2 | 0 | 0 | none-red | measured |
| 2026-12-05 | `95d0db4` | #2486 | 0 | 1 | 0 | 0 | none-red | measured |
| 2026-12-05 | `29fd3af` | #2472 | 0 | 2 | 0 | 0 | none-red | measured |
| 2026-12-05 | `a48461a` | #2477 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-05 | `0b6b522` | #2473 | 0 | 2 | 0 | 0 | none-red | measured |
| 2026-12-05 | `fc63b35` | #2431 | 0 | 1 | 0 | 0 | none-red | measured |
| 2026-12-05 | `1f2902f` | #2474 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-05 | `cff394b` | #2458 | 0 | 2 | 0 | 0 | none-red | measured |
| 2026-12-05 | `27b6209` | #2470 | 0 | 2 | 0 | 0 | none-red | measured |
| 2026-12-05 | `df021d1` | #2354 | 0 | 2 | 0 | 0 | none-red | measured |
| 2026-12-05 | `543c40a` | #2360 | 0 | 2 | 0 | 0 | none-red | measured |
| 2026-12-05 | `beecb61` | #2432 | 0 | 4 | 0 | 0 | none-red | measured |
| 2026-12-05 | `c0460bf` | #2359 | 0 | 1 | 5 | 0 | none-red | measured |
| 2026-12-05 | `21d91d9` | #2350 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-05 | `0ddd23c` | #2347 | 0 | 8 | 0 | 0 | none-red | measured |
| 2026-12-05 | `6643693` | #2345 | 0 | 3 | 0 | 0 | none-red | measured |
| 2026-12-05 | `c3a98c8` | #2329 | 0 | 0 | 0 | 11 | unrevertable | measured |
| 2026-12-05 | `3a0df9d` | #2326 | 0 | 9 | 1 | 0 | none-red | measured |
| 2026-12-05 | `33e7eab` | #2320 | 0 | 0 | 13 | 0 | none-red | measured |
| 2026-12-05 | `3936ca6` | #2328 | 0 | 4 | 4 | 0 | none-red | measured |
| 2026-12-05 | `c59fbca` | #2323 | 1 | 0 | 0 | 0 | ok | measured |
| 2026-12-05 | `fb92a97` | #2322 | 0 | 0 | 9 | 0 | none-red | measured |
| 2026-12-05 | `10b3ff6` | #2310 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-05 | `9a29e32` | #2309 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-05 | `9b17ef8` | #2301 | 0 | 0 | 7 | 0 | none-red | measured |
| 2026-12-05 | `5c57423` | #2295 | 0 | 0 | 11 | 0 | none-red | measured |
| 2026-12-05 | `5e933e3` | #2293 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-05 | `d2a0409` | #2290 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-05 | `81bced4` | #2270 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-04 | `822e0b6` | #2252 | 0 | 0 | 0 | 3 | unrevertable | measured |
| 2026-12-04 | `cfe723d` | #2257 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-04 | `cecb415` | #2253 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-04 | `5c03a26` | #2246 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-04 | `87e3950` | #2231 | 1 | 0 | 0 | 0 | ok | measured |
| 2026-12-04 | `dd84639` | #2206 | 0 | 0 | 0 | 8 | unrevertable | measured |
| 2026-12-04 | `0f1fa10` | #2196 | 0 | 0 | 0 | 16 | unrevertable | measured |
| 2026-12-04 | `2cb590a` | #2186 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-04 | `4a82bf5` | #2177 | 1 | 1 | 1 | 0 | ok | measured |
| 2026-12-04 | `3e05d63` | - | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-04 | `35acaa2` | - | 0 | 0 | 0 | 1 | unrevertable | measured |
| 2026-12-04 | `9c41c8e` | #2063 | 0 | 0 | 1 | 0 | none-red | measured |
| 2026-12-04 | `f0acb0c` | - | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-04 | `3c2d94f` | #2027 | 0 | 0 | 0 | 3 | unrevertable | measured |
| 2026-12-04 | `6030b4e` | #2025 | 0 | 0 | 0 | 2 | unrevertable | measured |
| 2026-12-04 | `2b72b7d` | #2023 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-04 | `b80770a` | #2017 | 0 | 0 | 0 | 0 | skip | scenario-only |
| 2026-12-04 | `2635ba7` | #2016 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-04 | `fb83efc` | #2010 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-04 | `acaf4d4` | - | 0 | 0 | 0 | 1 | unrevertable | measured |
| 2026-12-04 | `c5d3230` | #1992 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-04 | `c02cc6e` | #1981 | 0 | 0 | 0 | 0 | skip | scenario-only |
| 2026-12-04 | `09cc5f6` | #1982 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-04 | `a597748` | #1976 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-04 | `d913ca6` | #1971 | 0 | 0 | 0 | 0 | skip | scenario-only |
| 2026-12-04 | `9114207` | - | 0 | 0 | 0 | 2 | unrevertable | measured |
| 2026-12-04 | `0a335ac` | #1954 | 0 | 0 | 0 | 0 | skip | scenario-only |
| 2026-12-04 | `ef8c305` | #1958 | 1 | 0 | 1 | 0 | ok | measured |
| 2026-12-04 | `5ecdc13` | #1957 | 0 | 0 | 0 | 0 | skip | scenario-only |
| 2026-12-04 | `40a3f17` | #1952 | 1 | 0 | 0 | 0 | ok | measured |
| 2026-12-04 | `00094ac` | #1947 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-04 | `7f6a0f2` | #1945 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-04 | `51f894b` | - | 0 | 3 | 0 | 0 | none-red | measured |
| 2026-12-04 | `7f70dbf` | #1928 | 1 | 0 | 0 | 0 | ok | measured |
| 2026-12-04 | `0ca0436` | #1918 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-04 | `5216ae3` | #1921 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-04 | `5153861` | #1917 | 0 | 0 | 0 | 1 | unrevertable | measured |
| 2026-12-04 | `32f9465` | #1910 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-04 | `a613cba` | - | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-04 | `b51fa06` | #1908 | 1 | 0 | 0 | 0 | ok | measured |
| 2026-12-04 | `89d0b02` | #1896 | 0 | 0 | 0 | 0 | skip | scenario-only |
| 2026-12-04 | `7246e83` | #1893 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-04 | `859ae97` | - | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-04 | `792dec6` | #1868 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-04 | `8d9d7f0` | #1840 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-04 | `ffde9e3` | #1850 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-04 | `b22685b` | #1835 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-04 | `5ab38a0` | #1833 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-04 | `7288dcc` | #1817 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-04 | `f7a6db5` | #1791 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-04 | `099cfd9` | #1772 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-04 | `8797def` | #1747 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-04 | `015ed88` | #1752 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-04 | `e7852bb` | #1743 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-04 | `434aff4` | #1742 | 0 | 0 | 0 | 0 | skip | no-scenario |
| 2026-12-04 | `2edeffe` | #1739 | 0 | 0 | 0 | 0 | skip | unknown |
| 2026-12-04 | `eb45781` | #1734 | 0 | 0 | 0 | 0 | skip | unknown |
| 2026-12-04 | `40cf385` | #1724 | 0 | 0 | 0 | 0 | skip | unknown |
| 2026-12-04 | `611ce11` | #1717 | 0 | 0 | 0 | 0 | skip | unknown |
| 2026-12-04 | `4da1266` | #1710 | 0 | 0 | 0 | 0 | skip | unknown |
| 2026-12-04 | `43dd21f` | #1698 | 0 | 0 | 0 | 0 | skip | unknown |
| 2026-12-03 | `1ebb143` | #1693 | 0 | 0 | 0 | 0 | skip | unknown |
| 2026-12-04 | `edbe56f` | #1565 | 0 | 0 | 0 | 0 | skip | unknown |
| 2026-12-04 | `a551ded` | #1547 | 0 | 0 | 0 | 0 | skip | unknown |
| 2026-12-04 | `39f055e` | #1541 | 0 | 0 | 0 | 0 | skip | unknown |
| 2026-12-04 | `b6d8d00` | #1537 | 0 | 0 | 0 | 0 | skip | unknown |
| 2026-12-04 | `c844b46` | #1529 | 0 | 0 | 0 | 0 | skip | unknown |
| 2026-12-04 | `7c2fbe7` | #1522 | 2 | 0 | 0 | 0 | ok | measured |
| 2026-12-04 | `d10671a` | #1519 | 0 | 0 | 0 | 0 | skip | unknown |
| 2026-12-03 | `d1051f0` | #1511 | 0 | 0 | 0 | 0 | skip | unknown |
| 2026-12-03 | `bbb9bd1` | #1507 | 0 | 0 | 0 | 0 | skip | unknown |
| 2026-12-03 | `7e016d2` | #1505 | 0 | 0 | 0 | 2 | unrevertable | measured |
| 2026-12-03 | `843ad6a` | #1503 | 0 | 0 | 0 | 0 | skip | unknown |
| 2026-12-03 | `d1dabc8` | #1500 | 0 | 0 | 0 | 0 | skip | unknown |
| 2026-12-03 | `aa34bfe` | #1496 | 0 | 0 | 0 | 0 | skip | unknown |
| 2026-12-03 | `b21bdb1` | #1491 | 0 | 0 | 0 | 2 | unrevertable | measured |
| 2026-12-03 | `92ab386` | #1489 | 0 | 0 | 2 | 0 | none-red | measured |
| 2026-12-03 | `8119e3f` | #1486 | 0 | 0 | 0 | 0 | skip | unknown |
| 2026-12-03 | `6ba3573` | #1484 | 0 | 0 | 0 | 0 | skip | unknown |
| 2026-12-03 | `dc42730` | #1481 | 0 | 0 | 0 | 7 | unrevertable | measured |
| 2026-12-03 | `4f447ef` | #1351 | 0 | 0 | 0 | 0 | skip | unknown |
| 2026-12-03 | `04db7ee` | #1352 | 0 | 0 | 0 | 1 | unrevertable | measured |
| 2026-12-03 | `6936ac8` | #1422 | 0 | 0 | 0 | 2 | unrevertable | measured |
| 2026-12-03 | `8a086ba` | #1455 | 0 | 0 | 0 | 0 | skip | unknown |
| 2026-12-03 | `24c407c` | #1451 | 0 | 0 | 0 | 0 | skip | unknown |
| 2026-12-03 | `37d22e8` | #1449 | 0 | 0 | 0 | 0 | skip | unknown |
| 2026-12-03 | `30aab83` | #1445 | 0 | 0 | 0 | 0 | skip | unknown |
| 2026-12-03 | `a68bd23` | #1441 | 0 | 0 | 0 | 0 | skip | unknown |
| 2026-12-03 | `ec7a165` | #1438 | 0 | 0 | 0 | 0 | skip | unknown |
| 2026-12-03 | `4f10886` | #1435 | 0 | 0 | 0 | 0 | skip | unknown |
| 2026-12-03 | `c372478` | #1420 | 0 | 0 | 0 | 2 | unrevertable | measured |
| 2026-12-03 | `cff0a8f` | #1417 | 0 | 0 | 0 | 0 | skip | unknown |
| 2026-12-03 | `5480e50` | #1410 | 0 | 0 | 0 | 0 | skip | unknown |
| 2026-12-03 | `031ae3d` | #1408 | 0 | 0 | 0 | 0 | skip | unknown |
| 2026-12-03 | `c991c85` | #1405 | 0 | 0 | 0 | 0 | skip | unknown |
| 2026-12-03 | `723e5d9` | #1396 | 1 | 0 | 1 | 0 | ok | measured |
| 2026-12-03 | `ec2abf6` | #1394 | 1 | 0 | 0 | 0 | ok | measured |
| 2026-12-03 | `deb4e0e` | #1390 | 0 | 0 | 2 | 0 | none-red | measured |
| 2026-12-03 | `559b250` | #1388 | 0 | 0 | 0 | 1 | unrevertable | measured |
| 2026-12-03 | `cc44b0c` | #1385 | 0 | 0 | 0 | 5 | unrevertable | measured |
| 2026-12-03 | `7671882` | #1381 | 1 | 0 | 2 | 0 | ok | measured |
| 2026-12-03 | `9c5b6fc` | #1370 | 0 | 0 | 0 | 0 | skip | unknown |
| 2026-12-03 | `67c2465` | #1372 | 0 | 0 | 0 | 0 | skip | unknown |
| 2026-12-03 | `110ceef` | #1368 | 1 | 0 | 2 | 0 | ok | measured |
| 2026-12-03 | `37b6899` | #1365 | 0 | 0 | 0 | 2 | unrevertable | measured |
| 2026-12-03 | `07069e5` | #1359 | 0 | 0 | 0 | 0 | skip | unknown |
| 2026-12-02 | `66fe50b` | #1348 | 1 | 0 | 0 | 0 | ok | measured |
| 2026-12-02 | `a43a198` | #1347 | 0 | 0 | 0 | 0 | skip | unknown |
| 2026-12-02 | `193865f` | #1344 | 0 | 0 | 0 | 0 | skip | unknown |
| 2026-12-02 | `1c74dc3` | #1331 | 0 | 0 | 0 | 2 | unrevertable | measured |
| 2026-12-02 | `0f4cff5` | #1327 | 2 | 3 | 0 | 0 | ok | measured |
| 2026-12-02 | `b880b1f` | #1325 | 0 | 0 | 0 | 0 | skip | unknown |
| 2026-12-02 | `d750fe5` | #1322 | 0 | 0 | 0 | 0 | skip | unknown |
| 2026-12-02 | `6050476` | #1312 | 1 | 0 | 1 | 0 | ok | measured |
| 2026-12-02 | `51eaadb` | #1308 | 2 | 0 | 0 | 0 | ok | measured |
| 2026-12-02 | `427f10b` | #1306 | 0 | 0 | 0 | 2 | unrevertable | measured |
| 2026-12-02 | `738fcd0` | #1297 | 0 | 0 | 0 | 0 | skip | unknown |
| 2026-12-02 | `cd048f2` | #1294 | 0 | 0 | 0 | 1 | unrevertable | measured |
| 2026-12-02 | `d60fdf0` | #1287 | 0 | 0 | 0 | 0 | skip | unknown |
| 2026-12-02 | `43ea3d9` | #1289 | 0 | 0 | 0 | 1 | unrevertable | measured |
| 2026-12-02 | `8a98ba3` | #1281 | 0 | 0 | 0 | 0 | skip | unknown |
| 2026-12-02 | `9709d2c` | #1277 | 1 | 0 | 0 | 0 | ok | measured |
| 2026-12-02 | `ea78462` | #1274 | 2 | 0 | 1 | 0 | ok | measured |
| 2026-12-02 | `234463b` | #1272 | 0 | 0 | 0 | 0 | skip | unknown |
| 2026-12-02 | `3b4496b` | #1264 | 0 | 0 | 0 | 0 | skip | unknown |
| 2026-12-02 | `9e426ab` | #1260 | 0 | 0 | 0 | 0 | skip | unknown |
| 2026-12-02 | `870bcc9` | #1257 | 0 | 0 | 0 | 0 | skip | unknown |
| 2026-12-02 | `fb1eb43` | #1255 | 0 | 0 | 0 | 0 | skip | unknown |
| 2026-12-02 | `b4b2a77` | #1251 | 0 | 0 | 1 | 0 | none-red | measured |
| 2026-12-02 | `9b38b40` | #1246 | 0 | 0 | 0 | 0 | skip | unknown |
| 2026-12-02 | `e175594` | #1243 | 0 | 0 | 0 | 13 | unrevertable | measured |
| 2026-12-02 | `63c3474` | #1236 | 1 | 0 | 0 | 0 | ok | measured |
| 2026-12-02 | `95df284` | #1233 | 0 | 0 | 0 | 0 | skip | unknown |
| 2026-12-02 | `0478125` | #1230 | 0 | 0 | 0 | 0 | skip | unknown |
| 2026-12-02 | `0d77060` | #1227 | 0 | 0 | 0 | 0 | skip | unknown |

</details>

## What proven means today

The ledger's status rule ([16-scenarios](hld/16-scenarios.md#decisions)) marks a CR id `follows` only
when at least one passing scenario cites it, none fails, multiplayer ids have a four-seat pass, and
`prove_by` in `gx-scenario` sees a harness mutant make the scenario fail on an `[expect]` fact.

A refusal, a setup error, a spent budget, an open decision or a panic credits nothing; a passing
scenario with no expectation-failing mutant counts as `dry`. For the scenario format, ledger statuses
and static gate, see [Proving the rules](blog/07-proving-the-rules.md).

## Why that is not enough

A harness mutant (`CoreEngine::mutant`) edits operands, setup or store state around `exec` and
`control` inside the test runner; it never alters the production line that implements the rule. A
scenario can therefore kill its harness mutant while passing unchanged on the base engine, or while
failing on base only because the old engine cannot parse or set up the case.

Closing that gap needs two checks that act on the real engine: the red-first proof against the base
engine, and a production mutant sweep over the Rust crates.

## The red-first proof

For a merge that edits both production crates and `scenarios/`, `tools/ci/redfirst.py` reverts the
changed production files to base in a scratch worktree, builds `gx-ledger`, and runs the new or
changed scenarios on the base engine.

| Class | Outcome on base | Meaning |
|---|---|---|
| `red` | fails on an `[expect]` fact | the scenario exercises and guards the production change |
| `absent` | setup, refusal, `not-impl`, `invalid`, `panic` or `dry` | happy-path-only: the old engine could not run the scenario |
| `vacuous` | passes on base | the scenario did not need the production change |
| `unrevertable` | `gx-ledger` failed to build | production and harness changed a shared interface |

A merge counts as red-first when at least one of its new scenarios is `red`. Vacuous rate is the share
of measured scenarios that pass on base; happy-path-only rate is the share that land in `absent`; the
unmeasured rate is the share of recorded scenarios classed `unrevertable`. A merge's `kind` says why its
scenarios were or were not measured: `measured`, `no-scenario` (production changed with no scenario to
check it), `scenario-only` (a scenario with no production change), `other-skip`, and `unknown` for a row
recorded before the skip reason was kept.

## Claim-scoped mutants

A rule-wide mutant row (`ALL`) must kill every passing scenario citing any of its CR ids. When one
rule id covers several independent guards, a one-guard mutant leaves sibling scenarios passing and
cannot be registered rule-wide.

A claim-scoped row (`SCOPED`) names the scenario stems it targets: it must kill each named scenario on
an `[expect]` fact and credits only those scenarios for the ids they cite. That lets every guard earn
a mutant without breaking unrelated cases under the same rule id.

## The production sweep

Production mutants mutate the engine's own Rust source (via `cargo-mutants` in `tools/static/report.sh`)
and run the test suite to find lines whose deletion or inversion no test catches. Each survivor marks a
real engine branch that neither unit tests nor scenarios guard.

Latest production mutant sweep: no data yet.

## Keeping it current

Derived numbers are never edited by hand ([analytics](hld/19-analytics.md)). The pins bot appends
red-first rows to `docs/hld/spec/strength.json`, and the Pages publish job regenerates this page and
its chart.

```sh
python3 -I tools/analytics/proving.py page                 # write this page and its chart
python3 -I tools/analytics/proving.py --check              # exit 1 when page or chart is stale
python3 -I tools/analytics/proving.py append --row ROW.json  # add one redfirst.py row to strength.json
```
