use crate::common::run_patchng;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use tempfile::tempdir;

#[test]
fn when_guards_and_glob_matching() {
    let dir = tempdir().unwrap();
    let state = dir.path().join("state");
    let flag_file = dir.path().join("flag.txt");
    fs::write(&flag_file, "1").unwrap();

    let h1 = dir.path().join("one.html");
    let h2 = dir.path().join("two.html");
    let txt = dir.path().join("note.txt");
    fs::write(&h1, "<title>A</title>").unwrap();
    fs::write(&h2, "<title>B</title>").unwrap();
    fs::write(&txt, "<title>Skip</title>").unwrap();

    let cfg_path = dir.path().join("patchng.yaml");
    fs::write(
        &cfg_path,
        format!(
            r#"
version: 1
patches:
  - name: guarded-pass
    glob: "{dir}/*.html"
    format: html
    when:
      env_set: RUN_PATCH
      env_not_set: SKIP_PATCH
      env_equals:
        name: ENV_NAME
        value: staging
      file_exists: "{flag}"
    ops:
      - selector: title
        action: set_text
        content: Patched
  - name: guarded-skip
    target: "{h1}"
    format: html
    when:
      env_equals:
        name: ENV_NAME
        value: production
    ops:
      - selector: title
        action: set_text
        content: ShouldNotApply
"#,
            dir = dir.path().display(),
            flag = flag_file.display(),
            h1 = h1.display()
        ),
    )
    .unwrap();

    let out = run_patchng(
        &[
            "--config",
            cfg_path.to_str().unwrap(),
            "--state-dir",
            state.to_str().unwrap(),
        ],
        &[("RUN_PATCH", "1"), ("ENV_NAME", "staging")],
    );
    assert!(out.status.success());
    assert_eq!(fs::read_to_string(&h1).unwrap(), "<title>Patched</title>");
    assert_eq!(fs::read_to_string(&h2).unwrap(), "<title>Patched</title>");
    assert_eq!(fs::read_to_string(&txt).unwrap(), "<title>Skip</title>");
}

#[test]
fn fail_policy_aborts_before_exec() {
    let dir = tempdir().unwrap();
    let state = dir.path().join("state");
    let marker = dir.path().join("cmd_ran");
    let target = dir.path().join("index.html");
    fs::write(&target, "<html><body></body></html>").unwrap();

    // 1. on_missing: fail
    let cfg_missing = dir.path().join("missing.yaml");
    fs::write(
        &cfg_missing,
        format!(
            "version: 1\npatches:\n  - target: \"{}/does-not-exist.html\"\n    format: html\n    on_missing: fail\n    ops:\n      - selector: title\n        action: remove\n",
            dir.path().display()
        ),
    )
    .unwrap();
    let out = run_patchng(
        &[
            "--config",
            cfg_missing.to_str().unwrap(),
            "--state-dir",
            state.to_str().unwrap(),
            "--",
            "sh",
            "-c",
            &format!("touch {}", marker.display()),
        ],
        &[],
    );
    assert!(!out.status.success());
    assert!(
        !marker.exists(),
        "CMD must not run when on_missing: fail triggers"
    );

    // 2. on_no_match: fail
    let cfg_nomatch = dir.path().join("nomatch.yaml");
    fs::write(
        &cfg_nomatch,
        format!(
            "version: 1\npatches:\n  - target: \"{}\"\n    format: html\n    on_no_match: fail\n    ops:\n      - selector: \"div.nonexistent\"\n        action: remove\n",
            target.display()
        ),
    )
    .unwrap();
    let out = run_patchng(
        &[
            "--config",
            cfg_nomatch.to_str().unwrap(),
            "--state-dir",
            state.to_str().unwrap(),
            "--",
            "sh",
            "-c",
            &format!("touch {}", marker.display()),
        ],
        &[],
    );
    assert!(!out.status.success());
    assert!(
        !marker.exists(),
        "CMD must not run when on_no_match: fail triggers"
    );
}

