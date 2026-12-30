use anyhow::{bail, Context, Result};
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use flate2::Compression;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};

pub const OVERLAY_MAGIC: &[u8; 8] = b"AETHSET1";
pub const TRAILER_LEN: u64 = 8 + 32 + 8; // payload_len (u64) + sha256 (32B) + magic (8B)
pub const MANIFEST_ENTRY_NAME: &str = "manifest.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComponentManifest {
    pub id: String,
    pub name: String,
    pub description: String,
    pub size_mb: u64,
    pub default_checked: bool,
    pub available: bool,
    pub requires_elevation: bool,
    pub files: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetupManifest {
    pub product_name: String,
    pub version: String,
    pub build_date: String,
    pub publisher: String,
    pub architecture: String,
    pub base_size_mb: u64,
    pub core_files: Vec<String>,
    pub components: Vec<ComponentManifest>,
    pub release_notes: Vec<String>,
}

impl Default for SetupManifest {
    fn default() -> Self {
        Self {
            product_name: "Aether".to_string(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            build_date: "2026".to_string(),
            publisher: "Aether Project".to_string(),
            architecture: "Windows x64 (64-bit)".to_string(),
            base_size_mb: 25,
            core_files: vec![
                "aether-windows.exe".to_string(),
                "resources/manage-vmulti.ps1".to_string(),
            ],
            components: vec![
                ComponentManifest {
                    id: "vmulti".to_string(),
                    name: "VMulti Virtual HID Driver".to_string(),
                    description: "Mouse & multi-touch through UAC / Lock Screen (Win 10/11)"
                        .to_string(),
                    size_mb: 2,
                    default_checked: false,
                    available: true,
                    requires_elevation: true,
                    files: vec![],
                },
                ComponentManifest {
                    id: "cli".to_string(),
                    name: "CLI tools in PATH".to_string(),
                    description: "Add aether-host & aether-client to PATH".to_string(),
                    size_mb: 16,
                    default_checked: false,
                    available: false,
                    requires_elevation: false,
                    files: vec![
                        "aether-host.exe".to_string(),
                        "aether-client.exe".to_string(),
                    ],
                },
                ComponentManifest {
                    id: "assoc".to_string(),
                    name: "Protocol handler (aether://)".to_string(),
                    description: "Open pairing and login links in Aether".to_string(),
                    size_mb: 1,
                    default_checked: true,
                    available: true,
                    requires_elevation: false,
                    files: vec![],
                },
                ComponentManifest {
                    id: "shortcut".to_string(),
                    name: "Desktop shortcut".to_string(),
                    description: "Create a shortcut on your Desktop".to_string(),
                    size_mb: 1,
                    default_checked: true,
                    available: true,
                    requires_elevation: false,
                    files: vec![],
                },
            ],
            release_notes: vec![
                "Unified PC-to-PC and Android-to-PC low-latency streaming.".to_string(),
                "Hardened host security with LAN PIN and approval modal.".to_string(),
                "System tray, background hosting, and multi-monitor privacy blanking.".to_string(),
            ],
        }
    }
}

#[derive(Debug, Clone)]
pub struct OverlayInfo {
    pub payload_offset: u64,
    pub payload_len: u64,
    pub sha256: [u8; 32],
}

impl OverlayInfo {
    pub fn sha256_hex(&self) -> String {
        to_hex(&self.sha256)
    }
}

#[derive(Debug, Clone)]
pub struct PackSummary {
    pub output_path: PathBuf,
    pub stub_len: u64,
    pub payload_len: u64,
    pub total_len: u64,
    pub entry_count: u32,
    pub sha256_hex: String,
}

pub fn to_hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut s, "{b:02x}");
    }
    s
}

/// Validates an archive entry path so extraction cannot escape `dest_dir`.
pub fn sanitize_entry_path(raw: &str) -> Result<PathBuf> {
    if raw.is_empty() || raw.contains('\0') {
        bail!("Invalid empty or NUL entry path");
    }
    let normalized = raw.replace('\\', "/");
    if normalized.starts_with('/') {
        bail!("Absolute entry path is forbidden: {raw}");
    }
    let path = Path::new(&normalized);
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::Normal(part) => out.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                bail!("Unsafe entry path in payload: {raw}");
            }
        }
    }
    if out.as_os_str().is_empty() {
        bail!("Entry path resolved to empty: {raw}");
    }
    Ok(out)
}

