//! The dispatch level: which instruction set the kernels use, chosen once per
//! process. A [`Level`] is built only by [`Level::detect`], [`Level::cap`] and
//! [`Level::from_env`], so holding one proves its instructions run here.

/// An instruction-set tier, lowest first.
#[repr(u8)]
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Tier {
    /// Plain Rust: the specification every other tier equals.
    Scalar = 0,
    /// AVX2: `vpmaddubsw`, `vpmaddwd`, `vpaddd`.
    Avx2 = 1,
    /// AVX-512 F, BW and VL with VNNI: `vpdpbusd`.
    Avx512Vnni = 2,
}

impl Tier {
    /// Every tier, lowest first.
    pub const ALL: [Tier; 3] = [Tier::Scalar, Tier::Avx2, Tier::Avx512Vnni];

    /// The tier's name, as `GX_SIMD` spells it.
    pub fn name(self) -> &'static str {
        match self {
            Tier::Scalar => "scalar",
            Tier::Avx2 => "avx2",
            Tier::Avx512Vnni => "avx512",
        }
    }

    /// The tier named `s` (`scalar`, `avx2`, `avx512`).
    pub fn parse(s: &str) -> Option<Tier> {
        Tier::ALL.into_iter().find(|t| t.name() == s)
    }
}

/// A tier this process may run: built only by detection, so never above what
/// the CPU and the operating system support.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Level(Tier);

/// `GX_SIMD` named no tier.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct EnvError(pub String);

impl core::fmt::Display for EnvError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "GX_SIMD={:?}: want scalar, avx2 or avx512", self.0)
    }
}

impl std::error::Error for EnvError {}

impl Level {
    /// The scalar level, which runs everywhere.
    pub const SCALAR: Level = Level(Tier::Scalar);

    /// The highest tier this CPU and operating system support. The top tier
    /// needs AVX2 and AVX-512 F, BW, VL and VNNI together.
    pub fn detect() -> Level {
        Level(detect_tier())
    }

    /// The level's tier.
    pub fn tier(self) -> Tier {
        self.0
    }

    /// The level's name (`scalar`, `avx2`, `avx512`).
    pub fn name(self) -> &'static str {
        self.0.name()
    }

    /// This level lowered to at most `max`; never raised.
    pub fn cap(self, max: Tier) -> Level {
        Level(self.0.min(max))
    }

    /// This level capped by a tier name, as `GX_SIMD` gives it.
    pub fn cap_named(self, name: &str) -> Result<Level, EnvError> {
        match Tier::parse(name) {
            Some(t) => Ok(self.cap(t)),
            None => Err(EnvError(name.to_owned())),
        }
    }

    /// The detected level, capped by `GX_SIMD` when it is set.
    pub fn from_env() -> Result<Level, EnvError> {
        match std::env::var("GX_SIMD") {
            Ok(v) => Level::detect().cap_named(&v),
            Err(std::env::VarError::NotPresent) => Ok(Level::detect()),
            Err(std::env::VarError::NotUnicode(v)) => {
                Err(EnvError(v.to_string_lossy().into_owned()))
            }
        }
    }

    /// Every level up to this one, lowest first: the levels a test runs.
    pub fn available(self) -> impl Iterator<Item = Level> {
        Tier::ALL
            .into_iter()
            .filter(move |t| *t <= self.0)
            .map(Level)
    }
}

#[cfg(target_arch = "x86_64")]
fn detect_tier() -> Tier {
    use std::arch::is_x86_feature_detected as has;
    if !has!("avx2") {
        return Tier::Scalar;
    }
    if has!("avx512f") && has!("avx512bw") && has!("avx512vl") && has!("avx512vnni") {
        return Tier::Avx512Vnni;
    }
    Tier::Avx2
}

#[cfg(not(target_arch = "x86_64"))]
fn detect_tier() -> Tier {
    Tier::Scalar
}
