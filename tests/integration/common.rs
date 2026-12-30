use std::process::{Command, Output};

pub fn patchng_bin() -> &'static str {
    env!("CARGO_BIN_EXE_patchng")
}

pub fn run_patchng(args: &[&str], envs: &[(&str, &str)]) -> Output {
    let mut cmd = Command::new(patchng_bin());
    cmd.args(args);
    cmd.env_remove("PATCHNG_CONFIG");
    cmd.env_remove("PATCHNG_DIR");
    cmd.env_remove("PATCHNG_STATE_DIR");
    cmd.env_remove("PATCHNG_DISABLE");
    cmd.env_remove("PATCHNG_USER");
    cmd.env_remove("PATCHNG_LOG_LEVEL");
    for (k, v) in envs {
        cmd.env(k, v);
    }
    cmd.output().expect("failed to execute patchng binary")
}
