//! Compiles and runs the card detile when a compiler and a card are both
//! present. A skip returns an error, so cargo prints the reason and the
//! test is not a pass.

#[test]
fn compute_detile_matches_the_reference_when_a_card_and_compiler_are_present() -> Result<(), String> {
    tzvi_diff_formats::run_on_card()
}
