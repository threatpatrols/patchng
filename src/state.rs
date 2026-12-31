use anyhow::{Context, Result};
use flate2::write::GzEncoder;
use flate2::Compression;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io::Write;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

use crate::config::CompressedPolicy;

#[derive(Debug, Default, Serialize, Deserialize)]
struct StateIndex {
    entries: BTreeMap<String, SnapshotEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SnapshotEntry {
    target: String,
    snapshot_file: String,
    existed: bool,
    mode: Option<u32>,
    #[serde(default)]
    uid: Option<u32>,
    #[serde(default)]
    gid: Option<u32>,
    orig_sha256: Option<String>,
    last_patched_sha256: Option<String>,
}

pub struct TargetStatus {
    pub target: String,
    pub state: &'static str,
    pub orig_sha256: Option<String>,
    pub disk_sha256: Option<String>,
}

pub struct StateStore {
    dir: PathBuf,
    dry_run: bool,
    index: StateIndex,
    writable: bool,
    refreshed_targets: Vec<PathBuf>,
}

impl StateStore {
    pub fn open(preferred_dir: Option<PathBuf>, dry_run: bool) -> Self {
        let euid = nix::unistd::geteuid().as_raw();
        let tmp_fallback = PathBuf::from(format!("/tmp/.patchng-state-{}", euid));
        let candidates: Vec<PathBuf> = if let Some(d) = preferred_dir {
            vec![d]
        } else {
            let mut list = vec![PathBuf::from("/var/lib/patchng")];
            if let Ok(home) = std::env::var("HOME") {
                if !home.is_empty() {
                    list.push(PathBuf::from(home).join(".patchng-state"));
                }
            }
            list.push(tmp_fallback.clone());
            list
        };

        let mut chosen = candidates.last().unwrap().clone();
        let mut writable = false;

        for cand in &candidates {
            let is_tmp_fallback = cand == &tmp_fallback;
            if is_tmp_fallback && !is_safe_tmp_state_dir(cand, euid) {
                continue;
            }
            if dry_run {
                if cand.join("index.json").exists() {
                    chosen = cand.clone();
                    writable = true;
                    break;
                }
                continue;
            }
            if fs::create_dir_all(cand.join("snapshots")).is_ok() {
                if is_tmp_fallback {
                    let _ = fs::set_permissions(cand, fs::Permissions::from_mode(0o700));
                    if !is_safe_tmp_state_dir(cand, euid) {
                        continue;
                    }
                }
                // Probe write access
                let probe = cand.join(".probe");
                if fs::write(&probe, b"").is_ok() {
                    let _ = fs::remove_file(&probe);
                    chosen = cand.clone();
                    writable = true;
                    break;
                }
            }
        }

        let index_path = chosen.join("index.json");
        let index = if index_path.exists() {
            fs::read_to_string(&index_path)
                .ok()
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_default()
        } else {
            StateIndex::default()
        };

        Self {
            dir: chosen,
            dry_run,
            index,
            writable,
            refreshed_targets: Vec::new(),
        }
    }

    pub fn take_refreshed_targets(&mut self) -> Vec<PathBuf> {
        std::mem::take(&mut self.refreshed_targets)
    }

