//! `gx-scenario::run::engine::mutant`: deliberately wrong engines for the
//! mutation check (AUDIT-w3 W3-7, REVIEW-219 F20, REVIEW-228 F4). A scenario
//! that passes must prove each rule it cites: each [`Mutation`] breaks what
//! its CR ids say, the corpus test asserts that every passing scenario citing
//! one of them fails on it, and the ledger counts a passing scenario toward
//! `follows` only for the ids a mutation it fails on names ([`super::super::prove`]).
//!
//! A mutation edits the action's operands or setup before `exec` or
//! `control` runs, or the store after it, outside `emit`: the wrong engine
//! is a test fixture, never a game. The rule-group mutations of `rules`
//! (603, 704, 601, the priority checks of 500 to 514) emulate a wrong
//! engine the same way: a fact hidden from one decision verb and restored
//! after it, a card table read wrongly, or the turn left in another step.
//!
//! Groups (scen-split, B40): each file under `mutant/` owns its `enum M`
//! (made by [`group!`]), its `ALL` rows (and optional `SCOPED` rows) and the
//! hooks that match on its variants. A new mutant is a variant and a row in
//! one group file; a new group is one `file::Variant` pair in [`groups!`]
//! below. Every variant is also an associated const of [`Mutation`] under its
//! bare name (`Mutation::NoHaste`), so call sites and patterns read as before.

use std::fmt;

/// One group's `enum M`, and an associated const of [`Mutation`] per
/// variant under its bare name, usable in `==` and in patterns.
macro_rules! group {
    ($var:ident; $($(#[$doc:meta])* $v:ident,)*) => {
        /// One wrong engine of this group.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum M {
            $($(#[$doc])* $v,)*
        }

        /// Every variant declared above, whether or not an `ALL` row names
        /// it (`Mutation::variants`; `tests/groups.rs` compares the two).
        pub const VARIANTS: &[M] = &[$(M::$v,)*];

        #[allow(non_upper_case_globals)]
        impl super::Mutation {
            $($(#[$doc])* pub const $v: super::Mutation = super::Mutation::$var(M::$v);)*
        }
    };
}

/// Expands optional `+ HOMES` and `+ SCOPED` markers on a [`groups!`] entry.
macro_rules! group_opt {
    (@check) => {};
    (@check HOMES $($rest:ident)*) => {
        group_opt!(@check $($rest)*);
    };
    (@check SCOPED $($rest:ident)*) => {
        group_opt!(@check $($rest)*);
    };
    (@homes $var:ident $file:ident) => {
        std::iter::empty()
    };
    (@homes $var:ident $file:ident HOMES $($rest:ident)*) => {
        $file::HOMES.iter().map(|&(m, h)| (Mutation::$var(m), h))
    };
    (@homes $var:ident $file:ident $other:ident $($rest:ident)*) => {
        group_opt!(@homes $var $file $($rest)*)
    };
    (@scoped $var:ident $file:ident) => {
        std::iter::empty()
    };
    (@scoped $var:ident $file:ident SCOPED $($rest:ident)*) => {
        $file::SCOPED
            .iter()
            .map(|&(m, ids, stems)| (Mutation::$var(m), ids, stems))
    };
    (@scoped $var:ident $file:ident $other:ident $($rest:ident)*) => {
        group_opt!(@scoped $var $file $($rest)*)
    };
}

/// The group files, [`Mutation`] with one variant each, its name, parse,
/// [`Mutation::all`] and [`Mutation::scoped`] (rows in this order, each
/// group's in its own).
macro_rules! groups {
    ($($file:ident :: $var:ident $(+ $opt:ident)*),* $(,)?) => {
        $(group_opt!(@check $($opt)*);)*
        $(pub mod $file;)*

        /// One way to break `CoreEngine`: the real engine, or one group's.
        #[derive(Clone, Copy, Default, PartialEq, Eq)]
        pub enum Mutation {
            /// The real engine.
            #[default]
            None,
            $(#[doc = concat!("A wrong engine of `mutant::", stringify!($file), "`.")] $var($file::M),)*
        }

        impl Mutation {
            /// Every rule-wide wrong engine, with the CR ids whose scenarios must fail on it.
            pub fn all() -> impl Iterator<Item = (Mutation, &'static [&'static str])> {
                std::iter::empty()
                    $(.chain($file::ALL.iter().map(|&(m, ids)| (Mutation::$var(m), ids))))*
            }

            /// The claim-scoped wrong engines whose group file declares a
            /// `SCOPED` table (the `+ SCOPED` mark below): each row names
            /// its CR ids and the scenario file stems it must kill on an
            /// `[expect]` fact.
            pub fn scoped() -> impl Iterator<
                Item = (Mutation, &'static [&'static str], &'static [&'static str]),
            > {
                std::iter::empty()
                    $(.chain(group_opt!(@scoped $var $file $($opt)*)))*
            }

            /// The wrong engines whose group file declares a `HOMES` row
            /// (the `+ HOMES` mark below): the module of the rule-map `Home`
            /// column, or the `Mechanism` where the row names no module, that
            /// the mutation breaks. `corpus/cite_homes.rs` checks the rule-map
            /// rows of the ids its scenarios cite against it.
            pub fn homes() -> impl Iterator<Item = (Mutation, &'static str)> {
                std::iter::empty()
                    $(.chain(group_opt!(@homes $var $file $($opt)*)))*
            }

            /// Every wrong engine a group file declares, in each file's
            /// declaration order, whether or not an `ALL` row names it.
            pub fn variants() -> impl Iterator<Item = Mutation> {
                std::iter::empty()
                    $(.chain($file::VARIANTS.iter().map(|&m| Mutation::$var(m))))*
            }

            /// The group files, in [`Mutation::all`] order.
            pub fn group_names() -> &'static [&'static str] {
                &[$(stringify!($file),)*]
            }

            /// The group file that owns this wrong engine (`none` for the real one).
            pub fn group(self) -> &'static str {
                match self {
                    Mutation::None => "none",
                    $(Mutation::$var(_) => stringify!($file),)*
                }
            }
        }

        /// The bare variant name (`NoHaste`), unique across groups.
        impl fmt::Display for Mutation {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                match self {
                    Mutation::None => f.write_str("None"),
                    $(Mutation::$var(m) => fmt::Debug::fmt(m, f),)*
                }
            }
        }
    };
}