#[test]
fn preserves_file_permissions_and_execve_propagates_exit_codes() {
    let dir = tempdir().unwrap();
    let state = dir.path().join("state");
    let target = dir.path().join("config.json");
    fs::write(&target, "{\"a\":1}\n").unwrap();
    fs::set_permissions(&target, fs::Permissions::from_mode(0o640)).unwrap();

    let cfg_path = dir.path().join("patchng.yaml");
    fs::write(
        &cfg_path,
        format!(
            "version: 1\npatches:\n  - target: \"{}\"\n    format: json\n    ops:\n      - action: set\n        path: a\n        value: 2\n",
            target.display()
        ),
    )
    .unwrap();

    // Execve propagates non-zero exit code 42 from child command
    let out = run_patchng(
        &[
            "--config",
            cfg_path.to_str().unwrap(),
            "--state-dir",
            state.to_str().unwrap(),
            "--",
            "sh",
            "-c",
            "exit 42",
        ],
        &[],
    );
    assert_eq!(out.status.code(), Some(42));

    let mode = fs::metadata(&target).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o640);

    // Missing config still execs CMD cleanly
    let out_missing = run_patchng(
        &[
            "--patch-dir",
            Path::new("/nonexistent-patchng-dir-xyz").to_str().unwrap(),
            "--state-dir",
            state.to_str().unwrap(),
            "--",
            "sh",
            "-c",
            "printf ok",
        ],
        &[],
    );
    assert!(out_missing.status.success());
    assert_eq!(String::from_utf8_lossy(&out_missing.stdout), "ok");

    // Nonexistent binary returns 127
    let out_127 = run_patchng(
        &[
            "--disable",
            "--state-dir",
            state.to_str().unwrap(),
            "--",
            "/nonexistent-binary-patchng-test",
        ],
        &[],
    );
    assert_eq!(out_127.status.code(), Some(127));
}

#[test]
fn config_directory_conf_d_loads_sorted_manifests() {
    let dir = tempdir().unwrap();
    let conf_d = dir.path().join("conf.d");
    let state = dir.path().join("state");
    fs::create_dir_all(&conf_d).unwrap();

    let target = dir.path().join("index.html");
    fs::write(
        &target,
        "<html><head><title>Old</title></head><body></body></html>\n",
    )
    .unwrap();

    fs::write(
        conf_d.join("01-title.yaml"),
        format!(
            "version: 1\npatches:\n  - target: \"{}\"\n    format: html\n    ops:\n      - selector: title\n        action: set_text\n        content: First\n",
            target.display()
        ),
    )
    .unwrap();
    fs::write(
        conf_d.join("02-override.yml"),
        format!(
            "version: 1\npatches:\n  - target: \"{}\"\n    format: html\n    ops:\n      - selector: title\n        action: set_text\n        content: Second\n      - selector: head\n        action: append\n        content: '<meta name=\"layer\" content=\"2\">'\n",
            target.display()
        ),
    )
    .unwrap();
    // Non-YAML files in conf.d must be ignored
    fs::write(conf_d.join("README.txt"), "ignore me").unwrap();

    let out = run_patchng(
        &[
            "--config",
            conf_d.to_str().unwrap(),
            "--state-dir",
            state.to_str().unwrap(),
        ],
        &[],
    );
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let patched = fs::read_to_string(&target).unwrap();
    assert!(patched.contains("<title>Second</title>"));
    assert!(patched.contains("<meta name=\"layer\" content=\"2\"></head>"));
}

#[test]
fn symlink_target_is_preserved_across_atomic_write() {
    let dir = tempdir().unwrap();
    let state = dir.path().join("state");
    let real = dir.path().join("real.html");
    let link = dir.path().join("link.html");
    fs::write(&real, "<title>Orig</title>\n").unwrap();
    std::os::unix::fs::symlink(&real, &link).unwrap();

    let cfg = dir.path().join("patchng.yaml");
    fs::write(
        &cfg,
        format!(
            "version: 1\npatches:\n  - target: \"{}\"\n    format: html\n    ops:\n      - selector: title\n        action: set_text\n        content: ViaSymlink\n",
            link.display()
        ),
    )
    .unwrap();

    let out = run_patchng(
        &[
            "--config",
            cfg.to_str().unwrap(),
            "--state-dir",
            state.to_str().unwrap(),
        ],
        &[],
    );
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink(),
        "target symlink must remain a symlink after atomic write"
    );
    assert_eq!(
        fs::read_to_string(&real).unwrap(),
        "<title>ViaSymlink</title>\n"
    );
}