    pub fn status_report(&self) -> Vec<TargetStatus> {
        self.index
            .entries
            .values()
            .map(|entry| {
                let target_path = Path::new(&entry.target);
                let disk_bytes = fs::read(target_path).ok();
                let disk_sha = disk_bytes.as_deref().map(sha256_hex);
                let state = if entry.existed {
                    match &disk_sha {
                        None => "deleted",
                        Some(sha) if entry.orig_sha256.as_deref() == Some(sha.as_str()) => "clean",
                        Some(sha) if entry.last_patched_sha256.as_deref() == Some(sha.as_str()) => {
                            "patched"
                        }
                        Some(_) => "drifted",
                    }
                } else if target_path.exists() {
                    "created"
                } else {
                    "missing"
                };
                TargetStatus {
                    target: entry.target.clone(),
                    state,
                    orig_sha256: entry.orig_sha256.clone(),
                    disk_sha256: disk_sha,
                }
            })
            .collect()
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn is_writable(&self) -> bool {
        self.writable
    }

    /// Reads the clean base bytes for a target file (from snapshot if present, otherwise from disk
    /// after creating a snapshot first). If the on-disk file was modified out-of-band (for example
    /// by an upstream package upgrade) so it matches neither `last_patched_sha256` nor
    /// `orig_sha256`, the snapshot is refreshed from the new on-disk baseline.
    pub fn load_base_bytes(&mut self, target: &Path) -> Result<Option<Vec<u8>>> {
        let key = path_key(target);
        if let Some(entry) = self.index.entries.get(&key).cloned() {
            if !entry.existed {
                return Ok(None);
            }
            let snap_path = self.dir.join("snapshots").join(&entry.snapshot_file);
            if snap_path.exists() {
                if let Ok(disk_data) = fs::read(target) {
                    let disk_sha = sha256_hex(&disk_data);
                    let matches_patched =
                        entry.last_patched_sha256.as_deref() == Some(disk_sha.as_str());
                    let matches_orig = entry.orig_sha256.as_deref() == Some(disk_sha.as_str());
                    if !matches_patched && !matches_orig {
                        // Upstream package upgrade or out-of-band edit detected: refresh baseline
                        if !self.dry_run && self.writable {
                            let meta = fs::metadata(target).ok();
                            fs::write(&snap_path, &disk_data).with_context(|| {
                                format!("failed to refresh snapshot {}", snap_path.display())
                            })?;
                            if let Some(e) = self.index.entries.get_mut(&key) {
                                e.orig_sha256 = Some(disk_sha);
                                e.last_patched_sha256 = None;
                                e.mode = meta.as_ref().map(|m| m.permissions().mode());
                                e.uid = meta.as_ref().map(|m| m.uid());
                                e.gid = meta.as_ref().map(|m| m.gid());
                            }
                            self.save_index()?;
                        }
                        self.refreshed_targets.push(target.to_path_buf());
                        return Ok(Some(disk_data));
                    }
                }
                let data = fs::read(&snap_path)
                    .with_context(|| format!("failed to read snapshot {}", snap_path.display()))?;
                return Ok(Some(data));
            }
        }

        if !target.exists() {
            return Ok(None);
        }

        let data = fs::read(target)
            .with_context(|| format!("failed to read target {}", target.display()))?;
        let meta = fs::metadata(target).ok();
        let mode = meta.as_ref().map(|m| m.permissions().mode());
        let uid = meta.as_ref().map(|m| m.uid());
        let gid = meta.as_ref().map(|m| m.gid());
        let sha = sha256_hex(&data);

        if !self.dry_run && self.writable {
            let snap_name = format!("{}.orig", key);
            let snap_path = self.dir.join("snapshots").join(&snap_name);
            fs::write(&snap_path, &data)
                .with_context(|| format!("failed to write snapshot {}", snap_path.display()))?;
            self.index.entries.insert(
                key,
                SnapshotEntry {
                    target: target.to_string_lossy().to_string(),
                    snapshot_file: snap_name,
                    existed: true,
                    mode,
                    uid,
                    gid,
                    orig_sha256: Some(sha),
                    last_patched_sha256: None,
                },
            );
            self.save_index()?;
        }

        Ok(Some(data))
    }

    /// Records that an overlay created a previously non-existent file so it can be removed on restore.
    pub fn record_created_target(&mut self, target: &Path) -> Result<()> {
        let key = path_key(target);
        if self.index.entries.contains_key(&key) {
            return Ok(());
        }
        if !self.dry_run && self.writable {
            self.index.entries.insert(
                key.clone(),
                SnapshotEntry {
                    target: target.to_string_lossy().to_string(),
                    snapshot_file: format!("{}.none", key),
                    existed: false,
                    mode: None,
                    uid: None,
                    gid: None,
                    orig_sha256: None,
                    last_patched_sha256: None,
                },
            );
            self.save_index()?;
        }
        Ok(())
    }

    /// Writes patched bytes to `target` if different from current disk bytes.
    /// Returns `Ok(true)` if the file was modified (or would be modified in dry-run).
    pub fn write_target(
        &mut self,
        target: &Path,
        new_bytes: &[u8],
        compressed: CompressedPolicy,
        print_diff: bool,
    ) -> Result<bool> {
        let existing = fs::read(target).ok();
        if existing.as_deref() == Some(new_bytes) {
            return Ok(false);
        }

        if print_diff {
            if let (Some(old_bytes), Ok(new_str)) = (&existing, std::str::from_utf8(new_bytes)) {
                if let Ok(old_str) = std::str::from_utf8(old_bytes) {
                    let patch = diffy::create_patch(old_str, new_str);
                    eprintln!("--- {}", target.display());
                    eprintln!("+++ {} (patched)", target.display());
                    eprint!("{}", patch);
                }
            } else {
                eprintln!("[patchng] diff: {} (binary or new file)", target.display());
            }
        }

        if self.dry_run {
            return Ok(true);
        }

        let meta = fs::metadata(target).ok();
        let mode = meta.as_ref().map(|m| m.permissions().mode());
        let uid = meta.as_ref().map(|m| m.uid());
        let gid = meta.as_ref().map(|m| m.gid());
        atomic_or_inplace_write(target, new_bytes, mode, uid, gid)?;
        handle_compressed_siblings(target, new_bytes, compressed)?;

        let key = path_key(target);
        if let Some(entry) = self.index.entries.get_mut(&key) {
            entry.last_patched_sha256 = Some(sha256_hex(new_bytes));
            self.save_index()?;
        }

        Ok(true)
    }

    /// Deletes a target file (after snapshotting it if not already snapshotted) and cleans up
    /// compressed siblings. Returns `Ok(true)` if the file existed and was deleted (or would be).
    pub fn delete_target(
        &mut self,
        target: &Path,
        compressed: CompressedPolicy,
        print_diff: bool,
    ) -> Result<bool> {
        if !target.exists() {
            return Ok(false);
        }
        // Snapshot original bytes so --restore / PATCHNG_DISABLE=1 can recreate it
        let _ = self.load_base_bytes(target)?;

        if print_diff {
            eprintln!("--- {}", target.display());
            eprintln!("+++ /dev/null (deleted)");
        }

        if self.dry_run {
            return Ok(true);
        }

        fs::remove_file(target)
            .with_context(|| format!("failed to delete target {}", target.display()))?;
        if compressed != CompressedPolicy::Ignore {
            let gz = PathBuf::from(format!("{}.gz", target.display()));
            let br = PathBuf::from(format!("{}.br", target.display()));
            if gz.exists() {
                let _ = fs::remove_file(&gz);
            }
            if br.exists() {
                let _ = fs::remove_file(&br);
            }
        }
        Ok(true)
    }

    /// Restores every tracked target (optionally excluding `keep_targets`) back to its original state.
    pub fn restore_untracked(
        &mut self,
        keep_targets: &HashSet<PathBuf>,
        compressed: CompressedPolicy,
    ) -> Result<usize> {
        let keys: Vec<String> = self.index.entries.keys().cloned().collect();
        let mut restored = 0usize;

        for key in keys {
            let entry = match self.index.entries.get(&key) {
                Some(e) => e.clone(),
                None => continue,
            };
            let target = PathBuf::from(&entry.target);
            if keep_targets.contains(&target) {
                continue;
            }

            if entry.existed {
                let snap_path = self.dir.join("snapshots").join(&entry.snapshot_file);
                if !snap_path.exists() {
                    continue;
                }
                let orig_bytes = fs::read(&snap_path)?;
                let current = fs::read(&target).ok();
                if current.as_deref() != Some(orig_bytes.as_slice()) {
                    if !self.dry_run {
                        atomic_or_inplace_write(
                            &target,
                            &orig_bytes,
                            entry.mode,
                            entry.uid,
                            entry.gid,
                        )?;
                        handle_compressed_siblings(&target, &orig_bytes, compressed)?;
                    }
                    restored += 1;
                }
            } else if target.exists() {
                if !self.dry_run {
                    let _ = fs::remove_file(&target);
                }
                restored += 1;
            }
        }

        Ok(restored)
    }

    fn save_index(&self) -> Result<()> {
        if self.dry_run || !self.writable {
            return Ok(());
        }
        let path = self.dir.join("index.json");
        let body = serde_json::to_string_pretty(&self.index)?;
        atomic_or_inplace_write(&path, body.as_bytes(), Some(0o600), None, None)
    }
}

fn is_safe_tmp_state_dir(path: &Path, expected_uid: u32) -> bool {
    match fs::symlink_metadata(path) {
        Ok(meta) => !meta.file_type().is_symlink() && meta.is_dir() && meta.uid() == expected_uid,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => true,
        Err(_) => false,
    }
}

fn path_key(path: &Path) -> String {
    let mut hasher = Sha256::new();
    hasher.update(path.to_string_lossy().as_bytes());
    hex::encode(hasher.finalize())
}

pub fn sha256_hex(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    hex::encode(hasher.finalize())
}

pub fn atomic_or_inplace_write(
    target: &Path,
    data: &[u8],
    mode: Option<u32>,
    uid: Option<u32>,
    gid: Option<u32>,
) -> Result<()> {
    // If target is an existing symlink, resolve it so rename updates the symlink target
    // rather than replacing the symlink itself with a regular file.
    let write_dest: PathBuf = match fs::symlink_metadata(target) {
        Ok(m) if m.file_type().is_symlink() => {
            fs::canonicalize(target).unwrap_or_else(|_| target.to_path_buf())
        }
        _ => target.to_path_buf(),
    };

    if let Some(parent) = write_dest.parent() {
        if !parent.exists() {
            fs::create_dir_all(parent)
                .with_context(|| format!("failed to create parent dir {}", parent.display()))?;
        }
        let base_name = write_dest
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "file".to_string());
        let pid = std::process::id();

        // Use O_EXCL (create_new) to prevent symlink/race attacks on temporary files
        for attempt in 0u32..16 {
            let tmp_name = format!(".{}.patchng.tmp.{}.{}", base_name, pid, attempt);
            let tmp_path = parent.join(tmp_name);
            match fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&tmp_path)
            {
                Ok(mut f) => {
                    if f.write_all(data).is_ok() && f.sync_all().is_ok() {
                        drop(f);
                        if let Some(m) = mode {
                            let _ = fs::set_permissions(&tmp_path, fs::Permissions::from_mode(m));
                        }
                        if uid.is_some() || gid.is_some() {
                            let _ = std::os::unix::fs::chown(&tmp_path, uid, gid);
                        }
                        if fs::rename(&tmp_path, &write_dest).is_ok() {
                            return Ok(());
                        }
                    }
                    let _ = fs::remove_file(&tmp_path);
                    break;
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(_) => break,
            }
        }
    }

