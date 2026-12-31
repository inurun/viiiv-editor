use std::process::Command;

use viiiv_aivoice2::Failure;

fn code(args: &[&str]) -> Option<i32> {
    let mut helper = Command::new(env!("CARGO_BIN_EXE_viiiv-aivoice2"));
    helper.args(args).status().unwrap().code()
}

#[test]
fn a_wrong_call_changes_nothing() {
    assert_eq!(code(&[]), Some(Failure::Usage.code().into()));
    assert_eq!(code(&["speak"]), Some(Failure::Usage.code().into()));
}

#[test]
#[cfg(not(target_os = "macos"))]
fn other_systems_are_refused_with_a_reason() {
    for task in ["probe", "list"] {
        assert_eq!(code(&[task]), Some(Failure::Unsupported.code().into()));
    }
}
