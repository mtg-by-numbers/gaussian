fn main() {
    generate_sources(&["--scan", "src", "--base", "src", "--exclude", "src/lib.rs"], &["src"]);
}
