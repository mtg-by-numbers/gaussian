//! `gx-compile::statics::tree`: a static's condition made of others ("as long as you control
//! an artifact and an enchantment", "as long as an opponent has ten or less life"; CR 611.3a,
//! 608.2c) as one `COMPOUND` row: a [`Tree`] over conditions the layer walk decides.
//!
//! Each leaf is the row the same condition has alone (`cond_arg`, `cond_gate`). A leaf that is
//! decided elsewhere refuses by name. The walk decides the tree as it applies the static, so
//! every part must sit in layer 6 or later, when what the leaves read is final (CR 613.1,
//! 613.8): a static that would write what a leaf reads refuses `engine:static tree layer`.

use super::{
    Op, PartRow, StaticCond, cond, cond_arg, cond_gate, gate, history, name_watch, of_this_turn,
};
use crate::filter::{Refusal, Subtypes};
use crate::rule;
use gx_ir::filter::{Filter, PlayerRef, PlayerSet, Relation};
use gx_prog::cond_tree::{Group, Node, Tree};
use gx_prog::op::d02_ir_program_filters::signature_keywords as kw;
use gx_prog::op::spec::facet;
use gx_prog::spell::tally::Watch;
use gx_prog::static_cond::{Compound, Leaf, When, zone_bit};
use gx_prog::touch::Touch;

/// The tree of a `COMPOUND` row and its conditions, by number.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CondTree {
    /// The tree.
    pub tree: Tree,
    /// The conditions.
    pub leaves: Vec<Leaf>,
}

impl CondTree {
    /// What `Program::static_cond_tree` answers.
    pub fn compound(&self) -> Compound<'_> {
        Compound {
            tree: &self.tree,
            leaves: &self.leaves,
        }
    }
}

/// What gates a static's row.
pub(super) struct Gate {
    /// The condition code.
    pub cond: u8,
    /// Its argument.
    pub arg: (u16, u8),
    /// The filter beside it.
    pub filter: Option<gx_prog::filter::Filter>,
    /// The tree of a `COMPOUND` row.
    pub tree: Option<Box<CondTree>>,
    /// The watches that the row or the leaves of the tree count.
    pub watches: Vec<Watch>,
}

/// The gate of a static with condition `c`, layer parts `parts` and combat check flags `flags`. A tree that
/// a payment can change refuses ([`PAID`]), beside a counted size too, and so does a tree beside a part about
/// other objects than its source: the search holds the end of that part for a change that a cost could feel,
/// and offers a creature for a sacrifice that loses the payment (CR 601.2g, 611.3b).
pub(super) fn gate_of(
    c: Option<&StaticCond>,
    parts: &[PartRow],
    flags: u8,
    st: &Subtypes,
) -> Result<Gate, Refusal> {
    let gate = any_gate(c, parts, flags, st)?;
    let paid = |t: &CondTree| t.compound().touch(false).meets(PAID) || parts.iter().any(sized);
    if !parts.iter().all(unpaid) && gate.tree.as_deref().is_some_and(paid) {
        return Err("engine:static tree changed by a payment (#7780)".to_owned());
    }
    if gate.cond == cond::COMPOUND && parts.iter().any(|p| !p.scope.self_only) {
        return Err("engine:static for others ends in a payment (#7780)".to_owned());
    }
    // CR 614.12: what a permanent is as it enters asks its own statics of layers 2 to 5, and a
    // tree asks it only when every leaf can be asked of what enters.
    let enters = cond::gate(gate.cond).enters
        && gate
            .tree
            .as_deref()
            .is_none_or(|t| t.leaves.iter().all(|l| cond::gate(l.code).enters));
    if !enters
        && parts
            .iter()
            .any(|p| !super::gate::late(p.op) && !p.scope.attached)
    {
        return Err("engine:static condition as it enters".to_owned());
    }
    Ok(gate)
}

/// The tree of condition `c` beside layer parts `parts`, without the refusal of [`gate_of`]: for the tests of
/// the walk that decides a tree. No card is compiled through it.
pub fn cond_tree(c: &StaticCond, parts: &[PartRow], st: &Subtypes) -> Result<CondTree, Refusal> {
    let tree = any_gate(Some(c), parts, 0, st)?.tree;
    tree.map(|t| *t).ok_or_else(|| "one row".to_owned())
}

