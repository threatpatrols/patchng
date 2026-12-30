use crate::common::run_patchng;
use std::fs;
use tempfile::tempdir;

#[test]
fn overlay_directory_handles_text_envsubst_binary_and_restore() {
    let dir = tempdir().unwrap();
    let patch_dir = dir.path().join("patchng");
    let assets_src = patch_dir.join("assets");
    let dest = dir.path().join("dest");
    let state = dir.path().join("state");
    fs::create_dir_all(&assets_src).unwrap();
    fs::create_dir_all(&dest).unwrap();

    // Existing file in dest that will be overwritten
    let existing = dest.join("robots.txt");
    fs::write(&existing, "Original robots\n").unwrap();

    // Source files: UTF-8 template + non-UTF-8 binary PNG header
    fs::write(
        assets_src.join("robots.txt"),
        "Disallow: ${ROBOTS_PATH:-/admin}\n",
    )
    .unwrap();
    let png_bytes: &[u8] = &[
        0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0xff, 0xfe, 0x00,
    ];
    fs::write(assets_src.join("logo.png"), png_bytes).unwrap();

    let cfg_path = patch_dir.join("patchng.yaml");
    fs::write(
        &cfg_path,
        format!(
            "version: 1\npatches:\n  - name: overlay-all\n    format: overlay\n    src: assets\n    dest: \"{}\"\n    envsubst: true\n",
            dest.display()
        ),
    )
    .unwrap();

    let out = run_patchng(
        &[
            "--config",
            cfg_path.to_str().unwrap(),
            "--patch-dir",
            patch_dir.to_str().unwrap(),
            "--state-dir",
            state.to_str().unwrap(),
        ],
        &[("ROBOTS_PATH", "/private")],
    );
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        fs::read_to_string(&existing).unwrap(),
        "Disallow: /private\n"
    );
    assert_eq!(fs::read(dest.join("logo.png")).unwrap(), png_bytes);

    // Restore: overwritten file restored, newly created file deleted
    let out = run_patchng(
        &[
            "--config",
            cfg_path.to_str().unwrap(),
            "--state-dir",
            state.to_str().unwrap(),
            "--restore",
        ],
        &[],
    );
    assert!(out.status.success());
    assert_eq!(fs::read_to_string(&existing).unwrap(), "Original robots\n");
    assert!(!dest.join("logo.png").exists());
}

#[test]
fn overlay_only_if_exists_guards_missing_targets() {
    let dir = tempdir().unwrap();
    let patch_dir = dir.path().join("patchng");
    let dest = dir.path().join("public");
    let state = dir.path().join("state");
    fs::create_dir_all(&patch_dir).unwrap();
    fs::create_dir_all(&dest).unwrap();

    let custom_ico: &[u8] = &[0x00, 0x00, 0x01, 0x00, 0xAA, 0xBB];
    fs::write(patch_dir.join("favicon.ico"), custom_ico).unwrap();

    // Missing destination with only_if_exists + on_missing: warn -> does NOT create file
    let cfg_warn = patch_dir.join("warn.yaml");
    fs::write(
        &cfg_warn,
        format!(
            "version: 1\npatches:\n  - format: overlay\n    src: favicon.ico\n    dest: \"{}/favicon.ico\"\n    only_if_exists: true\n    on_missing: warn\n",
            dest.display()
        ),
    )
    .unwrap();
    let out = run_patchng(
        &[
            "--config",
            cfg_warn.to_str().unwrap(),
            "--patch-dir",
            patch_dir.to_str().unwrap(),
            "--state-dir",
            state.to_str().unwrap(),
        ],
        &[],
    );
    assert!(out.status.success());
    assert!(!dest.join("favicon.ico").exists());

    // Missing destination with only_if_exists + on_missing: fail -> aborts non-zero
    let cfg_fail = patch_dir.join("fail.yaml");
    fs::write(
        &cfg_fail,
        format!(
            "version: 1\npatches:\n  - format: overlay\n    src: favicon.ico\n    dest: \"{}/favicon.ico\"\n    only_if_exists: true\n    on_missing: fail\n",
            dest.display()
        ),
    )
    .unwrap();
    let out = run_patchng(
        &[
            "--config",
            cfg_fail.to_str().unwrap(),
            "--patch-dir",
            patch_dir.to_str().unwrap(),
            "--state-dir",
            state.to_str().unwrap(),
        ],
        &[],
    );
    assert!(!out.status.success());

    // Once target exists, only_if_exists overwrites it cleanly
    fs::write(dest.join("favicon.ico"), b"upstream-ico").unwrap();
    let out = run_patchng(
        &[
            "--config",
            cfg_fail.to_str().unwrap(),
            "--patch-dir",
            patch_dir.to_str().unwrap(),
            "--state-dir",
            state.to_str().unwrap(),
        ],
        &[],
    );
    assert!(out.status.success());
    assert_eq!(fs::read(dest.join("favicon.ico")).unwrap(), custom_ico);
}

