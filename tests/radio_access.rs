//! Check the handshake without sending a mode or touching a wireless device.
use std::process::{Command, Stdio};

fn radio() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_plumedrop-radio"));
    command.env("PKEXEC_UID", "1000").stdin(Stdio::null());
    command
}

#[test]
fn eof_after_authorization_does_not_start_the_radio() {
    let run = radio().output().unwrap();
    assert!(run.status.success());
    assert_eq!(run.stdout, b"\"Authorized\"\n");
}
#[test]
fn authorized_helper_accepts_no_cli_arguments() {
    for arg in ["--probe", "--help", "other"] {
        let run = radio().arg(arg).output().unwrap();
        assert!(!run.status.success());
        assert!(!String::from_utf8_lossy(&run.stdout).contains("Authorized"));
    }
}
#[test]
fn direct_launch_has_no_access_to_the_session_protocol() {
    let run = radio().env_remove("PKEXEC_UID").output().unwrap();
    assert!(!run.status.success());
    assert!(!String::from_utf8_lossy(&run.stdout).contains("Authorized"));
}