/// [`gate_of`] with every tree: a tree, or the one row of `c`.
fn any_gate(
    c: Option<&StaticCond>,
    parts: &[PartRow],
    flags: u8,
    st: &Subtypes,
) -> Result<Gate, Refusal> {
    let mut watches = Vec::new();
    let Some(t) = tree(c, parts, &mut watches, st)? else {
        return row(c, parts, flags, st);
    };
    // One row that says the same is less to decide; a filter past its room or reads leaves the tree.
    let one = c.and_then(one_row);
    let one = one.and_then(|c| row(Some(&c), parts, flags, st).ok());
    Ok(one.unwrap_or(Gate {
        cond: cond::COMPOUND,
        arg: (0, 0),
        filter: None,
        tree: Some(Box::new(t)),
        watches,
    }))
}

/// The one row of `c`, which is no tree.
fn row(
    c: Option<&StaticCond>,
    parts: &[PartRow],
    flags: u8,
    st: &Subtypes,
) -> Result<Gate, Refusal> {
    let (cond, mut arg) = cond_arg(c, parts.is_empty(), flags, st)?;
    let mut watches = Vec::new();
    c.map_or(Ok(()), |c| name_watch(c, &mut arg, &mut watches, st))?;
    // What nothing says the reads of would be in doubt beside every payment (CR 601.2g).
    if unknown(cond) {
        return Err("engine:static condition reads unknown state".to_owned());
    }
    // No card counts these two under a designation, so no board shows it.
    if cond == self::cond::HAS_DESIGNATION && counts(parts, kw::EXALTED | kw::FLANKING) {
        return Err("engine:static designation part".to_owned());
    }
    Ok(Gate {
        cond,
        arg,
        filter: cond_gate(c, parts, st)?,
        tree: None,
        watches,
    })
}

/// Whether condition code `code` has no row that says what it reads.
fn unknown(code: u8) -> bool {
    cond::gate(code).wake & cond::wake::OTHER != 0
}

/// The condition of one row that holds exactly when the tree `c` does, if there is one: "the host
/// is not [X]" is a host that passes "not [X]" (with no host neither holds, CR 303.4m); "you control an
/// [X] or a [Y]" and "an opponent controls an [X]" are one count of at least one (CR 611.3a,
/// 109.4), and so are their negations.
fn one_row(c: &StaticCond) -> Option<StaticCond> {
    match c {
        StaticCond::Not(x) => match &**x {
            StaticCond::HostMatches(f) => {
                Some(StaticCond::HostMatches(Box::new(Filter::Not(f.clone()))))
            }
            x => Some(StaticCond::Not(Box::new(one_count(x)?))),
        },
        c => one_count(c),
    }
}

/// [`one_row`] of a condition that is no negation.
fn one_count(c: &StaticCond) -> Option<StaticCond> {
    let filter = match c {
        StaticCond::Any(v) => {
            let of = v.iter().map(|x| one_of(x, Relation::You));
            Filter::AnyOf(of.collect::<Option<_>>()?)
        }
        StaticCond::SomePlayer(PlayerSet::Opponents(PlayerRef::You), x) => {
            one_of(x, Relation::Opponent)?
        }
        _ => return None,
    };
    let filter = Box::new(filter);
    Some(StaticCond::ControlsWhere { filter, n: 1 })
}

/// What `c`, "you control at least one [X]", counts, `who` being that "you". Two or more is
/// another matter: they need not be the same [X], or the same opponent's.
fn one_of(c: &StaticCond, who: Relation) -> Option<Filter> {
    let mut of = match c {
        StaticCond::ControlsAtLeast(t, 1) => vec![Filter::Type(*t)],
        StaticCond::ControlsWhere { filter, n: 1 } => match &**filter {
            Filter::AllOf(v) => v.clone(),
            f => vec![f.clone()],
        },
        _ => return None,
    };
    // A count that names no controller is of "yours" too (CR 109.4).
    of.retain(|f| *f != Filter::Controller(Relation::You));
    if !of.iter().all(printed) {
        return None;
    }
    of.push(Filter::Controller(who));
    Some(Filter::AllOf(of))
}

/// Whether `f` asks only what an object is, and so nothing of a player.
fn printed(f: &Filter) -> bool {
    match f {
        Filter::AllOf(v) | Filter::AnyOf(v) => v.iter().all(printed),
        Filter::Not(x) => printed(x),
        f => matches!(
            f,
            Filter::Any
                | Filter::Permanent
                | Filter::Type(_)
                | Filter::Subtype(_)
                | Filter::Colour(_)
                | Filter::Named(_)
        ),
    }
}

