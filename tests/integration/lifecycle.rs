use crate::common::run_patchng;
use flate2::read::GzDecoder;
use std::fs;
use std::io::Read;
use tempfile::tempdir;

#[test]
fn chaining_idempotency_no_webroot_orig_and_rule_removal_restore() {
    let dir = tempdir().unwrap();
    let web = dir.path().join("web");
    let state = dir.path().join("state");
    let patch_dir = dir.path().join("patchng");
    fs::create_dir_all(&web).unwrap();
    fs::create_dir_all(&patch_dir).unwrap();

    let html_path = web.join("index.html");
    let json_path = web.join("manifest.json");
    let orig_html = "<html><head><title>Upstream</title></head><body></body></html>\n";
    let orig_json = "{\n  \"name\": \"Upstream\"\n}\n";
    fs::write(&html_path, orig_html).unwrap();
    fs::write(&json_path, orig_json).unwrap();

    // Two rules chained on index.html + one rule on manifest.json
    let cfg1 = format!(
        r#"
version: 1
patches:
  - name: step1-title
    target: "{html}"
    format: html
    ops:
      - selector: title
        action: set_text
        content: "Foobar"
  - name: step2-meta
    target: "{html}"
    format: html
    ops:
      - selector: head
        action: append
        content: '<meta name="brand" content="foobar">'
  - name: manifest
    target: "{json}"
    format: json
    ops:
      - action: set
        path: name
        value: "Foobar"
"#,
        html = html_path.display(),
        json = json_path.display()
    );
    let cfg_path = patch_dir.join("patchng.yaml");
    fs::write(&cfg_path, cfg1).unwrap();

    // Run 1
    let out = run_patchng(
        &[
            "--config",
            cfg_path.to_str().unwrap(),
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

    let patched_html = fs::read_to_string(&html_path).unwrap();
    assert!(patched_html.contains("<title>Foobar</title>"));
    assert!(patched_html.contains("<meta name=\"brand\" content=\"foobar\"></head>"));
    assert!(fs::read_to_string(&json_path)
        .unwrap()
        .contains("\"Foobar\""));

    // Guarantee: NO .orig file leaked into webroot
    assert!(!web.join("index.html.orig").exists());
    assert!(!web.join("manifest.json.orig").exists());

    // Run 2 & 3: strictly idempotent
    for _ in 0..2 {
        let out = run_patchng(
            &[
                "--config",
                cfg_path.to_str().unwrap(),
                "--state-dir",
                state.to_str().unwrap(),
            ],
            &[],
        );
        assert!(out.status.success());
        assert_eq!(fs::read_to_string(&html_path).unwrap(), patched_html);
    }

    // Remove manifest.json rule -> manifest.json must auto-restore to orig
    let cfg2 = format!(
        r#"
version: 1
patches:
  - name: step1-title
    target: "{html}"
    format: html
    ops:
      - selector: title
        action: set_text
        content: "Foobar"
"#,
        html = html_path.display()
    );
    fs::write(&cfg_path, cfg2).unwrap();

    let out = run_patchng(
        &[
            "--config",
            cfg_path.to_str().unwrap(),
            "--state-dir",
            state.to_str().unwrap(),
        ],
        &[],
    );
    assert!(out.status.success());
    // index.html rebuilt cleanly from snapshot (meta tag gone, title still Foobar)
    let html_after = fs::read_to_string(&html_path).unwrap();
    assert!(html_after.contains("<title>Foobar</title>"));
    assert!(!html_after.contains("meta name=\"brand\""));
    // manifest.json restored verbatim
    assert_eq!(fs::read_to_string(&json_path).unwrap(), orig_json);
}

#[test]
fn dry_run_and_diff_do_not_mutate_disk() {
    let dir = tempdir().unwrap();
    let target = dir.path().join("index.html");
    let gz = dir.path().join("index.html.gz");
    let state = dir.path().join("state");
    let orig = "<html><head><title>Old</title></head></html>\n";
    fs::write(&target, orig).unwrap();
    fs::write(&gz, b"keep-gz").unwrap();

    let cfg_path = dir.path().join("patchng.yaml");
    fs::write(
        &cfg_path,
        format!(
            "version: 1\npatches:\n  - target: \"{}\"\n    format: html\n    ops:\n      - selector: title\n        action: set_text\n        content: New\n",
            target.display()
        ),
    )
    .unwrap();

    let out = run_patchng(
        &[
            "--config",
            cfg_path.to_str().unwrap(),
            "--state-dir",
            state.to_str().unwrap(),
            "--dry-run",
            "--diff",
        ],
        &[],
    );
    assert!(out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("-<html><head><title>Old</title></head></html>"));
    assert!(stderr.contains("+<html><head><title>New</title></head></html>"));
    // Nothing written to disk
    assert_eq!(fs::read_to_string(&target).unwrap(), orig);
    assert!(gz.exists());
    assert!(!state.exists());
}

#[test]
fn compressed_siblings_recompress_and_ignore() {
    let dir = tempdir().unwrap();
    let state = dir.path().join("state");

    // Target 1: recompress
    let t1 = dir.path().join("a.html");
    let t1_gz = dir.path().join("a.html.gz");
    let t1_br = dir.path().join("a.html.br");
    fs::write(&t1, "<title>Old</title>\n").unwrap();
    fs::write(&t1_gz, b"old-gz").unwrap();
    fs::write(&t1_br, b"old-br").unwrap();

    // Target 2: ignore
    let t2 = dir.path().join("b.html");
    let t2_gz = dir.path().join("b.html.gz");
    fs::write(&t2, "<title>Old</title>\n").unwrap();
    fs::write(&t2_gz, b"untouched-gz").unwrap();

    let cfg_path = dir.path().join("patchng.yaml");
    fs::write(
        &cfg_path,
        format!(
            r#"
version: 1
patches:
  - target: "{t1}"
    format: html
    compressed_siblings: recompress
    ops:
      - selector: title
        action: set_text
        content: Recompressed
  - target: "{t2}"
    format: html
    compressed_siblings: ignore
    ops:
      - selector: title
        action: set_text
        content: Ignored
"#,
            t1 = t1.display(),
            t2 = t2.display()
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
        &[],
    );
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    // Verify .gz decompresses to patched content
    let mut gz_out = String::new();
    GzDecoder::new(fs::File::open(&t1_gz).unwrap())
        .read_to_string(&mut gz_out)
        .unwrap();
    assert_eq!(gz_out, "<title>Recompressed</title>\n");

    // Verify .br decompresses to patched content
    let mut br_out = String::new();
    brotli::Decompressor::new(fs::File::open(&t1_br).unwrap(), 4096)
        .read_to_string(&mut br_out)
        .unwrap();
    assert_eq!(br_out, "<title>Recompressed</title>\n");

    // Verify ignore left b.html.gz untouched
    assert_eq!(fs::read(&t2_gz).unwrap(), b"untouched-gz");
}

#[test]
fn upstream_upgrade_refreshes_snapshot_and_status_check_modes() {
    let dir = tempdir().unwrap();
    let state = dir.path().join("state");
    let target = dir.path().join("index.html");
    let orig_v1 = "<html><head><title>Upstream</title></head><body>v1</body></html>\n";
    let orig_v2 = "<html><head><title>Upstream</title></head><body>v2-upgraded</body></html>\n";
    fs::write(&target, orig_v1).unwrap();

    let cfg = dir.path().join("patchng.yaml");
    fs::write(
        &cfg,
        format!(
            "version: 1\npatches:\n  - name: brand\n    target: \"{}\"\n    format: html\n    ops:\n      - selector: title\n        action: set_text\n        content: Branded\n",
            target.display()
        ),
    )
    .unwrap();

    // 1. --check before apply exits 2 and does not mutate disk
    let chk1 = run_patchng(
        &[
            "--config",
            cfg.to_str().unwrap(),
            "--state-dir",
            state.to_str().unwrap(),
            "--check",
        ],
        &[],
    );
    assert_eq!(chk1.status.code(), Some(2));
    assert_eq!(fs::read_to_string(&target).unwrap(), orig_v1);

    // 2. Apply patch
    let apply1 = run_patchng(
        &[
            "--config",
            cfg.to_str().unwrap(),
            "--state-dir",
            state.to_str().unwrap(),
        ],
        &[],
    );
    assert!(apply1.status.success());
    assert_eq!(
        fs::read_to_string(&target).unwrap(),
        "<html><head><title>Branded</title></head><body>v1</body></html>\n"
    );

    // 3. --check after apply exits 0
    let chk2 = run_patchng(
        &[
            "--config",
            cfg.to_str().unwrap(),
            "--state-dir",
            state.to_str().unwrap(),
            "--check",
        ],
        &[],
    );
    assert_eq!(chk2.status.code(), Some(0));

    // 4. --status reports "patched"
    let st1 = run_patchng(&["--state-dir", state.to_str().unwrap(), "--status"], &[]);
    assert!(st1.status.success());
    let st1_out = String::from_utf8_lossy(&st1.stdout);
    assert!(st1_out.contains("patched"), "stdout: {}", st1_out);

    // 5. Simulate upstream package upgrade overwriting target on disk
    fs::write(&target, orig_v2).unwrap();

    // --status now reports "drifted"
    let st2 = run_patchng(&["--state-dir", state.to_str().unwrap(), "--status"], &[]);
    assert!(st2.status.success());
    let st2_out = String::from_utf8_lossy(&st2.stdout);
    assert!(st2_out.contains("drifted"), "stdout: {}", st2_out);

    // Re-running patchng detects upstream upgrade, refreshes .orig to v2, and applies patch on v2
    let apply2 = run_patchng(
        &[
            "--config",
            cfg.to_str().unwrap(),
            "--state-dir",
            state.to_str().unwrap(),
        ],
        &[],
    );
    assert!(apply2.status.success());
    assert!(String::from_utf8_lossy(&apply2.stderr).contains("upstream change detected"));
    assert_eq!(
        fs::read_to_string(&target).unwrap(),
        "<html><head><title>Branded</title></head><body>v2-upgraded</body></html>\n"
    );

    // --restore now restores the refreshed v2 upstream file (not stale v1)
    let rest = run_patchng(
        &[
            "--config",
            cfg.to_str().unwrap(),
            "--state-dir",
            state.to_str().unwrap(),
            "--restore",
        ],
        &[],
    );
    assert!(rest.status.success());
    assert_eq!(fs::read_to_string(&target).unwrap(), orig_v2);
}
