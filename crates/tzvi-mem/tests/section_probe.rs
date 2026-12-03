//! The 16 MiB section on the hardware adapter.

#[test]
fn a_committed_section_is_read_by_the_card() {
    let report = tzvi_mem::probe_section().unwrap_or_else(|err| panic!("{err}"));
    eprintln!("{report}");
}
