//! Bazel builds the engine crates at level 1 for the tests (`TEST_OPT`,
//! tools/build/opt.bzl), and rustc drops overflow checks and debug assertions there
//! unless they are asked for. This library is built with the same flags, and its tests
//! fail without them. Cargo keeps level 0 and does not build it.

#[cfg(test)]
mod tests {
    use std::hint::black_box;

    #[test]
    #[should_panic(expected = "attempt to add with overflow")]
    fn an_overflow_panics() {
        black_box(black_box(u8::MAX) + 1);
    }

    #[test]
    #[should_panic(expected = "a debug assertion fires")]
    fn a_debug_assertion_fires() {
        debug_assert!(black_box(false), "a debug assertion fires");
    }
}