groups! {
    life::Life,
    moves::Moves + HOMES,
    start::Start,
    cast::Cast,
    rules::Rules,
    replace::Replace,
    leave::Leave,
    combat::Combat,
    keyword::Keyword,
    copies::Copies,
    trig_faces::TrigFaces,
    commander::Commander,
    attach::Attach + HOMES,
    owed::Owed + SCOPED,
    control::Control,
    words::Words,
    statics::Statics + HOMES,
    tokens::Tokens,
    effects::Effects,
    mana::Mana,
    flow::Flow,
    cr_1a::Cr1a,
    cr_1b::Cr1b + HOMES,
    cr_2_3::Cr23 + HOMES,
    cr_4_5::Cr45,
    cr_60::Cr60,
    cr_61::Cr61,
    cr_613::Cr613,
    cr_701::Cr701,
    cr_702a::Cr702a,
    cr_702b::Cr702b + HOMES,
    cr_703_7::Cr7037,
    cr_8_903::Cr8903,
    cr_608_copy_token::Cr608CopyToken,
    cr_609_impossible::Cr609Impossible,
    cr_613_stamp_attach::Cr613StampAttach,
    cr_613_stamp_face::Cr613StampFace,
    cr_613_stamp_transform::Cr613StampTransform,
    cr_701_scry::Cr701Scry,
    cr2_game::Cr2Game,
    cr2_turns::Cr2Turns,
    cr2_combat::Cr2Combat,
    cr2_pwbattle::Cr2Pwbattle,
    cr2_status::Cr2Status + SCOPED,
    cr2_choose::Cr2Choose,
    cr2_objects::Cr2Objects + HOMES + SCOPED,
    cr2_delayed::Cr2Delayed,
    cr2_layers::Cr2Layers,
    cr2_costs::Cr2Costs,
    cr2_queries::Cr2Queries,
    cr2_tokens::Cr2Tokens + HOMES,
    cr2_keywords::Cr2Keywords,
    cr2_layouts::Cr2Layouts,
}

mod ext;
mod hooks;

impl fmt::Debug for Mutation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl Mutation {
    /// The wrong engine of that bare name (`"NoHaste"`, `"None"`).
    pub fn by_name(name: &str) -> Option<Mutation> {
        if name == "None" {
            return Some(Mutation::None);
        }
        Mutation::all()
            .map(|(m, _)| m)
            .chain(Mutation::scoped().map(|(m, _, _)| m))
            .find(|m| m.to_string() == name)
    }
}

pub(super) use rules::Hidden;

use super::verbs::Kind;
use super::{Game, Layout};
use crate::dsl::Verb;
use crate::run::Refusal;
use gx_prog::op::Opcode;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone;

