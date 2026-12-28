use std::process::Command;

#[test]
fn foundation_binary_reports_version_1_0_0() {
    for bin in [env!("CARGO_BIN_EXE_elara"), env!("CARGO_BIN_EXE_elarac")] {
        let output = Command::new(bin)
            .arg("--version")
            .output()
            .expect("binary should run");
        assert!(output.status.success(), "{bin} --version failed");
        assert_eq!(
            String::from_utf8(output.stdout).expect("stdout is UTF-8"),
            "Elara 1.0.0\n"
        );
    }
}
