//! Schema `SubType` / `CreatureType` alias normalization (CR 205.3i, 205.3m, 205.3n).

/// Schema PascalCase enum variants whose CR 205.3 display names carry a space,
/// hyphen, or apostrophe (CR 205.3i, 205.3m, 205.3n). Validated against
/// `gx_prog::subtype_kinds` in `gx-compile`'s `subtype_kinds` test.
pub const SUBTYPE_ALIASES: &[(&str, &str)] = &[
    // CR 205.3m (creature types).
    ("AssemblyWorker", "Assembly-Worker"),
    ("Ctan", "C'tan"),
    ("ElAurian", "El-Aurian"),
    ("JemHadar", "Jem'Hadar"),
    ("NaKuhl", "Na'kuhl"),
    ("Shiar", "Shi'ar"),
    ("TimeLord", "Time Lord"),
    ("VauNAkat", "Vau-N'Akat"),
    // CR 205.3i (land types).
    ("PowerPlant", "Power-Plant"),
    ("Urzas", "Urza's"),
    // CR 205.3n (plane types).
    ("AlfavaMetraxis", "Alfava Metraxis"),
    ("AndrozaniMinor", "Androzani Minor"),
    ("BolassMeditationRealm", "Bolas's Meditation Realm"),
    ("HorseheadNebula", "Horsehead Nebula"),
    ("NewEarth", "New Earth"),
    ("NewPhyrexia", "New Phyrexia"),
    ("OutsideMuttersSpiral", "Outside Mutter's Spiral"),
    ("SerrasRealm", "Serra's Realm"),
    ("TheAbyss", "The Abyss"),
    ("TheDalekAsylum", "The Dalek Asylum"),
    ("TheLibrary", "The Library"),
    ("UnknownPlanet", "Unknown Planet"),
];

/// Normalizes a schema `SubType` / `CreatureType` variant identifier to its
/// CR 205.3 display name (CR 205.3i, 205.3m, 205.3n). Names that already match
/// their display form pass through unchanged.
pub fn subtype(n: &str) -> &str {
    SUBTYPE_ALIASES
        .iter()
        .find_map(|&(variant, display)| (variant == n).then_some(display))
        .unwrap_or(n)
}
