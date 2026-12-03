#[test]
fn recorded_cases() {
    trycmd::TestCases::new()
        .register_bin(
            "sshhelm",
            std::path::Path::new(env!("CARGO_BIN_EXE_sshhelm")),
        )
        .case("tests/app-cases/*.toml");
}
