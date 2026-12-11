//! `gx-scenario::vizier::types`: the creature subtype list an
//! "every creature type" object shows (CR 205.3m, 702.73a) under the rules
//! release the adapter advertises.
//!
//! The corpus pin `mcr-2026-08-07` predates the creature types the later
//! release added, and writes the two apostrophe names with U+2019. Any other
//! release gets the engine's own list.

use gx_oracle::vizier::CORPUS_RULES;

/// Creature types the engine lists that the `mcr-2026-08-07` release lacks.
const AFTER_CORPUS_PIN: [&str; 43] = [
    "Aenar",
    "Andorian",
    "Android",
    "Bajoran",
    "Betazoid",
    "Bolian",
    "Borg",
    "Brikar",
    "Caitian",
    "Cardassian",
    "Denobulan",
    "Edosian",
    "El-Aurian",
    "Excalbian",
    "Ferengi",
    "Gorn",
    "Hirogen",
    "Illyrian",
    "Jem'Hadar",
    "Kelpien",
    "Klingon",
    "Kwejian",
    "Lanthanite",
    "Medusan",
    "Melkotian",
    "Na'kuhl",
    "Ocampa",
    "Officer",
    "Orion",
    "Q",
    "Romulan",
    "Talaxian",
    "Talosian",
    "Tamarian",
    "Tellarite",
    "Tholian",
    "Tosk",
    "Tribble",
    "Trill",
    "Vau-N'Akat",
    "Vorta",
    "Vulcan",
    "Xindi",
];

/// Every creature subtype under `rules` (a release name), sorted.
pub fn creature_types(rules: &str) -> Vec<String> {
    let corpus = rules == CORPUS_RULES;
    let mut out: Vec<String> = gx_prog::subtype_kinds::names("creature")
        .filter(|n| !(corpus && AFTER_CORPUS_PIN.contains(n)))
        .map(|n| {
            if corpus {
                n.replace('\'', "\u{2019}")
            } else {
                n.to_string()
            }
        })
        .collect();
    out.sort();
    out.dedup();
    out
}