fn collect_files_recursive(
    base: &Path,
    dir: &Path,
    out: &mut Vec<(String, PathBuf)>,
) -> Result<()> {
    let mut entries: Vec<_> = fs::read_dir(dir)
        .with_context(|| format!("Failed to read directory {}", dir.display()))?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let path = entry.path();
        let meta = entry.metadata()?;
        if meta.is_dir() {
            collect_files_recursive(base, &path, out)?;
        } else if meta.is_file() {
            let rel = path
                .strip_prefix(base)
                .with_context(|| format!("Failed to strip prefix for {}", path.display()))?;
            let rel_str = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy().to_string())
                .collect::<Vec<_>>()
                .join("/");
            let _ = sanitize_entry_path(&rel_str)?;
            out.push((rel_str, path));
        }
    }
    Ok(())
}

/// Packs `stub_path` + gzip(archive of `source_dir` + `manifest`) + 48B trailer into `out_path`.
pub fn pack_installer(
    stub_path: &Path,
    source_dir: &Path,
    manifest: &SetupManifest,
    out_path: &Path,
) -> Result<PackSummary> {
    let mut files = Vec::new();
    collect_files_recursive(source_dir, source_dir, &mut files)?;
    files.retain(|(rel, _)| rel != MANIFEST_ENTRY_NAME);

    let manifest_bytes =
        serde_json::to_vec_pretty(manifest).context("Failed to serialize manifest")?;
    let entry_count = u32::try_from(files.len() + 1).context("Too many entries in payload")?;

    let mut payload_buf = Vec::new();
    {
        let mut gz = GzEncoder::new(&mut payload_buf, Compression::default());
        gz.write_all(&entry_count.to_le_bytes())?;

        // Write manifest.json first so reading metadata is fast.
        write_entry(&mut gz, MANIFEST_ENTRY_NAME, &manifest_bytes)?;
        for (rel, full_path) in &files {
            let data = fs::read(full_path)
                .with_context(|| format!("Failed to read source file {}", full_path.display()))?;
            write_entry(&mut gz, rel, &data)?;
        }
        gz.finish()?;
    }

    let payload_len = u64::try_from(payload_buf.len()).context("Payload length overflow")?;
    let digest = Sha256::digest(&payload_buf);
    let mut sha256 = [0u8; 32];
    sha256.copy_from_slice(&digest);

    if let Some(parent) = out_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }

    let mut stub_file = File::open(stub_path)
        .with_context(|| format!("Failed to open stub executable {}", stub_path.display()))?;
    let stub_len = stub_file.metadata()?.len();

    let mut out_file = File::create(out_path)
        .with_context(|| format!("Failed to create output installer {}", out_path.display()))?;
    std::io::copy(&mut stub_file, &mut out_file)?;
    out_file.write_all(&payload_buf)?;
    out_file.write_all(&payload_len.to_le_bytes())?;
    out_file.write_all(&sha256)?;
    out_file.write_all(OVERLAY_MAGIC)?;
    out_file.flush()?;

    let total_len = stub_len + payload_len + TRAILER_LEN;
    Ok(PackSummary {
        output_path: out_path.to_path_buf(),
        stub_len,
        payload_len,
        total_len,
        entry_count,
        sha256_hex: to_hex(&sha256),
    })
}

fn write_entry<W: Write>(w: &mut W, name: &str, bytes: &[u8]) -> Result<()> {
    let name_bytes = name.as_bytes();
    let name_len = u32::try_from(name_bytes.len()).context("Entry name too long")?;
    let data_len = u64::try_from(bytes.len()).context("Entry data too long")?;
    w.write_all(&name_len.to_le_bytes())?;
    w.write_all(name_bytes)?;
    w.write_all(&data_len.to_le_bytes())?;
    w.write_all(bytes)?;
    Ok(())
}

fn read_u32_le<R: Read>(r: &mut R) -> Result<u32> {
    let mut buf = [0u8; 4];
    r.read_exact(&mut buf)?;
    Ok(u32::from_le_bytes(buf))
}

fn read_u64_le<R: Read>(r: &mut R) -> Result<u64> {
    let mut buf = [0u8; 8];
    r.read_exact(&mut buf)?;
    Ok(u64::from_le_bytes(buf))
}