/// Whether a part is read by the readers that count the instances of a keyword or that test an
/// entering permanent against "loses all abilities": they go over the entries by code, and
/// would take a condition they do not know for met.
fn read_by_code(parts: &[PartRow]) -> bool {
    counts(parts, kw::WARD | kw::EXALTED | kw::FLANKING)
        || parts.iter().any(|p| matches!(p.op, Op::RemoveAll))
}

/// Whether a part gives or takes one of `keywords`.
fn counts(parts: &[PartRow], keywords: u64) -> bool {
    (parts.iter())
        .any(|p| matches!(p.op, Op::AddKeywords(k) | Op::RemoveKeywords(k) if k & keywords != 0))
}

/// Whether leaf `l` reads a characteristic, which a layer 4 or earlier part could move (CR
/// 613.1d, 613.8).
fn leaf_reads_chars(l: &Leaf) -> bool {
    let r = cond::gate(l.code).reads;
    (r.slot | r.own) & (facet::CHARS_BASE | facet::CE) != 0
        || l.filter.as_ref().is_some_and(|f| f.chars_reads != 0)
}

/// The tree of condition `c`, or `None` when it is one row of its own.
fn tree(
    c: Option<&StaticCond>,
    parts: &[PartRow],
    watches: &mut Vec<Watch>,
    st: &Subtypes,
) -> Result<Option<CondTree>, Refusal> {
    let Some(c) = c.filter(|c| is_tree(c, st)) else {
        return Ok(None);
    };
    if parts.is_empty() {
        return Err("engine:static tree layer".to_owned());
    }
    if read_by_code(parts) {
        return Err("engine:static tree part".to_owned());
    }
    let mut b = Builder {
        parts,
        st,
        nodes: Vec::new(),
        leaves: Vec::new(),
        watches,
    };
    b.push(c, false)?;
    if !parts.iter().all(|p| gate::late(p.op)) && b.leaves.iter().any(leaf_reads_chars) {
        return Err("engine:static tree layer".to_owned());
    }
    let tree = Tree::new(&b.nodes).ok_or("engine:static tree size")?;
    Ok(Some(CondTree {
        tree,
        leaves: b.leaves,
    }))
}

/// What a payment changes that a tree may not read where a cost could read what the tree gives: the hand, the
/// graveyard and the life of the player who controls it. The search makes real steps for it and has too few of
/// them (#7638, #7780). What it reads of an opponent, and which permanents it counts, the payment is told.
const PAID: Touch = Touch::at(zone_bit::HAND | zone_bit::GRAVEYARD).and(Touch::of(facet::LIFE));

/// Whether `p` gives a size that is counted (CR 604.3, 613.4c).
fn sized(p: &PartRow) -> bool {
    matches!(
        p.op,
        Op::SetPtCount(_) | Op::ModPtCount(_) | Op::ModPtCountBy { .. } | Op::SetBasePtCount(..)
    )
}

/// Whether `p` says only how its object attacks, blocks or untaps, which no cost reads (CR 502.3, 506.1).
fn unpaid(p: &PartRow) -> bool {
    let fights = rule::FLAG_BITS | rule::CANT_UNTAP | rule::IGNORE_DEFENDER;
    matches!(p.op, Op::Rule(bits) if bits & !fights == 0)
}

/// Whether `c` needs a tree: more than one condition, another player's, or the negation of one
/// whose row has no place for the flag.
fn is_tree(c: &StaticCond, st: &Subtypes) -> bool {
    match c {
        c if of_this_turn(c) => false,
        StaticCond::All(_) | StaticCond::Any(_) | StaticCond::SomePlayer(..) => true,
        StaticCond::Not(x) => {
            let flagless = |code| cond::gate(code).when == When::Walk && !cond::negatable(code);
            is_tree(x, st) || code(x, st).is_some_and(flagless)
        }
        _ => false,
    }
}

struct Builder<'a> {
    parts: &'a [PartRow],
    st: &'a Subtypes,
    nodes: Vec<Node>,
    leaves: Vec<Leaf>,
    watches: &'a mut Vec<Watch>,
}

