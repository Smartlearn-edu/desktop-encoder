use crate::config::EncodingConfig;
use crate::crypto::EncryptionCredentials;
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use walkdir::WalkDir;
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PackageManifest {
    pub format: String,
    pub version: u32,
    pub title: String,
    pub duration: u64,
    pub filesize: u64,
    pub bitrateprofile: String,
    pub compressionprofile: String,
    pub encryptionkey: String,
    pub encryptioniv: String,
    pub segmentcount: u32,
    pub createdat: u64,
}

impl PackageManifest {
    pub fn new(
        title: String,
        duration: u64,
        filesize: u64,
        segmentcount: u32,
        config: &EncodingConfig,
        creds: &EncryptionCredentials,
    ) -> Self {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();

        Self {
            format: "local_securevideolibrary_package".to_string(),
            version: 1,
            title,
            duration,
            filesize,
            bitrateprofile: config.bitrate_profile.as_str().to_string(),
            compressionprofile: config.compression_profile.as_str().to_string(),
            encryptionkey: creds.hex_key.clone(),
            encryptioniv: creds.hex_iv.clone(),
            segmentcount,
            createdat: now,
        }
    }

    pub fn write_to_dir(&self, dir: &Path) -> Result<PathBuf> {
        let manifest_path = dir.join("manifest.json");
        let json = serde_json::to_string_pretty(self).context("Failed to serialize manifest JSON")?;
        fs::write(&manifest_path, json).context("Failed to write manifest.json")?;
        Ok(manifest_path)
    }

    pub fn read_from_dir(dir: &Path) -> Result<Self> {
        let manifest_path = dir.join("manifest.json");
        let content = fs::read_to_string(&manifest_path)
            .with_context(|| format!("Could not read manifest at: {}", manifest_path.display()))?;
        let manifest: Self = serde_json::from_str(&content).context("Failed to parse manifest.json")?;
        Ok(manifest)
    }
}

pub struct Packager;

impl Packager {
    /// Creates a zip archive from the media directory containing:
    /// - manifest.json
    /// - playlist.m3u8
    /// - variant_*.m3u8 (if present)
    /// - seg_*.ts
    /// - thumbnail.jpg
    ///
    /// Excludes: enc.key, keyinfo.txt
    pub fn create_package(
        source_dir: &Path,
        output_zip_path: &Path,
        manifest: &PackageManifest,
    ) -> Result<PathBuf> {
        // Ensure manifest is written to source directory
        manifest.write_to_dir(source_dir)?;

        if let Some(parent) = output_zip_path.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("Failed to create destination directory: {}", parent.display()))?;
        }

        let zip_file = File::create(output_zip_path)
            .with_context(|| format!("Failed to create output zip file: {}", output_zip_path.display()))?;
        let mut zip = ZipWriter::new(zip_file);
        let options = SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .unix_permissions(0o644);

        let mut buffer = Vec::new();

        for entry in WalkDir::new(source_dir).min_depth(1) {
            let entry = entry.context("Failed to read directory entry")?;
            let path = entry.path();
            let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");

            // STRICT SECURITY EXCLUSIONS: Never bundle the raw key or keyinfo files into the zip
            if file_name == "enc.key" || file_name == "keyinfo.txt" {
                continue;
            }

            // Only include allowed files: manifest.json, .m3u8, .ts, .jpg, .png
            let is_allowed = file_name == "manifest.json"
                || file_name.ends_with(".m3u8")
                || file_name.ends_with(".ts")
                || file_name.ends_with(".jpg")
                || file_name.ends_with(".png");

            if path.is_file() && is_allowed {
                let name = path.strip_prefix(source_dir).unwrap().to_str().unwrap();

                zip.start_file(name, options)
                    .with_context(|| format!("Failed to add file to zip: {}", name))?;

                let mut f = File::open(path)?;
                buffer.clear();
                f.read_to_end(&mut buffer)?;
                zip.write_all(&buffer)?;
            }
        }

        zip.finish().context("Failed to finalize ZIP archive")?;

        if !output_zip_path.exists() {
            bail!("Output ZIP file was not created: {}", output_zip_path.display());
        }

        Ok(output_zip_path.to_path_buf())
    }

    /// Calculate total size and segment count of HLS files in directory
    pub fn calculate_hls_stats(dir: &Path) -> Result<(u64, u32)> {
        let mut total_size: u64 = 0;
        let mut segment_count: u32 = 0;

        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.is_file() {
                let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
                if name != "enc.key" && name != "keyinfo.txt" {
                    total_size += entry.metadata()?.len();
                }
                if name.ends_with(".ts") {
                    segment_count += 1;
                }
            }
        }

        Ok((total_size, segment_count))
    }
}