    // Fallback: in-place write (when parent directory is not writable but target file is)
    fs::write(&write_dest, data)
        .with_context(|| format!("failed to write target {}", write_dest.display()))?;
    Ok(())
}

fn handle_compressed_siblings(target: &Path, data: &[u8], policy: CompressedPolicy) -> Result<()> {
    if policy == CompressedPolicy::Ignore {
        return Ok(());
    }

    let gz_path = PathBuf::from(format!("{}.gz", target.display()));
    let br_path = PathBuf::from(format!("{}.br", target.display()));

    match policy {
        CompressedPolicy::Remove => {
            if gz_path.exists() {
                let _ = fs::remove_file(&gz_path);
            }
            if br_path.exists() {
                let _ = fs::remove_file(&br_path);
            }
        }
        CompressedPolicy::Recompress => {
            if gz_path.exists() {
                let gz_meta = fs::metadata(&gz_path).ok();
                let gz_mode = gz_meta.as_ref().map(|m| m.permissions().mode());
                let gz_uid = gz_meta.as_ref().map(|m| m.uid());
                let gz_gid = gz_meta.as_ref().map(|m| m.gid());
                let mut enc = GzEncoder::new(Vec::new(), Compression::default());
                enc.write_all(data)?;
                let gz_bytes = enc.finish()?;
                atomic_or_inplace_write(&gz_path, &gz_bytes, gz_mode, gz_uid, gz_gid)?;
            }
            if br_path.exists() {
                let br_meta = fs::metadata(&br_path).ok();
                let br_mode = br_meta.as_ref().map(|m| m.permissions().mode());
                let br_uid = br_meta.as_ref().map(|m| m.uid());
                let br_gid = br_meta.as_ref().map(|m| m.gid());
                let mut br_bytes = Vec::new();
                {
                    let mut enc = brotli::CompressorWriter::new(&mut br_bytes, 4096, 6, 22);
                    enc.write_all(data)?;
                }
                atomic_or_inplace_write(&br_path, &br_bytes, br_mode, br_uid, br_gid)?;
            }
        }
        CompressedPolicy::Ignore => {}
    }

    Ok(())
}
