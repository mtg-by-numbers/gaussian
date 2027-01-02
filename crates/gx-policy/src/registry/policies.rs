//! [`Policies`]: the registry as a value, so a bot defined outside this crate
//! registers by name without an edit here.
//!
//! [`Baseline`](super::Baseline) stays the in-tree door: a driver that holds a
//! policy by value and forks it with `Clone` keeps doing so. `Policies` is the
//! door for everything else: it makes a `Box<dyn Policy + Send>` from a
//! factory, and allocates at [`Policies::register`] and [`Policies::make`]
//! only (setup); nothing changes inside `choose`. It is a value, never a
//! global: a caller builds one, adds its bots, and passes it on.
//!
//! [`Policies::register`] takes the factory alone and names the entry by the
//! factory's own `info().name`. [`Policies::register_as`] names it explicitly
//! and refuses a factory whose product reports another name, so the name a
//! user types and the name a trace header prints cannot drift apart.

use super::{baseline, info, names};
use crate::{Info, Policy};

/// A factory for one policy, fresh at each call.
type Make = Box<dyn Fn() -> Box<dyn Policy + Send> + Send + Sync>;

/// Why a registration was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegisterError {
    /// The name is empty.
    EmptyName,
    /// A baseline or an earlier registration already has this name.
    NameTaken(&'static str),
    /// The factory's policy reports `made`, not the name `asked` for.
    NameMismatch {
        /// The name the entry was to be registered under.
        asked: &'static str,
        /// The `info().name` of what the factory made.
        made: &'static str,
    },
}

impl core::fmt::Display for RegisterError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            RegisterError::EmptyName => f.write_str("a policy name is empty"),
            RegisterError::NameTaken(n) => {
                write!(f, "a policy called {n:?} is already registered")
            }
            RegisterError::NameMismatch { asked, made } => {
                write!(
                    f,
                    "registered as {asked:?} but the policy calls itself {made:?}"
                )
            }
        }
    }
}

impl std::error::Error for RegisterError {}

struct Entry {
    info: &'static Info,
    make: Make,
}

/// A table of policy factories by name.
pub struct Policies {
    entries: Vec<Entry>,
}

impl Default for Policies {
    fn default() -> Self {
        Self::new()
    }
}

/// The factory of the baseline called `$name`.
macro_rules! baseline_make {
    ($name:literal) => {
        Box::new(|| -> Box<dyn Policy + Send> {
            Box::new(baseline($name).expect("a registered baseline"))
        }) as Make
    };
}

/// One factory per entry of [`names`], in the same order.
fn baseline_makers() -> [Make; 9] {
    [
        baseline_make!("first"),
        baseline_make!("random"),
        baseline_make!("fixed"),
        baseline_make!("fixed-commander"),
        baseline_make!("heuristic"),
        baseline_make!("hbot"),
        baseline_make!("hbot-v1"),
        baseline_make!("hbot-v3"),
        baseline_make!("coverage"),
    ]
}

impl Policies {
    /// An empty table.
    pub fn new() -> Self {
        Policies {
            entries: Vec::new(),
        }
    }

    /// Every baseline, in [`names`] order.
    pub fn builtin() -> Self {
        let makers = baseline_makers();
        assert_eq!(makers.len(), names().len(), "a maker per baseline name");
        let mut p = Policies::new();
        for (&n, make) in names().iter().zip(makers) {
            let info = info(n).expect("an info for every baseline name");
            p.entries.push(Entry { info, make });
        }
        p
    }

    /// Registers `make` under the name its policy reports.
    pub fn register<F>(&mut self, make: F) -> Result<(), RegisterError>
    where
        F: Fn() -> Box<dyn Policy + Send> + Send + Sync + 'static,
    {
        let name = make().info().name;
        self.register_as(name, make)
    }

    /// Registers `make` under `name`, which must be the name its policy
    /// reports.
    pub fn register_as<F>(&mut self, name: &'static str, make: F) -> Result<(), RegisterError>
    where
        F: Fn() -> Box<dyn Policy + Send> + Send + Sync + 'static,
    {
        if name.is_empty() {
            return Err(RegisterError::EmptyName);
        }
        if self.info(name).is_some() {
            return Err(RegisterError::NameTaken(name));
        }
        let made = make().info();
        if made.name != name {
            return Err(RegisterError::NameMismatch {
                asked: name,
                made: made.name,
            });
        }
        self.entries.push(Entry {
            info: made,
            make: Box::new(make),
        });
        Ok(())
    }

    /// A fresh policy called `name`.
    pub fn make(&self, name: &str) -> Option<Box<dyn Policy + Send>> {
        self.entries
            .iter()
            .find(|e| e.info.name == name)
            .map(|e| (e.make)())
    }

    /// The description of the policy called `name`.
    pub fn info(&self, name: &str) -> Option<&'static Info> {
        self.entries
            .iter()
            .find(|e| e.info.name == name)
            .map(|e| e.info)
    }

    /// The names, in registration order (the baselines first in
    /// [`Policies::builtin`]).
    pub fn names(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.entries.iter().map(|e| e.info.name)
    }
}