/// What a mutation saw before an action ran.
pub(super) struct Before {
    slots: Vec<Slot>,
    lives: Vec<i32>,
    /// The drawing seat's library, top first.
    library: Vec<u16>,
    /// The action was a decision verb (`control`), not an `op`.
    decided: bool,
    /// Facts hidden from this verb, restored after it.
    hidden: Hidden,
    /// Turns begun before the action.
    turns: u32,
    /// The turn's step (`dsl::STEPS` index) before the action.
    cursor: u8,
    /// The turn plan's step counter (`turn_plan.step_no`) before the action.
    step_no: u8,
    /// Each seat's `mana_pool` before the action (`PoolKeptBetweenSteps` only).
    mana_pools: Vec<[u8; 64]>,
    /// Commander markers hidden from the action (903.9b broken).
    cmdr_hid: Vec<(usize, u8)>,
    /// What the scen-owed mutations hid or saw.
    owed: owed::Owed,
    /// What the `cr_1b` mutations saw.
    cr: cr_1b::Saved,
    /// What the CR 400 to 514 lane saw.
    cr45: cr_4_5::Saved,
    /// What the attachment/Role mutations changed before the action.
    attach: attach::Saved,
    /// What the active wave-2 group saved (`hooks::Hooks::before`).
    ext: Option<Box<dyn std::any::Any>>,
}

impl<G: Layout> Game<G> {
    /// A decision verb the mutation answers itself: `Some` when it did.
    pub(super) fn mutate_decide(&self, verb: Verb) -> Option<u32> {
        let ignored = match self.mutation {
            Mutation::PassIgnored => verb == Verb::Pass,
            Mutation::ConcedeIgnored => verb == Verb::Concede,
            _ => false,
        };
        ignored.then_some(1)
    }

    /// The legal index answered for the chosen `index` of `count`: a
    /// replacement choice (CR 616.1, `replace`), a target, an announcement
    /// or a share, as the mutation misreads it.
    pub(super) fn mutate_choice(&self, index: u32, count: u32, replace: bool, kind: Kind) -> u32 {
        if let Some(i) = self.mutation.ext_choice(index, count, kind) {
            return i;
        }
        let m = match kind {
            _ if replace => Mutation::ReplaceChoiceIgnored,
            Kind::Target => Mutation::TargetIgnored,
            Kind::Announce => Mutation::AnnounceIgnored,
            Kind::Block => Mutation::BlockChoiceIgnored,
            Kind::Cost => Mutation::CostChoiceIgnored,
            Kind::Share if self.mutation == Mutation::ShareShifted => {
                return index.saturating_sub(1);
            }
            _ => return index,
        };
        if self.mutation == m && count > 1 {
            (index + 1) % count
        } else {
            index
        }
    }

    /// The store as the mutation needs it, before an action.
    pub(super) fn before(&mut self, code: Option<Opcode>, regs: &[u32; 8]) -> Option<Before> {
        if self.mutation == Mutation::None {
            return None;
        }
        let seat = regs[0] as usize;
        let library = if code == Some(Opcode::Draw) && seat < self.seats as usize {
            let zn = zone::library(seat);
            let r = self.g.regions();
            zone::segment(r.order, r.zones, r.index, zn).to_vec()
        } else {
            Vec::new()
        };
        let decided = code.is_none();
        if decided {
            // A refusal here shows as the verb's own refusal.
            self.skip_restart().ok()?;
        }
        let hidden = if decided {
            self.hide()
        } else {
            Hidden::default()
        };
        let turns = self.log.of(gx_state::event::EventKind::TurnBegin as u8);
        let cmdr_hid = self.commander_before();
        let owed = self.owed_before(code, regs);
        let cr = self.cr_1b_before(code);
        let cr45 = self.cr45_before(decided);
        let attach = self.attach_before();
        let mana_pools = self.mana_before();
        let ext = self.ext_before(code, regs);
        let r = self.g.regions();
        Some(Before {
            ext,
            cmdr_hid,
            owed,
            cr,
            cr45,
            attach,
            slots: r.slots.to_vec(),
            lives: r.seats.iter().map(|s| s.life).collect(),
            library,
            decided,
            hidden,
            turns,
            cursor: r.turn_plan.cursor,
            step_no: r.turn_plan.step_no,
            mana_pools,
        })
    }

    /// Breaks the store after an action: each group's hook, in turn.
    pub(super) fn after(&mut self, b: Option<Before>) -> Result<(), Refusal> {
        let Some(b) = b else { return Ok(()) };
        self.unhide(&b.hidden);
        self.turn_mutation(b.turns);
        self.drop_event_groups();
        self.cr45_after(&b);
        self.mana_after(&b);
        self.combat_after(&b);
        self.keyword_after();
        self.leave_after(&b);
        self.commander_after(&b.cmdr_hid);
        self.attach_after(&b)?;
        self.owed_after(&b)?;
        self.control_after(&b);
        self.effects_after();
        self.words_after(&b)?;
        self.life_after(&b);
        self.cr_1b_after(&b);
        self.moves_after(&b)?;
        self.cr_1a_after(&b)?;
        self.cr_701_after(&b)?;
        self.cr_703_7_after(&b)?;
        self.replace_after(&b)?;
        self.copies_after(&b);
        self.ext_after(&b)
    }
}
