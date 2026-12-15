//! The view and play modes a driver uses.
//!
//! Design: `docs/hld/00-overview.md` (module map row `gx-policy`) and `docs/hld/26-policies.md`.

use gx_core::control::combat::assign;
use gx_core::control::{Ctx, Decision, DecisionKind, FrameKind, GameStore, Topic};
use gx_core::legal::{class, class_of, code};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

/// What a policy is shown: the masked seat view (`--view=masked`, the
/// default) or the clairvoyant full view (`--view=clairvoyant`). A runtime
/// option of the driver, never a Cargo feature. The mode goes in the trace
/// header and in every report; parity runs and live tables are masked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ViewMode {
    /// A [`crate::Policy`] over `gx_encode::SeatView`.
    #[default]
    Masked,
    /// A [`crate::ClairvoyantPolicy`] over `gx_encode::FullView`.
    Clairvoyant,
}

impl ViewMode {
    /// The name `--view=` takes and a trace header records.
    pub fn name(self) -> &'static str {
        match self {
            ViewMode::Masked => "masked",
            ViewMode::Clairvoyant => "clairvoyant",
        }
    }

    /// The mode called `name`, if it is one.
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "masked" => Some(ViewMode::Masked),
            "clairvoyant" => Some(ViewMode::Clairvoyant),
            _ => None,
        }
    }
}

/// How mana abilities are exposed at priority vs. `Topic::Mana` payment windows:
/// `Manual` keeps all `class::MANA` actions; `AutopayNoFloat` and `CanonicalAutopay`
/// enable engine autopay and suppress `class::MANA` at priority while preserving
/// them inside `Topic::Mana` fallback windows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ManaMode {
    #[default]
    Manual,
    AutopayNoFloat,
    CanonicalAutopay,
}
impl ManaMode {
    /// Stable name recorded in CLI flags and trace headers.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::AutopayNoFloat => "autopay-no-float",
            Self::CanonicalAutopay => "canonical-autopay",
        }
    }
    /// The mana mode called `name`, if it is one.
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "manual" => Some(Self::Manual),
            "autopay-no-float" => Some(Self::AutopayNoFloat),
            "canonical-autopay" => Some(Self::CanonicalAutopay),
            _ => None,
        }
    }
}

/// Whether pass-only priority windows are posed (`All`) or auto-passed (`PassOnlyElide`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PriorityPass {
    #[default]
    All,
    PassOnlyElide,
}

/// Whether CR 510.1c / 702.19b combat damage divisions are posed (`Manual`) or
/// answered via [`assign::default_amount`] (`DefaultLethal`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CombatDamageMode {
    #[default]
    Manual,
    DefaultLethal,
}

/// Why [`PlayMode::auto_decision`] resolved a decision without asking a policy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ElideReason {
    ForcedSingle,
    PassOnlyPriority,
    DefaultCombatDamage,
}

/// Outcome of [`PlayMode::auto_decision`]: ask the policy, or auto-answer with
/// `index` into the engine's raw `codes` slice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AutoDecision {
    Ask,
    Answer { index: u16, reason: ElideReason },
}

/// Counts of decisions auto-resolved by [`PlayMode`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ElideCounts {
    pub forced_single: u64,
    pub pass_only: u64,
    pub combat_damage: u64,
}
impl ElideCounts {
    /// Records one auto-resolved decision reason.
    pub fn record(&mut self, reason: ElideReason) {
        match reason {
            ElideReason::ForcedSingle => self.forced_single += 1,
            ElideReason::PassOnlyPriority => self.pass_only += 1,
            ElideReason::DefaultCombatDamage => self.combat_damage += 1,
        }
    }
    /// Total decisions auto-resolved across all reasons.
    pub const fn total(self) -> u64 {
        self.forced_single + self.pass_only + self.combat_damage
    }
}

/// Opt-in heuristic decision profile for a driver or RL environment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PlayMode {
    pub view: ViewMode,
    pub mana: ManaMode,
    pub priority_pass: PriorityPass,
    pub elide_forced: bool,
    pub combat_damage: CombatDamageMode,
}
impl PlayMode {
    /// Full CR exposure: manual mana, all priority, no forced elision, manual combat damage.
    pub const MANUAL: Self = Self {
        view: ViewMode::Masked,
        mana: ManaMode::Manual,
        priority_pass: PriorityPass::All,
        elide_forced: false,
        combat_damage: CombatDamageMode::Manual,
    };
    /// RL autopay preset: autopay + priority `MANA` suppression, pass/forced elision, manual damage.
    pub const RL_AUTOPAY: Self = Self {
        mana: ManaMode::AutopayNoFloat,
        priority_pass: PriorityPass::PassOnlyElide,
        elide_forced: true,
        ..Self::MANUAL
    };
    /// Spellbench v2 preset: [`Self::RL_AUTOPAY`] plus default lethal combat damage.
    pub const SPELLBENCH_V2: Self = Self {
        combat_damage: CombatDamageMode::DefaultLethal,
        ..Self::RL_AUTOPAY
    };
    /// Whether the engine's `Options::autopay` should be enabled for this mode.
    pub const fn engine_autopay(self) -> bool {
        !matches!(self.mana, ManaMode::Manual)
    }
    /// Writes indices into `codes` visible under `self.mana`, returning how many were written.
    /// Suppresses `class::MANA` at priority when `self.mana != ManaMode::Manual`, preserves
    /// `Topic::Mana` windows, and guarantees >= 1 entry if both slices are non-empty. Zero alloc.
    pub fn filter_codes(self, kind: DecisionKind, codes: &[u32], out_indices: &mut [u16]) -> usize {
        let suppress = kind == DecisionKind::Priority && self.engine_autopay();
        let mut n = 0;
        for (i, &c) in codes.iter().enumerate() {
            if !(suppress && class_of(c) == class::MANA) {
                let (Some(dst), Ok(idx)) = (out_indices.get_mut(n), u16::try_from(i)) else {
                    break;
                };
                *dst = idx;
                n += 1;
            }
        }
        if n == 0
            && !codes.is_empty()
            && let Some(dst) = out_indices.first_mut()
        {
            *dst = 0;
            return 1;
        }
        n
    }
    /// Checks whether `d` should be auto-answered without asking a policy, querying
    /// [`assign::default_amount`] through `cx` for `DefaultLethal`. Zero alloc.
    pub fn auto_decision<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        d: Decision,
        codes: &[u32],
        visible_count: usize,
        first_visible: u16,
    ) -> AutoDecision {
        let ans = |index, reason| AutoDecision::Answer { index, reason };
        if visible_count == 1
            && let Some(&c) = codes.get(usize::from(first_visible))
        {
            let pass_elide = self.elide_forced || self.priority_pass == PriorityPass::PassOnlyElide;
            if d.kind == DecisionKind::Priority && class_of(c) == class::PASS && pass_elide {
                return ans(first_visible, ElideReason::PassOnlyPriority);
            }
            if self.elide_forced {
                return ans(first_visible, ElideReason::ForcedSingle);
            }
        }
        if self.combat_damage == CombatDamageMode::DefaultLethal
            && d.kind == DecisionKind::Choose
            && d.topic == Topic::Plain
            && let Some(f) = cx.frame(d.frame).filter(|f| f.kind == FrameKind::Choose)
            && let Some(amt) = assign::default_amount(cx, f)
            && let Some(i) = codes.iter().position(|&c| c == code(class::CHOOSE, amt))
            && let Ok(index) = u16::try_from(i)
        {
            return ans(index, ElideReason::DefaultCombatDamage);
        }
        AutoDecision::Ask
    }
}