/// Inspects the last 48 bytes of `exe_path` to check whether a PE overlay payload is attached.
pub fn read_overlay_info(exe_path: &Path) -> Result<Option<OverlayInfo>> {
    let mut f = File::open(exe_path)
        .with_context(|| format!("Failed to open executable {}", exe_path.display()))?;
    let total_len = f.metadata()?.len();
    if total_len < TRAILER_LEN {
        return Ok(None);
    }
    f.seek(SeekFrom::End(-(TRAILER_LEN as i64)))?;
    let mut trailer = [0u8; TRAILER_LEN as usize];
    f.read_exact(&mut trailer)?;

    let magic = &trailer[40..48];
    if magic != OVERLAY_MAGIC {
        return Ok(None);
    }
    let mut len_bytes = [0u8; 8];
    len_bytes.copy_from_slice(&trailer[0..8]);
    let payload_len = u64::from_le_bytes(len_bytes);
    if payload_len == 0 || payload_len + TRAILER_LEN > total_len {
        bail!("Corrupt overlay trailer length");
    }
    let mut sha256 = [0u8; 32];
    sha256.copy_from_slice(&trailer[8..40]);
    let payload_offset = total_len - TRAILER_LEN - payload_len;
    Ok(Some(OverlayInfo {
        payload_offset,
        payload_len,
        sha256,
    }))
}

fn open_verified_payload(exe_path: &Path, info: &OverlayInfo) -> Result<Vec<u8>> {
    let mut f = File::open(exe_path)?;
    f.seek(SeekFrom::Start(info.payload_offset))?;
    let len_usize = usize::try_from(info.payload_len).context("Payload too large for memory")?;
    let mut payload = vec![0u8; len_usize];
    f.read_exact(&mut payload)?;

    let digest = Sha256::digest(&payload);
    if digest.as_slice() != info.sha256 {
        bail!("Payload SHA-256 verification failed");
    }
    Ok(payload)
}

pub fn verify_and_read_manifest(exe_path: &Path) -> Result<(OverlayInfo, SetupManifest)> {
    let info = read_overlay_info(exe_path)?.ok_or_else(|| {
        anyhow::anyhow!("No installer payload attached to {}", exe_path.display())
    })?;
    let payload = open_verified_payload(exe_path, &info)?;
    let mut gz = GzDecoder::new(&payload[..]);
    let count = read_u32_le(&mut gz)?;
    for _ in 0..count {
        let name_len = usize::try_from(read_u32_le(&mut gz)?)?;
        let mut name_buf = vec![0u8; name_len];
        gz.read_exact(&mut name_buf)?;
        let name = String::from_utf8(name_buf).context("Non-UTF8 entry name in payload")?;
        let data_len = read_u64_le(&mut gz)?;
        if name == MANIFEST_ENTRY_NAME {
            let mut data = vec![0u8; usize::try_from(data_len)?];
            gz.read_exact(&mut data)?;
            let manifest: SetupManifest =
                serde_json::from_slice(&data).context("Invalid manifest.json in payload")?;
            return Ok((info, manifest));
        }
        std::io::copy(&mut gz.by_ref().take(data_len), &mut std::io::sink())?;
    }
    bail!("manifest.json not found in payload");
}

/// Extracts matching entries from the verified overlay payload into `dest_dir`.
pub fn extract_payload<F, P>(
    exe_path: &Path,
    dest_dir: &Path,
    mut should_extract: F,
    mut on_progress: P,
) -> Result<Vec<PathBuf>>
where
    F: FnMut(&str) -> bool,
    P: FnMut(usize, usize, &str),
{
    let info = read_overlay_info(exe_path)?
        .ok_or_else(|| anyhow::anyhow!("No installer payload attached"))?;
    let payload = open_verified_payload(exe_path, &info)?;
    fs::create_dir_all(dest_dir)
        .with_context(|| format!("Failed to create destination {}", dest_dir.display()))?;

    let mut gz = GzDecoder::new(&payload[..]);
    let count = read_u32_le(&mut gz)? as usize;
    let mut extracted = Vec::new();

    for idx in 0..count {
        let name_len = usize::try_from(read_u32_le(&mut gz)?)?;
        let mut name_buf = vec![0u8; name_len];
        gz.read_exact(&mut name_buf)?;
        let name = String::from_utf8(name_buf).context("Non-UTF8 entry name in payload")?;
        let rel_path = sanitize_entry_path(&name)?;
        let data_len = read_u64_le(&mut gz)?;

        if name == MANIFEST_ENTRY_NAME || !should_extract(&name) {
            std::io::copy(&mut gz.by_ref().take(data_len), &mut std::io::sink())?;
            continue;
        }

        on_progress(idx + 1, count, &name);
        let out_path = dest_dir.join(&rel_path);
        if let Some(parent) = out_path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut out = File::create(&out_path)
            .with_context(|| format!("Failed to write {}", out_path.display()))?;
        std::io::copy(&mut gz.by_ref().take(data_len), &mut out)?;
        out.flush()?;
        extracted.push(out_path);
    }

    Ok(extracted)
}

