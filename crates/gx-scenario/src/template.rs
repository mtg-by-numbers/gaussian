//! Scenarios made from other scenarios: relations, and the three outcomes of a generated case.
//!
//! Design: [16-scenarios.md](../../../docs/hld/16-scenarios.md), "Templates and relations".
//! Nothing here is tracked and nothing feeds the ledger: a case is text, judged once on a
//! fresh real engine, and written out as an ordinary `.scn` only when it fails.

pub mod assign;
pub mod block;
pub mod devotion_cost;
pub mod discard_watch;
pub mod draw_sac;
mod each;
pub mod expand;
pub mod face;
pub mod five;
pub mod gaps;
pub mod haste_grant;
pub mod interact;
pub mod kills;
pub mod layer_card;
pub mod layers;
pub mod life_zone;
pub mod mana_sac;
pub mod picks;
pub mod pool;
pub mod relate;
pub mod repl_card;
pub mod report;
pub mod sacrifice;
pub mod search;
pub mod token_sac;
pub mod token_zone;
pub mod tokens_fly;
pub mod two;

use crate::dsl;
use crate::ledger::Pin;
use crate::run::engine::Mutation;
use crate::run::{self, CoreEngine, Failure, Outcome};
use std::path::{Path, PathBuf};

/// One generated scenario: the template or relation that made it, a label, and its text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Case {
    pub template: String,
    pub name: String,
    pub text: String,
}

/// What one case came to. Three outcomes, never mixed, and `Unsupported` for a case the
/// engine cannot run yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Every expectation held.
    Pass,
    /// An `[expect]` fact differed: the engine is wrong, or the template says too much.
    Finding(String),
    /// Refused, an open decision, invalid or unobserved: the case is wrong.
    Misfit(String),
    /// The engine cannot run a statement yet.
    Unsupported(String),
}

/// Parses and runs the case on `engine`. Only [`Failure::Expectation`] is a finding; every
/// other failure, an invalid case and a parse error is a misfit; nothing else is a pass.
pub fn judge(case: &Case, pin: &Pin, engine: &mut CoreEngine) -> Verdict {
    let sc = match dsl::parse(&case.text) {
        Ok(sc) => sc,
        Err(p) => return Verdict::Misfit(format!("parse: {p}")),
    };
    let (label, at) = (
        run::Engine::label(engine),
        format!("template:{}/{}", case.template, case.name),
    );
    let (outcome, cause) = run::monitors::scope(&label, &at, || run::run_traced(&sc, pin, engine));
    let first = |ps: &[dsl::Problem]| ps.first().map_or_else(String::new, ToString::to_string);
    match outcome {
        Outcome::Pass => Verdict::Pass,
        Outcome::Fail(ps) if cause == Some(Failure::Expectation) => Verdict::Finding(first(&ps)),
        Outcome::Fail(ps) => {
            let why = cause.map_or("fail", Failure::word);
            Verdict::Misfit(format!("{why}: {}", first(&ps)))
        }
        Outcome::Invalid(ps) => Verdict::Misfit(format!("invalid: {}", first(&ps))),
        Outcome::NotImpl(ps) => Verdict::Unsupported(first(&ps)),
        Outcome::Dry => Verdict::Misfit("dry: the engine observed nothing".to_string()),
    }
}

/// The word after `kw` on the first header line that starts with it.
fn header_word<'a>(text: &'a str, kw: &str) -> Option<&'a str> {
    text.lines()
        .take_while(|l| l.trim() != "[setup]")
        .find_map(|l| {
            l.strip_prefix(kw)?
                .strip_prefix(' ')?
                .split_whitespace()
                .next()
        })
}

/// Writes the case as an ordinary `.scn` under `dir`, in the folder of its first cited id,
/// named by its own `scenario` line. Returns the path.
pub fn write_failure(dir: &Path, case: &Case) -> std::io::Result<PathBuf> {
    let bad = |m: &str| std::io::Error::new(std::io::ErrorKind::InvalidInput, m.to_string());
    let name = header_word(&case.text, "scenario").ok_or_else(|| bad("no scenario line"))?;
    let id = header_word(&case.text, "cites").ok_or_else(|| bad("no cites line"))?;
    let group = id.get(..3).ok_or_else(|| bad("cited id too short"))?;
    let folder = dir.join(group);
    std::fs::create_dir_all(&folder)?;
    let path = folder.join(format!("{name}.scn"));
    std::fs::write(&path, &case.text)?;
    Ok(path)
}

