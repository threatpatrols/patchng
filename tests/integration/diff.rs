use crate::common::run_patchng;
use std::fs;
use tempfile::tempdir;

#[test]
fn multi_file_git_diff_modify_create_delete_and_restore() {
    let dir = tempdir().unwrap();
    let app = dir.path().join("app");
    let src = app.join("src");
    let patch_dir = dir.path().join("patchng");
    let state = dir.path().join("state");
    fs::create_dir_all(&src).unwrap();
    fs::create_dir_all(&patch_dir).unwrap();

    let mod_file = src.join("config.js");
    let del_file = src.join("legacy.js");
    let new_file = src.join("brand.js");
    fs::write(
        &mod_file,
        "const a = 1;\nconst banner = true;\nconst b = 2;\n",
    )
    .unwrap();
    fs::write(&del_file, "// legacy\n").unwrap();

    let multi_diff = "\
diff --git a/src/config.js b/src/config.js
index 1111111..2222222 100644
--- a/src/config.js
+++ b/src/config.js
@@ -1,3 +1,3 @@
 const a = 1;
-const banner = true;
+const banner = false;
 const b = 2;
diff --git a/src/brand.js b/src/brand.js
new file mode 100644
--- /dev/null
+++ b/src/brand.js
@@ -0,0 +1,2 @@
+export const brand = 'Foobar';
+export const version = 1;
diff --git a/src/legacy.js b/src/legacy.js
deleted file mode 100644
--- a/src/legacy.js
+++ /dev/null
@@ -1 +0,0 @@
-// legacy
";
    fs::write(patch_dir.join("upstream-fix.diff"), multi_diff).unwrap();

    let cfg = patch_dir.join("patchng.yaml");
    fs::write(
        &cfg,
        format!(
            "version: 1\npatches:\n  - name: upstream-fix\n    format: diff\n    base_dir: \"{}\"\n    strip: 1\n    from_file: upstream-fix.diff\n    on_no_match: fail\n",
            app.display()
        ),
    )
    .unwrap();

    // Run 1: applies modify + create + delete
    let out = run_patchng(
        &[
            "--config",
            cfg.to_str().unwrap(),
            "--patch-dir",
            patch_dir.to_str().unwrap(),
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
    assert_eq!(
        fs::read_to_string(&mod_file).unwrap(),
        "const a = 1;\nconst banner = false;\nconst b = 2;\n"
    );
    assert_eq!(
        fs::read_to_string(&new_file).unwrap(),
        "export const brand = 'Foobar';\nexport const version = 1;\n"
    );
    assert!(!del_file.exists());

    // Run 2: idempotent (re-runs cleanly without failing on already-deleted file)
    let out2 = run_patchng(
        &[
            "--config",
            cfg.to_str().unwrap(),
            "--patch-dir",
            patch_dir.to_str().unwrap(),
            "--state-dir",
            state.to_str().unwrap(),
        ],
        &[],
    );
    assert!(
        out2.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out2.stderr)
    );
    assert!(!del_file.exists());

    // Restore: reverts modified file, deletes created file, AND recreates deleted file
    let out3 = run_patchng(
        &[
            "--config",
            cfg.to_str().unwrap(),
            "--state-dir",
            state.to_str().unwrap(),
            "--restore",
        ],
        &[],
    );
    assert!(out3.status.success());
    assert_eq!(
        fs::read_to_string(&mod_file).unwrap(),
        "const a = 1;\nconst banner = true;\nconst b = 2;\n"
    );
    assert!(!new_file.exists());
    assert_eq!(fs::read_to_string(&del_file).unwrap(), "// legacy\n");
}

#[test]
fn diff_already_applied_skips_cleanly_even_with_fail_policy() {
    let dir = tempdir().unwrap();
    let target = dir.path().join("app.js");
    let state = dir.path().join("state");
    // Simulate upstream upgrade that already merged our fix
    fs::write(&target, "a\nFIXED\nc\n").unwrap();

    let patch_body = "--- a/app.js\n+++ b/app.js\n@@ -1,3 +1,3 @@\n a\n-BUG\n+FIXED\n c\n";

    // Default detect_already_applied: true -> succeeds with INFO log
    let cfg_detect = dir.path().join("detect.yaml");
    fs::write(
        &cfg_detect,
        format!(
            "version: 1\npatches:\n  - name: fix\n    target: \"{}\"\n    format: diff\n    on_no_match: fail\n    content: |\n{}\n",
            target.display(),
            indent(patch_body, 6)
        ),
    )
    .unwrap();
    let out = run_patchng(
        &[
            "--config",
            cfg_detect.to_str().unwrap(),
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
    assert!(String::from_utf8_lossy(&out.stderr).contains("already applied upstream"));

    // Explicit detect_already_applied: false -> fails with per-hunk diagnostic
    let cfg_strict = dir.path().join("strict.yaml");
    fs::write(
        &cfg_strict,
        format!(
            "version: 1\npatches:\n  - name: fix\n    target: \"{}\"\n    format: diff\n    detect_already_applied: false\n    on_no_match: fail\n    content: |\n{}\n",
            target.display(),
            indent(patch_body, 6)
        ),
    )
    .unwrap();
    let out2 = run_patchng(
        &[
            "--config",
            cfg_strict.to_str().unwrap(),
            "--state-dir",
            state.to_str().unwrap(),
        ],
        &[],
    );
    assert!(!out2.status.success());
    assert!(String::from_utf8_lossy(&out2.stderr).contains("hunk #1 (@@ -1,3 +1,3 @@)"));
}

#[test]
fn diff_fuzz_crlf_whitespace_and_path_traversal_guard() {
    let dir = tempdir().unwrap();
    let target = dir.path().join("win.conf");
    let state = dir.path().join("state");
    fs::write(
        &target,
        "TOP_CHANGED\r\nkey  =  1\r\nold = true\r\nend = 1\r\nBOT_CHANGED\r\n",
    )
    .unwrap();

    let lf_patch = "--- a/win.conf\n+++ b/win.conf\n@@ -1,5 +1,5 @@\n orig_top\n key = 1\n-old = true\n+old = false\n end = 1\n orig_bot\n";

    let cfg = dir.path().join("fuzz.yaml");
    fs::write(
        &cfg,
        format!(
            "version: 1\npatches:\n  - target: \"{}\"\n    format: diff\n    fuzz: 1\n    ignore_crlf: true\n    ignore_whitespace: true\n    on_no_match: fail\n    content: |\n{}\n",
            target.display(),
            indent(lf_patch, 6)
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
    assert_eq!(
        fs::read_to_string(&target).unwrap(),
        "TOP_CHANGED\r\nkey  =  1\r\nold = false\r\nend = 1\r\nBOT_CHANGED\r\n"
    );

    // Path traversal in multi-file diff must fail
    let bad_cfg = dir.path().join("bad.yaml");
    let bad_diff = "--- a/../../etc/passwd\n+++ b/../../etc/passwd\n@@ -1 +1 @@\n-x\n+y\n";
    fs::write(
        &bad_cfg,
        format!(
            "version: 1\npatches:\n  - format: diff\n    base_dir: \"{}\"\n    strip: 1\n    content: |\n{}\n",
            dir.path().display(),
            indent(bad_diff, 6)
        ),
    )
    .unwrap();
    let out_bad = run_patchng(
        &[
            "--config",
            bad_cfg.to_str().unwrap(),
            "--state-dir",
            state.to_str().unwrap(),
        ],
        &[],
    );
    assert!(!out_bad.status.success());
    assert!(String::from_utf8_lossy(&out_bad.stderr).contains("unsafe path"));
}

fn indent(s: &str, spaces: usize) -> String {
    let pad = " ".repeat(spaces);
    s.lines()
        .map(|l| format!("{}{}", pad, l))
        .collect::<Vec<_>>()
        .join("\n")
}
