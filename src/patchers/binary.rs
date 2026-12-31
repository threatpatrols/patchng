use anyhow::{Context, Result};
use flate2::read::ZlibDecoder;
use std::io::Read;
use std::path::Path;

use crate::config::{resolve_content, resolve_rel_path, BinaryOp};

#[derive(Debug, Clone)]
pub struct BinaryPatchOutcome {
    pub output: Vec<u8>,
    pub matched_ops: usize,
    pub unmatched_ops: Vec<String>,
}

pub fn apply(input: &[u8], ops: &[BinaryOp], patch_dir: &Path) -> Result<BinaryPatchOutcome> {
    let mut buf = input.to_vec();
    let mut matched_ops = 0usize;
    let mut unmatched_ops = Vec::new();

    for (idx, op) in ops.iter().enumerate() {
        match op {
            BinaryOp::ReplaceHex {
                find,
                replace,
                same_length,
                all,
                offset,
            } => {
                let find_bytes = parse_hex(find)
                    .with_context(|| format!("binary op #{}: invalid find hex", idx + 1))?;
                let repl_bytes = parse_hex(replace)
                    .with_context(|| format!("binary op #{}: invalid replace hex", idx + 1))?;
                if find_bytes.is_empty() {
                    anyhow::bail!("binary op #{}: find pattern cannot be empty", idx + 1);
                }
                if *same_length && find_bytes.len() != repl_bytes.len() {
                    anyhow::bail!(
                        "binary op #{}: replace_hex length mismatch ({} vs {}); set same_length: false to allow resizing",
                        idx + 1,
                        find_bytes.len(),
                        repl_bytes.len()
                    );
                }
                match replace_slice(&mut buf, &find_bytes, &repl_bytes, *all, *offset) {
                    Ok(true) => matched_ops += 1,
                    Ok(false) => unmatched_ops.push(format!(
                        "binary op #{}: hex pattern '{}' not found",
                        idx + 1,
                        find
                    )),
                    Err(e) => return Err(e),
                }
            }
            BinaryOp::ReplaceBytes {
                find,
                replace,
                same_length,
                pad_byte,
                all,
                offset,
            } => {
                let find_bytes = find.as_bytes();
                if find_bytes.is_empty() {
                    anyhow::bail!("binary op #{}: find pattern cannot be empty", idx + 1);
                }
                let mut repl_bytes = replace.as_bytes().to_vec();
                if let Some(pad) = pad_byte {
                    if repl_bytes.len() > find_bytes.len() {
                        anyhow::bail!(
                            "binary op #{}: replacement ({} bytes) is longer than find ({} bytes) when pad_byte is set",
                            idx + 1,
                            repl_bytes.len(),
                            find_bytes.len()
                        );
                    }
                    repl_bytes.resize(find_bytes.len(), *pad);
                }
                if *same_length && find_bytes.len() != repl_bytes.len() {
                    anyhow::bail!(
                        "binary op #{}: replace_bytes length mismatch ({} vs {}); set pad_byte or same_length: false",
                        idx + 1,
                        find_bytes.len(),
                        repl_bytes.len()
                    );
                }
                match replace_slice(&mut buf, find_bytes, &repl_bytes, *all, *offset) {
                    Ok(true) => matched_ops += 1,
                    Ok(false) => unmatched_ops.push(format!(
                        "binary op #{}: byte pattern '{}' not found",
                        idx + 1,
                        find
                    )),
                    Err(e) => return Err(e),
                }
            }
            BinaryOp::WriteAt { offset, hex, bytes } => {
                let data = match (hex, bytes) {
                    (Some(h), None) => parse_hex(h)
                        .with_context(|| format!("binary op #{}: invalid write_at hex", idx + 1))?,
                    (None, Some(s)) => s.as_bytes().to_vec(),
                    (Some(_), Some(_)) => {
                        anyhow::bail!(
                            "binary op #{}: write_at cannot specify both 'hex' and 'bytes'",
                            idx + 1
                        )
                    }
                    (None, None) => {
                        anyhow::bail!("binary op #{}: write_at requires 'hex' or 'bytes'", idx + 1)
                    }
                };
                let end = offset
                    .checked_add(data.len())
                    .ok_or_else(|| anyhow::anyhow!("binary op #{}: offset overflow", idx + 1))?;
                if end > buf.len() {
                    unmatched_ops.push(format!(
                        "binary op #{}: write_at offset {}..{} exceeds file size {}",
                        idx + 1,
                        offset,
                        end,
                        buf.len()
                    ));
                    continue;
                }
                buf[*offset..end].copy_from_slice(&data);
                matched_ops += 1;
            }
            BinaryOp::Bsdiff { from_file } => {
                let patch_path = resolve_rel_path(patch_dir, from_file);
                let patch_bytes = std::fs::read(&patch_path).with_context(|| {
                    format!(
                        "binary op #{}: failed to read bsdiff file {}",
                        idx + 1,
                        patch_path.display()
                    )
                })?;
                let mut out = Vec::new();
                bsdiff::patch(&buf, &mut patch_bytes.as_slice(), &mut out)
                    .with_context(|| format!("binary op #{}: bsdiff patch failed", idx + 1))?;
                buf = out;
                matched_ops += 1;
            }
            BinaryOp::GitBinary { content, from_file } => {
                let raw = resolve_content(content, from_file, patch_dir, false)?;
                match apply_git_binary_patch(&buf, &raw) {
                    Ok(out) => {
                        buf = out;
                        matched_ops += 1;
                    }
                    Err(e) => {
                        unmatched_ops.push(format!(
                            "binary op #{}: git_binary failed: {:#}",
                            idx + 1,
                            e
                        ));
                    }
                }
            }
        }
    }

    Ok(BinaryPatchOutcome {
        output: buf,
        matched_ops,
        unmatched_ops,
    })
}

