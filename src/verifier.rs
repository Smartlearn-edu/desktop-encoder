use crate::packager::PackageManifest;
use anyhow::{bail, Context, Result};
use regex::Regex;
use std::fs::{self, File};
use std::path::Path;
use std::process::Command;
use tempfile::TempDir;
use zip::ZipArchive;

#[derive(Debug)]
pub struct VerificationReport {
    pub manifest: PackageManifest,
    pub segment_count: u32,
    pub playlist_found: bool,
    pub thumbnail_found: bool,
    pub decryption_verified: bool,
    pub details: String,
}

pub struct PackageVerifier;

impl PackageVerifier {
    /// Inspects and completely verifies a .zip package, including full AES-128 stream decryption.
    pub fn verify_package(zip_path: &Path, ffmpeg_path: Option<&Path>) -> Result<VerificationReport> {
        if !zip_path.exists() {
            bail!("Package file does not exist: {}", zip_path.display());
        }

        let temp_dir = TempDir::new().context("Failed to create temporary verification directory")?;
        let extract_path = temp_dir.path();

        // 1. Unzip archive
        let zip_file = File::open(zip_path).context("Could not open zip archive")?;
        let mut archive = ZipArchive::new(zip_file).context("Invalid zip archive format")?;

        let mut playlist_found = false;
        let mut thumbnail_found = false;
        let mut segment_count = 0;

        for i in 0..archive.len() {
            let mut file = archive.by_index(i)?;
            let enclosed_name = match file.enclosed_name() {
                Some(path) => path.to_owned(),
                None => continue,
            };

            let name_str = enclosed_name.to_str().unwrap_or("");
            if name_str == "enc.key" || name_str == "keyinfo.txt" {
                bail!("SECURITY VIOLATION: Raw key file was found bundled in the ZIP package!");
            }

            if name_str == "playlist.m3u8" {
                playlist_found = true;
            } else if name_str == "thumbnail.jpg" {
                thumbnail_found = true;
            } else if name_str.ends_with(".ts") {
                segment_count += 1;
            }

            let outpath = extract_path.join(enclosed_name);
            if file.is_dir() {
                fs::create_dir_all(&outpath)?;
            } else {
                if let Some(p) = outpath.parent() {
                    if !p.exists() {
                        fs::create_dir_all(p)?;
                    }
                }
                let mut outfile = File::create(&outpath)?;
                std::io::copy(&mut file, &mut outfile)?;
            }
        }

        if !playlist_found {
            bail!("Verification failed: playlist.m3u8 missing from package");
        }
        if segment_count == 0 {
            bail!("Verification failed: No .ts video segments found in package");
        }
        if !thumbnail_found {
            bail!("Verification failed: thumbnail.jpg missing from package");
        }

        // 2. Parse and validate manifest.json
        let manifest = PackageManifest::read_from_dir(extract_path)?;
        if manifest.encryptionkey.len() != 32 {
            bail!("Invalid encryption key length in manifest (must be 32 hex chars)");
        }
        if manifest.encryptioniv.len() != 32 {
            bail!("Invalid encryption IV length in manifest (must be 32 hex chars)");
        }
        if manifest.duration == 0 {
            bail!("Video duration in manifest cannot be zero");
        }

        // 3. Test AES-128 Decryption using FFmpeg
        let ffmpeg = if let Some(p) = ffmpeg_path {
            p.to_path_buf()
        } else {
            which::which("ffmpeg").context("FFmpeg required for decryption verification")?
        };

        // Write verify.key with raw 16 bytes
        let raw_key = hex::decode(&manifest.encryptionkey)
            .context("Failed to decode hex key from manifest")?;
        let verify_key_path = extract_path.join("verify.key");
        fs::write(&verify_key_path, &raw_key)?;

        // Rewrite #EXT-X-KEY in playlist.m3u8 and any variant_*.m3u8 to point to verify.key
        let re_key = Regex::new(r#"#EXT-X-KEY:METHOD=AES-128,URI="[^"]+",IV=(0x[a-fA-F0-9]+)"#).unwrap();

        for entry in fs::read_dir(extract_path)? {
            let entry = entry?;
            let path = entry.path();
            if let Some(ext) = path.extension() {
                if ext == "m3u8" {
                    let content = fs::read_to_string(&path)?;
                    let rewritten = re_key.replace_all(&content, "#EXT-X-KEY:METHOD=AES-128,URI=\"verify.key\",IV=$1");
                    fs::write(&path, rewritten.as_ref())?;
                }
            }
        }

        // Run FFmpeg null sink decode to verify every encrypted segment
        let playlist_extract = extract_path.join("playlist.m3u8");
        let decode_test = Command::new(&ffmpeg)
            .arg("-v")
            .arg("error")
            .arg("-allowed_extensions")
            .arg("ALL")
            .arg("-i")
            .arg(&playlist_extract)
            .arg("-f")
            .arg("null")
            .arg("-")
            .output()
            .with_context(|| "Failed to execute FFmpeg for decryption test")?;

        let stderr = String::from_utf8_lossy(&decode_test.stderr);
        if !decode_test.status.success() || stderr.contains("Error when loading first segment") || stderr.contains("bad decrypt") {
            bail!("Stream decryption test failed. FFmpeg output:\n{}", stderr);
        }

        let details = format!(
            "Package '{}' successfully verified! Decrypted {} segments with AES-128 key.",
            manifest.title, segment_count
        );

        Ok(VerificationReport {
            manifest,
            segment_count,
            playlist_found,
            thumbnail_found,
            decryption_verified: true,
            details,
        })
    }

    /// Spawns ffplay to interactively preview and listen to the verified package.
    /// Blocks until ffplay is closed so the temporary decrypted environment stays alive during playback.
    pub fn play_package(zip_path: &Path) -> Result<()> {
        let temp_dir = TempDir::new().context("Failed to create temporary preview directory")?;
        let extract_path = temp_dir.path();

        let zip_file = File::open(zip_path)?;
        let mut archive = ZipArchive::new(zip_file)?;
        archive.extract(extract_path)?;

        let manifest = PackageManifest::read_from_dir(extract_path)?;
        let raw_key = hex::decode(&manifest.encryptionkey)?;
        let verify_key_path = extract_path.join("verify.key");
        fs::write(&verify_key_path, &raw_key)?;

        let re_key = Regex::new(r#"#EXT-X-KEY:METHOD=AES-128,URI="[^"]+",IV=(0x[a-fA-F0-9]+)"#).unwrap();
        for entry in fs::read_dir(extract_path)? {
            let entry = entry?;
            let path = entry.path();
            if let Some(ext) = path.extension() {
                if ext == "m3u8" {
                    let content = fs::read_to_string(&path)?;
                    let rewritten = re_key.replace_all(&content, "#EXT-X-KEY:METHOD=AES-128,URI=\"verify.key\",IV=$1");
                    fs::write(&path, rewritten.as_ref())?;
                }
            }
        }

        let ffplay = which::which("ffplay").context("ffplay not found on system PATH")?;
        let playlist_extract = extract_path.join("playlist.m3u8");

        let _status = Command::new(ffplay)
            .arg("-allowed_extensions")
            .arg("ALL")
            .arg("-autoexit")
            .arg(&playlist_extract)
            .status()
            .context("Failed to launch ffplay")?;

        Ok(())
    }
}