impl Case {
    /// The case that fills `tpl` with `b`; a template and its expander that disagree are a bug of
    /// this crate, so it panics (a test names the template).
    pub fn new(template: &str, b: &expand::Bindings, tpl: &str) -> Case {
        let text = expand::fill(tpl, b).unwrap_or_else(|e| panic!("template {template}: {e}"));
        Case {
            template: template.to_string(),
            name: b["name"].clone(),
            text,
        }
    }
}

/// The scenario name of a generated case: template, the head of the Oracle id and a form.
pub fn case_name(template: &str, f: &face::Face, form: &str) -> String {
    let head = f.oracle_id.get(..8).unwrap_or(&f.oracle_id);
    let form = if form.is_empty() {
        String::new()
    } else {
        format!("-{form}")
    };
    format!("tpl-{template}-{head}{form}")
}

/// Every seat passes once, starting with seat `c` (four seats).
pub fn pass_round(c: usize) -> String {
    (0..4)
        .map(|k| format!("p{} pass", (c - 1 + k) % 4 + 1))
        .collect::<Vec<_>>()
        .join("\n")
}

/// What an expander made: the cases, and the cards it met that cannot be played yet.
#[derive(Default)]
pub struct Expansion {
    pub cases: Vec<Case>,
    pub unsupported: usize,
}

/// A template: its name, its expander and the wrong engines it must fail under.
pub struct Spec {
    pub name: &'static str,
    pub expand: fn(&face::Corpus) -> Expansion,
    pub wrong: &'static [Mutation],
}