#[test]
fn overlay_dest_glob_replaces_hashed_favicons_and_restores() {
    let dir = tempdir().unwrap();
    let patch_dir = dir.path().join("patchng");
    let assets = dir.path().join("assets");
    let state = dir.path().join("state");
    fs::create_dir_all(&patch_dir).unwrap();
    fs::create_dir_all(&assets).unwrap();

    let custom_png: &[u8] = &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0x42];
    fs::write(patch_dir.join("favicon.png"), custom_png).unwrap();

    let h1 = assets.join("favicon-a1b2c3.png");
    let h1_gz = assets.join("favicon-a1b2c3.png.gz");
    let h2 = assets.join("favicon-d4e5f6.png");
    let other = assets.join("banner.png");
    fs::write(&h1, b"orig-h1").unwrap();
    fs::write(&h1_gz, b"stale-gz").unwrap();
    fs::write(&h2, b"orig-h2").unwrap();
    fs::write(&other, b"keep-banner").unwrap();

    let cfg = patch_dir.join("patchng.yaml");
    fs::write(
        &cfg,
        format!(
            "version: 1\npatches:\n  - name: hashed-favicons\n    format: overlay\n    src: favicon.png\n    dest_glob: \"{}/favicon-*.png\"\n    on_missing: fail\n",
            assets.display()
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
    assert_eq!(fs::read(&h1).unwrap(), custom_png);
    assert_eq!(fs::read(&h2).unwrap(), custom_png);
    assert!(!h1_gz.exists());
    assert_eq!(fs::read(&other).unwrap(), b"keep-banner");

    // Restore reverts both hashed favicons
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
    assert_eq!(fs::read(&h1).unwrap(), b"orig-h1");
    assert_eq!(fs::read(&h2).unwrap(), b"orig-h2");
}

#[test]
fn overlay_envsubst_expands_src_path_for_multitenant() {
    let dir = tempdir().unwrap();
    let patch_dir = dir.path().join("patchng");
    let tenant_dir = patch_dir.join("brands").join("acme");
    let dest = dir.path().join("public");
    let state = dir.path().join("state");
    fs::create_dir_all(&tenant_dir).unwrap();
    fs::create_dir_all(&dest).unwrap();

    let acme_ico: &[u8] = &[0x00, 0x00, 0x01, 0x00, 0xAC, 0xAE];
    fs::write(tenant_dir.join("favicon.ico"), acme_ico).unwrap();

    let cfg = patch_dir.join("patchng.yaml");
    fs::write(
        &cfg,
        format!(
            "version: 1\npatches:\n  - format: overlay\n    src: \"brands/${{TENANT:-default}}/favicon.ico\"\n    dest: \"{}/favicon.ico\"\n    envsubst: true\n",
            dest.display()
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
        &[("TENANT", "acme")],
    );
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(fs::read(dest.join("favicon.ico")).unwrap(), acme_ico);
}