/// Copies only the stub executable bytes (without the overlay payload) to `dest_uninstall_exe`.
pub fn write_uninstall_stub(self_exe: &Path, dest_uninstall_exe: &Path) -> Result<()> {
    let stub_len = match read_overlay_info(self_exe)? {
        Some(info) => info.payload_offset,
        None => fs::metadata(self_exe)?.len(),
    };
    if let Some(parent) = dest_uninstall_exe.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut src = File::open(self_exe)?;
    let mut dst = File::create(dest_uninstall_exe)?;
    std::io::copy(
        &mut std::io::Read::by_ref(&mut src).take(stub_len),
        &mut dst,
    )?;
    dst.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("aether_setup_test_{}_{}", name, std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).ok();
        dir
    }

    #[test]
    fn pack_verify_extract_and_strip_stub_roundtrip() {
        let root = temp_dir("roundtrip");
        let stub = root.join("stub.exe");
        let src = root.join("src");
        let packed = root.join("Aether-Setup.exe");
        let dest = root.join("installed");
        let uninstall = dest.join("Uninstall.exe");

        let stub_bytes = b"MZ_FAKE_STUB_HEADER_BYTES_123456";
        fs::create_dir_all(src.join("resources")).ok();
        assert!(fs::write(&stub, stub_bytes).is_ok());
        assert!(fs::write(src.join("aether-windows.exe"), b"BIN_WIN").is_ok());
        assert!(fs::write(src.join("resources/manage-vmulti.ps1"), b"# ps1").is_ok());

        let manifest = SetupManifest::default();
        let summary = pack_installer(&stub, &src, &manifest, &packed);
        assert!(summary.is_ok());
        let summary = summary.unwrap_or_else(|e| unreachable!("{e}"));
        assert_eq!(summary.stub_len, stub_bytes.len() as u64);
        assert_eq!(summary.entry_count, 3);

        let verified = verify_and_read_manifest(&packed);
        assert!(verified.is_ok());
        let (info, read_manifest) = verified.unwrap_or_else(|e| unreachable!("{e}"));
        assert_eq!(info.sha256_hex(), summary.sha256_hex);
        assert_eq!(read_manifest.product_name, "Aether");

        let extracted = extract_payload(&packed, &dest, |_| true, |_, _, _| {});
        assert!(extracted.is_ok());
        assert_eq!(
            fs::read(dest.join("aether-windows.exe")).ok(),
            Some(b"BIN_WIN".to_vec())
        );
        assert_eq!(
            fs::read(dest.join("resources/manage-vmulti.ps1")).ok(),
            Some(b"# ps1".to_vec())
        );

        assert!(write_uninstall_stub(&packed, &uninstall).is_ok());
        assert_eq!(fs::read(&uninstall).ok(), Some(stub_bytes.to_vec()));
        assert!(read_overlay_info(&uninstall).ok().flatten().is_none());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn tampered_payload_fails_sha256() {
        let root = temp_dir("tamper");
        let stub = root.join("stub.exe");
        let src = root.join("src");
        let packed = root.join("Aether-Setup.exe");

        fs::create_dir_all(&src).ok();
        assert!(fs::write(&stub, b"STUB").is_ok());
        assert!(fs::write(src.join("a.bin"), b"HELLO").is_ok());
        assert!(pack_installer(&stub, &src, &SetupManifest::default(), &packed).is_ok());

        let mut bytes = fs::read(&packed).unwrap_or_default();
        bytes[5] ^= 0xFF;
        assert!(fs::write(&packed, &bytes).is_ok());

        assert!(verify_and_read_manifest(&packed).is_err());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn sanitize_rejects_traversal() {
        assert!(sanitize_entry_path("../evil.exe").is_err());
        assert!(sanitize_entry_path("a/../../evil.exe").is_err());
        assert!(sanitize_entry_path("/abs/path.exe").is_err());
        assert!(sanitize_entry_path("resources/manage-vmulti.ps1").is_ok());
    }
}