/// The templates, in the order `gx-template --all` runs them.
pub const SPECS: &[Spec] = &[
    Spec {
        name: "block-matrix",
        expand: block::expand,
        wrong: &[Mutation::NoFlying],
    },
    Spec {
        name: "short-pool",
        expand: pool::expand,
        wrong: &[Mutation::RealFlexPipsUnread],
    },
    Spec {
        name: "sacrifice-cost",
        expand: sacrifice::expand,
        wrong: &[
            Mutation::OriginAdditionalCostUnchecked,
            Mutation::AdditionalCostUnchecked,
        ],
    },
    Spec {
        name: "x-symbols",
        expand: five::expand_x,
        wrong: &[Mutation::XLeftOut],
    },
    Spec {
        name: "lifelink-once",
        expand: five::expand_lifelink,
        wrong: &[Mutation::LifelinkPerRecipient],
    },
    Spec {
        name: "crewed-size",
        expand: five::expand_crew,
        wrong: &[Mutation::VehicleSizeDropped],
    },
    Spec {
        name: "flashback-exile",
        expand: five::expand_flashback,
        wrong: &[Mutation::FlashbackStaysInGraveyard],
    },
    Spec {
        name: "untap-lock",
        expand: five::expand_untap,
        wrong: &[Mutation::SkipUntapPinsController],
    },
    Spec {
        name: "borrowed-permanent",
        expand: two::expand_borrowed,
        wrong: &[
            Mutation::SacrificeCostToController,
            Mutation::BlitzSacksStolen,
            Mutation::StolenTriggerForOwner,
        ],
    },
    Spec {
        name: "that-player",
        expand: two::expand_that_player,
        wrong: &[Mutation::EventSubjectPlayerUnfilled],
    },
    Spec {
        name: "repl-order",
        expand: interact::expand_repl_order,
        wrong: &[
            Mutation::ReplaceChoiceIgnored,
            Mutation::DeciderIsActive,
            Mutation::PreventAmountWhole,
        ],
    },
    Spec {
        name: "repl-order-card",
        expand: repl_card::expand_repl_order_card,
        wrong: &[
            Mutation::ReplaceChoiceIgnored,
            Mutation::DeciderIsActive,
            Mutation::PreventAmountWhole,
        ],
    },
    Spec {
        name: "layer-order",
        expand: layers::expand_layer_order,
        wrong: &[
            Mutation::SetPtLate,
            Mutation::SwitchEarly,
            Mutation::StaticSizeIgnored,
            Mutation::PumpToughnessDropped,
            Mutation::PlusCountersUnread,
            Mutation::EffectsFirst,
            Mutation::StaticStampedOldest,
            Mutation::SetStaticFirst,
            Mutation::TypeAddDropped,
            Mutation::TypeSetAdds,
            Mutation::ColourAddReplaces,
            Mutation::LoseAllDropped,
        ],
    },
    Spec {
        name: "layer-order-card",
        expand: layer_card::expand_layer_order_card,
        wrong: &[
            Mutation::SetPtLate,
            Mutation::PumpToughnessDropped,
            Mutation::NewestEffectFirst,
            Mutation::ColoursDropped,
        ],
    },
    Spec {
        name: "damage-assign",
        expand: assign::expand_damage_assign,
        wrong: &[Mutation::DamageAutoDivided, Mutation::DamageDestroysAtOnce],
    },
    Spec {
        name: "pick-bounds",
        expand: picks::expand_pick_bounds,
        wrong: &[
            Mutation::UpToDoneNotOffered,
            Mutation::TargetCountDoneEarly,
            Mutation::PickOfferedAgain,
            Mutation::PickDoneEarly,
            Mutation::SearchMustFind,
            Mutation::SearchQuantityMayFail,
            Mutation::SearchAnyFindsOne,
            Mutation::SearchAnyMustFind,
        ],
    },
    Spec {
        name: "token-zone",
        expand: token_zone::expand_token_zone,
        wrong: &[Mutation::TokenLeavingCeasesAtOnce],
    },
    Spec {
        name: "token-sac",
        expand: token_sac::expand_token_sac,
        wrong: &[Mutation::CostSacrificedTokenSkipsDying],
    },
    Spec {
        name: "draw-sac",
        expand: draw_sac::expand_draw_sac,
        wrong: &[Mutation::ReplacedEmptyDrawEndsDraws],
    },
    Spec {
        name: "tokens-fly",
        expand: tokens_fly::expand_tokens_fly,
        wrong: &[Mutation::TokenFlyingUnreadInBlocks],
    },
    Spec {
        name: "life-zone",
        expand: life_zone::expand_life_zone,
        wrong: &[Mutation::ZeroLifeWaitsForEmptyStack],
    },
    Spec {
        name: "mana-sac",
        expand: mana_sac::expand_mana_sac,
        wrong: &[Mutation::ManaSacrificeDeathUnheard],
    },
    Spec {
        name: "devotion-cost",
        expand: devotion_cost::expand_devotion_cost,
        wrong: &[
            Mutation::DevotionReductionIgnored,
            Mutation::DevotionReadsAnyController,
            Mutation::DevotionReductionAnyColour,
        ],
    },
    Spec {
        name: "haste-grant",
        expand: haste_grant::expand_haste_grant,
        wrong: &[Mutation::TakenHasteUnread],
    },
    Spec {
        name: "discard-watch",
        expand: discard_watch::expand_discard_watch,
        wrong: &[
            Mutation::DiscardRowAnySeat,
            Mutation::CycleRowHearsAnyDiscard,
            Mutation::DiscardHearsAnyCause,
        ],
    },
    Spec {
        name: "discard-own",
        expand: discard_watch::expand_discard_own,
        wrong: &[
            Mutation::CycleRowHearsAnyDiscard,
            Mutation::OwnDiscardRowOnBattlefield,
            Mutation::DiscardHearsAnyCause,
            Mutation::OwnDiscardHeardFromGraveyardOnly,
        ],
    },
];

/// Judges each case on a fresh engine with `wrong` on (`Mutation::None` for the real one).
pub fn run_cases(cases: &[Case], pin: &Pin, wrong: Mutation) -> Vec<Verdict> {
    cases
        .iter()
        .map(|c| judge(c, pin, &mut CoreEngine::mutant(wrong)))
        .collect()
}