impl Builder<'_> {
    /// Adds `c`; `each` says that it is asked of a player of a group.
    fn push(&mut self, c: &StaticCond, each: bool) -> Result<(), Refusal> {
        let size = || -> Refusal { "engine:static tree size".to_owned() };
        match c {
            StaticCond::All(v) | StaticCond::Any(v) => {
                let n = u8::try_from(v.len()).map_err(|_| size())?;
                let all = matches!(c, StaticCond::All(_));
                self.nodes
                    .push(if all { Node::All(n) } else { Node::Any(n) });
                v.iter().try_for_each(|x| self.push(x, each))
            }
            c if !each && of_this_turn(c) => self.leaf(c, each),
            StaticCond::SomePlayer(set, x) => {
                let group = match set {
                    PlayerSet::Opponents(PlayerRef::You) => Group::Opponents,
                    PlayerSet::All => Group::Everyone,
                    _ => return Err("engine:static tree players".to_owned()),
                };
                // CR 800.4i: what a player did this turn stands after they left the game, and the
                // walk asks only the players who are still in it.
                if any_leaf(x, &history) {
                    return Err("engine:static tree player history".to_owned());
                }
                self.nodes.push(Node::SomePlayer(group));
                self.push(x, true)
            }
            StaticCond::Not(x) if !negates_in_row(x, self.st) => {
                // With no host there is nothing the negation could hold of, and nothing a
                // static that changes its host alone could change (CR 303.4m).
                let hosted = |c: &StaticCond| {
                    matches!(
                        c,
                        StaticCond::HostMatches(_)
                            | StaticCond::HostControllerIsMonarch
                            | StaticCond::HostControllerNotMonarch
                    )
                };
                if any_leaf(x, &hosted) && !self.parts.iter().all(|p| p.scope.attached) {
                    return Err("engine:static tree not a host".to_owned());
                }
                self.nodes.push(Node::Not);
                self.push(x, each)
            }
            _ => self.leaf(c, each),
        }
    }

    fn leaf(&mut self, c: &StaticCond, each: bool) -> Result<(), Refusal> {
        let (code, mut arg) = cond_arg(Some(c), false, 0, self.st)?;
        name_watch(c, &mut arg, self.watches, self.st)?;
        let g = cond::gate(code);
        // A row the walk does not decide, or one nothing says what wakes, is no leaf; and a
        // count that reaches the flag of a negation would read as one.
        // The link of an exiled card is numbered over the rows alone (`routine::linked`), and a tree is
        // not woken by a card in exile or a library.
        let alone = matches!(
            code,
            cond::LINKED_CREATURE_CARD | cond::EXILE_AT_LEAST | cond::LIBRARY_AT_LEAST
        );
        if g.when != When::Walk || unknown(code) || alone {
            return Err(format!("engine:static tree leaf {}", name(c)));
        }
        if arg.1 & cond::NOT != 0 && !matches!(c, StaticCond::Not(_)) {
            return Err("engine:static not count".to_owned());
        }
        // "This permanent" is no player's: under "some player" only what a player has is asked.
        let own = matches!(
            code,
            cond::SOURCE_MATCHES
                | cond::HOST_MATCHES
                | cond::HOST_CONTROLLER_MONARCH
                | cond::HOST_CONTROLLER_NOT_MONARCH
        );
        if each && own {
            return Err(format!("engine:static tree player {}", name(c)));
        }
        let k = u8::try_from(self.leaves.len()).map_err(|_| "engine:static tree size")?;
        self.nodes.push(Node::Leaf(k));
        self.leaves.push(Leaf {
            code,
            arg,
            filter: cond_gate(Some(c), self.parts, self.st)?,
        });
        Ok(())
    }
}

/// Whether the row of `c` alone may carry the flag of its negation.
fn negates_in_row(c: &StaticCond, st: &Subtypes) -> bool {
    !is_tree(c, st) && code(c, st).is_none_or(cond::negatable)
}

/// The code of the row `c` has alone, `None` for one that refuses.
fn code(c: &StaticCond, st: &Subtypes) -> Option<u8> {
    cond_arg(Some(c), false, 0, st).ok().map(|(code, _)| code)
}

/// Whether `is` holds of a condition in `c` that is no combination.
fn any_leaf(c: &StaticCond, is: &dyn Fn(&StaticCond) -> bool) -> bool {
    match c {
        StaticCond::All(v) | StaticCond::Any(v) => v.iter().any(|x| any_leaf(x, is)),
        StaticCond::Not(x) | StaticCond::SomePlayer(_, x) => any_leaf(x, is),
        c => is(c),
    }
}

/// The name of condition `c` for a refusal.
fn name(c: &StaticCond) -> String {
    let s = format!("{c:?}");
    s.split(|x: char| !x.is_ascii_alphanumeric())
        .next()
        .unwrap_or("?")
        .to_owned()
}