/// Helper to generate a bsdiff delta file from `old_path` -> `new_path` written to `out_path`.
pub fn make_bsdiff_file(old_path: &Path, new_path: &Path, out_path: &Path) -> Result<()> {
    let old = std::fs::read(old_path)
        .with_context(|| format!("failed to read old file {}", old_path.display()))?;
    let new = std::fs::read(new_path)
        .with_context(|| format!("failed to read new file {}", new_path.display()))?;
    let mut patch = Vec::new();
    bsdiff::diff(&old, &new, &mut patch).context("bsdiff generation failed")?;
    std::fs::write(out_path, &patch)
        .with_context(|| format!("failed to write bsdiff output {}", out_path.display()))?;
    Ok(())
}

fn parse_hex(s: &str) -> Result<Vec<u8>> {
    let cleaned: String = s
        .chars()
        .filter(|c| !c.is_whitespace() && *c != ':' && *c != '_')
        .collect();
    let cleaned = cleaned.strip_prefix("0x").unwrap_or(&cleaned);
    hex::decode(cleaned).with_context(|| format!("invalid hex string '{}'", s))
}

fn replace_slice(
    buf: &mut Vec<u8>,
    find: &[u8],
    replace: &[u8],
    all: bool,
    exact_offset: Option<usize>,
) -> Result<bool> {
    if let Some(off) = exact_offset {
        let end = off
            .checked_add(find.len())
            .ok_or_else(|| anyhow::anyhow!("offset overflow"))?;
        if end > buf.len() || &buf[off..end] != find {
            return Ok(false);
        }
        buf.splice(off..end, replace.iter().copied());
        return Ok(true);
    }

    let mut pos = 0usize;
    let mut found_any = false;
    while pos + find.len() <= buf.len() {
        if let Some(rel) = find_subslice(&buf[pos..], find) {
            let abs = pos + rel;
            buf.splice(abs..abs + find.len(), replace.iter().copied());
            found_any = true;
            if !all {
                break;
            }
            pos = abs + replace.len();
        } else {
            break;
        }
    }
    Ok(found_any)
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

// --- Git Binary Patch (RFC 1924 / git base85 + zlib + git delta) ---

/// Upper bound (128 MiB) on decompressed GIT binary patch payloads and delta outputs
/// to guard against OOM/zlib-bomb inputs.
const MAX_GIT_BINARY_BYTES: usize = 128 * 1024 * 1024;

const GIT_BASE85_ALPHABET: &[u8; 85] =
    b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz!#$%&()*+-;<=>?@^_`{|}~";

fn apply_git_binary_patch(input: &[u8], raw: &str) -> Result<Vec<u8>> {
    let normalized = raw.replace("\r\n", "\n");
    let lines: Vec<&str> = normalized.lines().collect();

    // Find the `GIT binary patch` header (or direct `literal`/`delta` block)
    let mut i = 0;
    while i < lines.len() {
        if lines[i].trim() == "GIT binary patch" {
            i += 1;
            break;
        }
        if lines[i].starts_with("literal ") || lines[i].starts_with("delta ") {
            break;
        }
        i += 1;
    }

    if i >= lines.len() {
        anyhow::bail!("no 'GIT binary patch', 'literal', or 'delta' header found");
    }

    let header = lines[i].trim();
    let (kind, expected_size) = if let Some(sz) = header.strip_prefix("literal ") {
        (
            "literal",
            sz.trim().parse::<usize>().context("invalid literal size")?,
        )
    } else if let Some(sz) = header.strip_prefix("delta ") {
        (
            "delta",
            sz.trim().parse::<usize>().context("invalid delta size")?,
        )
    } else {
        anyhow::bail!("unexpected GIT binary patch header '{}'", header);
    };
    i += 1;

    let mut compressed = Vec::new();
    while i < lines.len() {
        let line = lines[i];
        if line.is_empty() {
            break;
        }
        decode_git_base85_line(line, &mut compressed)?;
        i += 1;
    }

    if expected_size > MAX_GIT_BINARY_BYTES {
        anyhow::bail!(
            "GIT binary patch declared size {} exceeds limit ({} bytes)",
            expected_size,
            MAX_GIT_BINARY_BYTES
        );
    }

    let mut decompressed = Vec::new();
    decompressed
        .try_reserve_exact(expected_size)
        .context("failed to allocate buffer for GIT binary patch")?;
    ZlibDecoder::new(compressed.as_slice())
        .take((MAX_GIT_BINARY_BYTES + 1) as u64)
        .read_to_end(&mut decompressed)
        .context("failed to zlib-decompress GIT binary patch")?;

    if decompressed.len() > MAX_GIT_BINARY_BYTES {
        anyhow::bail!(
            "GIT binary patch decompressed payload exceeds limit ({} bytes)",
            MAX_GIT_BINARY_BYTES
        );
    }

    if decompressed.len() != expected_size {
        anyhow::bail!(
            "GIT binary patch size mismatch (expected {}, got {})",
            expected_size,
            decompressed.len()
        );
    }

    match kind {
        "literal" => Ok(decompressed),
        "delta" => apply_git_delta(input, &decompressed),
        _ => unreachable!(),
    }
}

fn decode_git_base85_line(line: &str, out: &mut Vec<u8>) -> Result<()> {
    let bytes = line.as_bytes();
    if bytes.is_empty() {
        return Ok(());
    }
    let len_byte = bytes[0];
    let expected_bytes: usize = match len_byte {
        b'A'..=b'Z' => (len_byte - b'A' + 1) as usize,
        b'a'..=b'z' => (len_byte - b'a' + 27) as usize,
        _ => anyhow::bail!("invalid git base85 length prefix '{}'", len_byte as char),
    };

    let data = &bytes[1..];
    if data.len() % 5 != 0 {
        anyhow::bail!("invalid git base85 line length");
    }

    let mut decoded = Vec::with_capacity((data.len() / 5) * 4);
    for chunk in data.as_chunks::<5>().0 {
        let mut acc: u64 = 0;
        for &c in chunk {
            let val = GIT_BASE85_ALPHABET
                .iter()
                .position(|&x| x == c)
                .ok_or_else(|| anyhow::anyhow!("invalid git base85 char '{}'", c as char))?
                as u64;
            acc = acc * 85 + val;
        }
        if acc > u32::MAX as u64 {
            anyhow::bail!("git base85 value overflow");
        }
        decoded.extend_from_slice(&(acc as u32).to_be_bytes());
    }

    if decoded.len() < expected_bytes {
        anyhow::bail!("git base85 line shorter than declared length");
    }
    out.extend_from_slice(&decoded[..expected_bytes]);
    Ok(())
}

fn apply_git_delta(src: &[u8], delta: &[u8]) -> Result<Vec<u8>> {
    let mut pos = 0usize;
    let src_size = read_git_varint(delta, &mut pos)?;
    if src_size != src.len() {
        anyhow::bail!(
            "git delta source size mismatch (expected {}, got {})",
            src_size,
            src.len()
        );
    }
    let dst_size = read_git_varint(delta, &mut pos)?;
    if dst_size > MAX_GIT_BINARY_BYTES {
        anyhow::bail!(
            "git delta output size {} exceeds limit ({} bytes)",
            dst_size,
            MAX_GIT_BINARY_BYTES
        );
    }
    let mut dst = Vec::new();
    dst.try_reserve_exact(dst_size)
        .context("failed to allocate git delta output buffer")?;

    while pos < delta.len() {
        let cmd = delta[pos];
        pos += 1;
        if cmd & 0x80 != 0 {
            let mut cp_off: usize = 0;
            let mut cp_size: usize = 0;
            if cmd & 0x01 != 0 {
                cp_off |= next_byte(delta, &mut pos)? as usize;
            }
            if cmd & 0x02 != 0 {
                cp_off |= (next_byte(delta, &mut pos)? as usize) << 8;
            }
            if cmd & 0x04 != 0 {
                cp_off |= (next_byte(delta, &mut pos)? as usize) << 16;
            }
            if cmd & 0x08 != 0 {
                cp_off |= (next_byte(delta, &mut pos)? as usize) << 24;
            }
            if cmd & 0x10 != 0 {
                cp_size |= next_byte(delta, &mut pos)? as usize;
            }
            if cmd & 0x20 != 0 {
                cp_size |= (next_byte(delta, &mut pos)? as usize) << 8;
            }
            if cmd & 0x40 != 0 {
                cp_size |= (next_byte(delta, &mut pos)? as usize) << 16;
            }
            if cp_size == 0 {
                cp_size = 0x10000;
            }
            let end = cp_off
                .checked_add(cp_size)
                .ok_or_else(|| anyhow::anyhow!("git delta copy overflow"))?;
            if end > src.len() {
                anyhow::bail!("git delta copy range {}..{} out of bounds", cp_off, end);
            }
            dst.extend_from_slice(&src[cp_off..end]);
        } else if cmd != 0 {
            let count = cmd as usize;
            if pos + count > delta.len() {
                anyhow::bail!("git delta insert truncated");
            }
            dst.extend_from_slice(&delta[pos..pos + count]);
            pos += count;
        } else {
            anyhow::bail!("invalid git delta opcode 0x00");
        }
    }

    if dst.len() != dst_size {
        anyhow::bail!(
            "git delta output size mismatch (expected {}, got {})",
            dst_size,
            dst.len()
        );
    }
    Ok(dst)
}

fn read_git_varint(buf: &[u8], pos: &mut usize) -> Result<usize> {
    let mut val: usize = 0;
    let mut shift = 0u32;
    loop {
        let b = next_byte(buf, pos)?;
        val |= ((b & 0x7f) as usize) << shift;
        if b & 0x80 == 0 {
            return Ok(val);
        }
        shift += 7;
        if shift >= 64 {
            anyhow::bail!("git delta varint overflow");
        }
    }
}

fn next_byte(buf: &[u8], pos: &mut usize) -> Result<u8> {
    if *pos >= buf.len() {
        anyhow::bail!("unexpected EOF in git delta");
    }
    let b = buf[*pos];
    *pos += 1;
    Ok(b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::write::ZlibEncoder;
    use flate2::Compression;
    use std::io::Write;
    use tempfile::tempdir;

    fn encode_git_base85(data: &[u8]) -> String {
        let mut out = String::new();
        for chunk in data.chunks(52) {
            let prefix = if chunk.len() <= 26 {
                (b'A' + (chunk.len() as u8) - 1) as char
            } else {
                (b'a' + (chunk.len() as u8) - 27) as char
            };
            out.push(prefix);
            for word in chunk.chunks(4) {
                let mut padded = [0u8; 4];
                padded[..word.len()].copy_from_slice(word);
                let mut v = u32::from_be_bytes(padded);
                let mut chars = [0u8; 5];
                for i in (0..5).rev() {
                    chars[i] = GIT_BASE85_ALPHABET[(v % 85) as usize];
                    v /= 85;
                }
                out.push_str(std::str::from_utf8(&chars).unwrap());
            }
            out.push('\n');
        }
        out
    }

    #[test]
    fn replace_hex_replace_bytes_with_pad_and_write_at() {
        let orig = b"\x00\xde\xad\xbe\xefhttps://old.example.com/api\x00\x01\x02";
        let ops = vec![
            BinaryOp::ReplaceHex {
                find: "de ad be ef".into(),
                replace: "ca fe ba be".into(),
                same_length: true,
                all: false,
                offset: Some(1),
            },
            BinaryOp::ReplaceBytes {
                find: "https://old.example.com/api".into(),
                replace: "https://new.io".into(),
                same_length: true,
                pad_byte: Some(0x00),
                all: false,
                offset: None,
            },
            BinaryOp::WriteAt {
                offset: orig.len() - 2,
                hex: Some("ff ee".into()),
                bytes: None,
            },
        ];

        let out = apply(orig, &ops, Path::new(".")).unwrap();
        assert_eq!(out.matched_ops, 3);
        assert!(out.unmatched_ops.is_empty());
        assert_eq!(out.output.len(), orig.len());
        assert_eq!(&out.output[1..5], &[0xca, 0xfe, 0xba, 0xbe]);
        assert!(out.output.windows(14).any(|w| w == b"https://new.io"));
        assert_eq!(&out.output[orig.len() - 2..], &[0xff, 0xee]);
    }

    #[test]
    fn rejects_unequal_length_when_same_length_true() {
        let ops = vec![BinaryOp::ReplaceHex {
            find: "deadbeef".into(),
            replace: "cafe".into(),
            same_length: true,
            all: false,
            offset: None,
        }];
        assert!(apply(b"\xde\xad\xbe\xef", &ops, Path::new(".")).is_err());
    }

    #[test]
    fn bsdiff_roundtrip() {
        let dir = tempdir().unwrap();
        let old_p = dir.path().join("old.bin");
        let new_p = dir.path().join("new.bin");
        let diff_p = dir.path().join("delta.bsdiff");

        let old_bytes = b"\x89PNG\r\n\x1a\nOLD_PAYLOAD_1234567890";
        let new_bytes = b"\x89PNG\r\n\x1a\nNEW_PAYLOAD_ABCDEFGHIJKLMN";
        std::fs::write(&old_p, old_bytes).unwrap();
        std::fs::write(&new_p, new_bytes).unwrap();
        make_bsdiff_file(&old_p, &new_p, &diff_p).unwrap();

        let ops = vec![BinaryOp::Bsdiff {
            from_file: "delta.bsdiff".into(),
        }];
        let out = apply(old_bytes, &ops, dir.path()).unwrap();
        assert_eq!(out.matched_ops, 1);
        assert_eq!(out.output, new_bytes);
    }

    #[test]
    fn git_binary_literal_and_delta_patches() {
        // 1. Literal patch
        let target_new = b"\x00\x01\x02BINARY_NEW\xff";
        let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
        enc.write_all(target_new).unwrap();
        let z = enc.finish().unwrap();
        let literal_patch = format!(
            "GIT binary patch\nliteral {}\n{}\n",
            target_new.len(),
            encode_git_base85(&z)
        );
        let out = apply_git_binary_patch(b"anything", &literal_patch).unwrap();
        assert_eq!(out, target_new);

        // 2. Delta patch: copy first 6 bytes of src ("HELLO "), insert "PATCHNG"
        let src = b"HELLO WORLD";
        let mut delta = vec![
            src.len() as u8, // src_size = 11
            13u8,            // dst_size = 13 ("HELLO PATCHNG")
            0x80 | 0x10,     // COPY: offset=0, size=1 byte
            6,               // cp_size = 6 ("HELLO ")
            7,               // INSERT 7 bytes
        ];
        delta.extend_from_slice(b"PATCHNG");

        let mut enc2 = ZlibEncoder::new(Vec::new(), Compression::default());
        enc2.write_all(&delta).unwrap();
        let z2 = enc2.finish().unwrap();
        let delta_patch = format!(
            "GIT binary patch\ndelta {}\n{}\n",
            delta.len(),
            encode_git_base85(&z2)
        );
        let out2 = apply_git_binary_patch(src, &delta_patch).unwrap();
        assert_eq!(out2, b"HELLO PATCHNG");
    }

    #[test]
    fn git_binary_rejects_oversized_declared_payload() {
        let huge = format!(
            "GIT binary patch\nliteral {}\nA00000\n",
            MAX_GIT_BINARY_BYTES + 1
        );
        let err = apply_git_binary_patch(b"", &huge).unwrap_err();
        assert!(format!("{:#}", err).contains("exceeds limit"));
    }
}
