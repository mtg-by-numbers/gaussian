//! `gx-oracle::vizier`: the engine-neutral compliance corpus's adapter
//! protocol, version 2, on gaussian's side: reading a case, the batch
//! transport and the version-1 observation ([docs/compliance.md](../../../docs/compliance.md);
//! module map in [00-overview](../../../docs/hld/00-overview.md#module-map)).
//!
//! This module knows the protocol and nothing of the engine: `gx-scenario`'s
//! `vizier` binding builds a game from a `case::Case` and fills an
//! `obs::Obs`. Written from the protocol's published description; the
//! corpus itself is pinned outside the repository and never read here.

pub mod case;
pub mod frame;
pub mod obs;
pub mod text;

/// A case result code (the protocol's single-run exit status).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Code {
    /// The actions ran; an observation follows.
    Legal = 0,
    /// A game action was refused by the rules.
    Illegal = 1,
    /// The case is malformed.
    Invalid = 2,
    /// The case asks for a version or a capability gaussian does not serve.
    Unsupported = 3,
    /// The adapter or the engine failed.
    Fault = 4,
}

/// Why a case gets no observation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    pub code: Code,
    /// For [`Code::Unsupported`], the kind counted by the run report
    /// (`action:payment`, `state:outside_game`, `fact:result.reason`, ...);
    /// otherwise `""`.
    pub kind: &'static str,
    pub detail: String,
}

impl Refusal {
    pub fn invalid(detail: impl Into<String>) -> Self {
        Self {
            code: Code::Invalid,
            kind: "",
            detail: detail.into(),
        }
    }
    pub fn unsupported(kind: &'static str, detail: impl Into<String>) -> Self {
        Self {
            code: Code::Unsupported,
            kind,
            detail: detail.into(),
        }
    }
    pub fn illegal(detail: impl Into<String>) -> Self {
        Self {
            code: Code::Illegal,
            kind: "",
            detail: detail.into(),
        }
    }
    pub fn fault(detail: impl Into<String>) -> Self {
        Self {
            code: Code::Fault,
            kind: "",
            detail: detail.into(),
        }
    }

    /// The diagnostic written in place of an observation: one line,
    /// `unsupported KIND: DETAIL` for a capability refusal.
    pub fn diagnostic(&self) -> String {
        let word = match self.code {
            Code::Legal => "legal",
            Code::Illegal => "illegal",
            Code::Invalid => "invalid",
            Code::Unsupported => "unsupported",
            Code::Fault => "fault",
        };
        let detail = self.detail.replace('\n', " ");
        if self.kind.is_empty() {
            format!("{word}: {detail}\n")
        } else {
            format!("{word} {}: {detail}\n", self.kind)
        }
    }
}

/// The protocol version served.
pub const PROTOCOL: u32 = 2;
/// The one fixture language served: version 5, cards by Oracle id only.
pub const LANGUAGE: u32 = 5;
/// The rules release the corpus pin (`tools/spike/pins.toml`) names; the
/// runner refuses every case of an adapter that reports another. It is the
/// pin's name, not the rules text gaussian implements; it moves with the pin.
pub const CORPUS_RULES: &str = "mcr-2026-08-07";
/// The Oracle release the corpus pin names; moves with the pin, as
/// [`CORPUS_RULES`] does.
pub const CORPUS_ORACLE: &str = "oracle-2026-08-22";

/// The `capabilities` object (and the batch `READY` metadata): one JSON line.
/// `oracle` names the pinned Oracle snapshot the engine resolves ids in,
/// `rules` the Comprehensive Rules pin.
pub fn capabilities(rules: &str, oracle: &str) -> String {
    let esc = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
    format!(
        "{{\"protocol\":{PROTOCOL},\"grammar_versions\":[{LANGUAGE}],\
         \"default_profiles\":[\"isolated_action_v3\"],\"rules_release\":\"{}\",\
         \"oracle_release\":\"{}\",\"capabilities\":[\"oracle_id_v1\"],\"batch\":true,\
         \"observation\":1}}",
        esc(rules),
        esc(oracle)
    )
}
