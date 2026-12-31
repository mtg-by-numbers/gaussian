//! `gx-prog::cond_tree`: one tree of "and", "or", "not" and "some player" over conditions that
//! the caller knows by number (CR 608.2c, 611.3a). It names no condition of its own, so the
//! conditions of static abilities (`static_cond`) and those of spells and triggers
//! (`spell::cond`) can hang on the same tree.
//!
//! Design: [06-layers.md](../../../docs/hld/06-layers.md) ("Static conditions").

/// The most nodes of one tree.
pub const MAX_NODES: usize = 12;
/// The most levels of one tree, which bounds the walk's recursion.
pub const MAX_DEPTH: u8 = 5;

/// A group of players a condition is asked of one by one (CR 102.2, 109.5).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Group {
    /// The opponents of the player under test.
    Opponents,
    /// Every player.
    Everyone,
}

/// One node. A node stands before what it holds, so a tree is one list.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Node {
    /// The caller's condition of this number, asked of the player under test.
    Leaf(u8),
    /// The next subtree does not hold.
    Not,
    /// The next this many subtrees all hold.
    All(u8),
    /// One of the next this many subtrees holds.
    Any(u8),
    /// The next subtree holds with some player of the group as the player under test. A group
    /// with no player holds nothing.
    SomePlayer(Group),
}

/// A checked tree ([`Tree::new`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Tree {
    nodes: [Node; MAX_NODES],
    n: u8,
}

impl Tree {
    /// The tree of `nodes`, or `None` when they are not exactly one tree of at most
    /// [`MAX_NODES`] nodes and [`MAX_DEPTH`] levels, or an "and" or "or" of nothing.
    pub fn new(nodes: &[Node]) -> Option<Self> {
        let mut t = Self {
            nodes: [Node::Not; MAX_NODES],
            n: u8::try_from(nodes.len()).ok()?,
        };
        t.nodes.get_mut(..nodes.len())?.copy_from_slice(nodes);
        (t.end(0, 0)? == nodes.len()).then_some(t)
    }

    /// Its nodes, in order.
    pub fn nodes(&self) -> &[Node] {
        self.nodes.get(..usize::from(self.n)).unwrap_or(&[])
    }

    /// The number of each condition, and the group it is asked of, if any: a group inside a group is taken for
    /// everyone.
    pub fn asked(&self) -> impl Iterator<Item = (u8, Option<Group>)> {
        let (mut end, mut group) = (0, None);
        self.nodes().iter().enumerate().filter_map(move |(at, n)| {
            if at >= end {
                group = None;
            }
            match *n {
                Node::SomePlayer(g) if group.is_none() => {
                    end = self.end(at, 0).unwrap_or(usize::MAX);
                    group = Some(g);
                    None
                }
                Node::SomePlayer(_) => {
                    group = Some(Group::Everyone);
                    None
                }
                Node::Leaf(k) => Some((k, group)),
                _ => None,
            }
        })
    }

    /// Where the subtree at `at`, `depth` levels down, ends.
    fn end(&self, at: usize, depth: u8) -> Option<usize> {
        if depth >= MAX_DEPTH {
            return None;
        }
        let held = match *self.nodes().get(at)? {
            Node::Leaf(_) => 0,
            Node::Not | Node::SomePlayer(_) => 1,
            Node::All(0) | Node::Any(0) => return None,
            Node::All(k) | Node::Any(k) => k,
        };
        (0..held).try_fold(at + 1, |at, _| self.end(at, depth + 1))
    }

    /// Whether the tree holds for player `seat`. `leaf` answers the caller's condition of a
    /// number for a player; `group` gives the players of a group, seen from a player, as a mask
    /// of seats.
    pub fn holds(
        &self,
        seat: u8,
        leaf: &mut dyn FnMut(u8, u8) -> bool,
        group: &mut dyn FnMut(Group, u8) -> u8,
    ) -> bool {
        self.at(0, 0, seat, leaf, group)
    }

    fn at(
        &self,
        at: usize,
        depth: u8,
        seat: u8,
        leaf: &mut dyn FnMut(u8, u8) -> bool,
        group: &mut dyn FnMut(Group, u8) -> u8,
    ) -> bool {
        // `new` let no deeper tree in; the test keeps the recursion's bound beside it.
        if depth >= MAX_DEPTH {
            return false;
        }
        let Some(&node) = self.nodes().get(at) else {
            return false;
        };
        let down = depth + 1;
        match node {
            Node::Leaf(k) => leaf(k, seat),
            Node::Not => !self.at(at + 1, down, seat, leaf, group),
            Node::SomePlayer(g) => {
                let mut who = group(g, seat);
                while who != 0 {
                    let s = who.trailing_zeros() as u8;
                    who &= who - 1;
                    if self.at(at + 1, down, s, leaf, group) {
                        return true;
                    }
                }
                false
            }
            Node::All(k) | Node::Any(k) => {
                // "All" ends at the first that does not hold, "any" at the first that does.
                let ends = matches!(node, Node::Any(_));
                let mut child = at + 1;
                for _ in 0..k {
                    if self.at(child, down, seat, leaf, group) == ends {
                        return ends;
                    }
                    let Some(next) = self.end(child, down) else {
                        return false;
                    };
                    child = next;
                }
                !ends
            }
        }
    }
}
