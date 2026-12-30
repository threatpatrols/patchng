use crate::common::run_patchng;
use sha2::{Digest, Sha256};
use std::fs;
use tempfile::tempdir;

fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    hex::encode(h.finalize())
}

#[test]
fn expected_sha256_guards_binary_text_and_overlay() {
    let dir = tempdir().unwrap();
    let patch_dir = dir.path().join("patchng");
    let state = dir.path().join("state");
    fs::create_dir_all(&patch_dir).unwrap();

    let html = dir.path().join("index.html");
    let orig_html = b"<title>Upstream</title>\n";
    fs::write(&html, orig_html).unwrap();
    let good_sha = sha256_hex(orig_html);

    // 1. Mismatched expected_sha256 with on_no_match: fail aborts without mutating
    let cfg_bad = patch_dir.join("bad.yaml");
    fs::write(
        &cfg_bad,
        format!(
            "version: 1\npatches:\n  - target: \"{}\"\n    format: html\n    expected_sha256: \"0000000000000000000000000000000000000000000000000000000000000000\"\n    on_no_match: fail\n    ops:\n      - selector: title\n        action: set_text\n        content: ShouldNotApply\n",
            html.display()
        ),
    )
    .unwrap();
    let out = run_patchng(
        &[
            "--config",
            cfg_bad.to_str().unwrap(),
            "--state-dir",
            state.to_str().unwrap(),
        ],
        &[],
    );
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("expected_sha256"));
    assert_eq!(fs::read(&html).unwrap(), orig_html);

    // 2. Matching expected_sha256 succeeds
    let cfg_good = patch_dir.join("good.yaml");
    fs::write(
        &cfg_good,
        format!(
            "version: 1\npatches:\n  - target: \"{}\"\n    format: html\n    expected_sha256: \"{}\"\n    on_no_match: fail\n    ops:\n      - selector: title\n        action: set_text\n        content: Verified\n",
            html.display(),
            good_sha
        ),
    )
    .unwrap();
    let out = run_patchng(
        &[
            "--config",
            cfg_good.to_str().unwrap(),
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
        fs::read_to_string(&html).unwrap(),
        "<title>Verified</title>\n"
    );

    // 3. Overlay expected_sha256 mismatch aborts cleanly
    let bin_target = dir.path().join("logo.png");
    let bin_src = patch_dir.join("new.png");
    fs::write(&bin_target, b"\x89PNG_ORIG").unwrap();
    fs::write(&bin_src, b"\x89PNG_NEW").unwrap();
    let cfg_ov = patch_dir.join("ov.yaml");
    fs::write(
        &cfg_ov,
        format!(
            "version: 1\npatches:\n  - format: overlay\n    src: new.png\n    dest: \"{}\"\n    expected_sha256: \"deadbeef\"\n    on_no_match: fail\n",
            bin_target.display()
        ),
    )
    .unwrap();
    let out_ov = run_patchng(
        &[
            "--config",
            cfg_ov.to_str().unwrap(),
            "--patch-dir",
            patch_dir.to_str().unwrap(),
            "--state-dir",
            state.to_str().unwrap(),
        ],
        &[],
    );
    assert!(!out_ov.status.success());
    assert_eq!(fs::read(&bin_target).unwrap(), b"\x89PNG_ORIG");
}

#[test]
fn binary_replace_hex_bytes_write_at_and_restore() {
    let dir = tempdir().unwrap();
    let target = dir.path().join("app.wasm");
    let state = dir.path().join("state");
    let orig: &[u8] =
        b"\x00asm\x01\x00\x00\x00https://telemetry.upstream.invalid/v1\x00\xde\xad\xbe\xef";
    fs::write(&target, orig).unwrap();
    let orig_sha = sha256_hex(orig);

    let cfg = dir.path().join("patchng.yaml");
    fs::write(
        &cfg,
        format!(
            r#"
version: 1
patches:
  - name: wasm-patch
    target: "{target}"
    format: binary
    expected_sha256: "{sha}"
    on_no_match: fail
    ops:
      - action: replace_bytes
        find: "https://telemetry.upstream.invalid/v1"
        replace: "https://127.0.0.1"
        pad_byte: 0
      - action: replace_hex
        find: "de ad be ef"
        replace: "ca fe ba be"
      - action: write_at
        offset: 4
        hex: "02"
"#,
            target = target.display(),
            sha = orig_sha
        ),
    )
    .unwrap();

    // Run 1 & Run 2 (idempotent)
    for _ in 0..2 {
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
        let patched = fs::read(&target).unwrap();
        assert_eq!(patched.len(), orig.len());
        assert_eq!(patched[4], 0x02);
        assert!(patched.windows(17).any(|w| w == b"https://127.0.0.1"));
        assert!(!patched.windows(9).any(|w| w == b"telemetry"));
        assert_eq!(&patched[patched.len() - 4..], &[0xca, 0xfe, 0xba, 0xbe]);
    }

    // Restore brings back exact original binary
    let out = run_patchng(
        &[
            "--config",
            cfg.to_str().unwrap(),
            "--state-dir",
            state.to_str().unwrap(),
            "--restore",
        ],
        &[],
    );
    assert!(out.status.success());
    assert_eq!(fs::read(&target).unwrap(), orig);
}

#[test]
fn binary_bsdiff_make_apply_and_restore() {
    let dir = tempdir().unwrap();
    let patch_dir = dir.path().join("patchng");
    let state = dir.path().join("state");
    fs::create_dir_all(&patch_dir).unwrap();

    let old_bin = dir.path().join("vendor.bin");
    let new_bin = dir.path().join("vendor.new.bin");
    let delta_file = patch_dir.join("vendor.bsdiff");

    let old_bytes = b"\x7fELF_OLD_HEADER_0123456789_PAYLOAD_AAAA";
    let new_bytes = b"\x7fELF_NEW_HEADER_9876543210_PAYLOAD_BBBB_EXTENDED";
    fs::write(&old_bin, old_bytes).unwrap();
    fs::write(&new_bin, new_bytes).unwrap();

    // Generate bsdiff delta using patchng --make-bsdiff
    let mk = run_patchng(
        &[
            "--make-bsdiff",
            old_bin.to_str().unwrap(),
            new_bin.to_str().unwrap(),
            delta_file.to_str().unwrap(),
        ],
        &[],
    );
    assert!(
        mk.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&mk.stderr)
    );
    assert!(delta_file.exists());

    // Apply bsdiff delta via manifest
    let cfg = patch_dir.join("patchng.yaml");
    fs::write(
        &cfg,
        format!(
            "version: 1\npatches:\n  - name: bsdiff-update\n    target: \"{}\"\n    format: binary\n    expected_sha256: \"{}\"\n    on_no_match: fail\n    ops:\n      - action: bsdiff\n        from_file: vendor.bsdiff\n",
            old_bin.display(),
            sha256_hex(old_bytes)
        ),
    )
    .unwrap();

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
    assert_eq!(fs::read(&old_bin).unwrap(), new_bytes);

    // Restore returns exact original bytes
    let out_r = run_patchng(
        &[
            "--config",
            cfg.to_str().unwrap(),
            "--state-dir",
            state.to_str().unwrap(),
            "--restore",
        ],
        &[],
    );
    assert!(out_r.status.success());
    assert_eq!(fs::read(&old_bin).unwrap(), old_bytes);
}
