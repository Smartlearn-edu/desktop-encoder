pub mod config;
pub mod crypto;
pub mod ffmpeg;
pub mod packager;
pub mod verifier;

use anyhow::{Context, Result};
use config::EncodingConfig;
use crypto::EncryptionCredentials;
use ffmpeg::FfmpegRunner;
use packager::{PackageManifest, Packager};
use std::path::{Path, PathBuf};
use tempfile::TempDir;

/// Clean string into safe filesystem slug
pub fn sanitize_filename(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect();
    if cleaned.trim_matches('_').is_empty() {
        "secure_video".to_string()
    } else {
        cleaned.trim_matches('_').to_string()
    }
}

/// End-to-end pipeline that transcodes, encrypts, and packages a video file.
pub fn process_video_to_package<F>(
    input_video: &Path,
    output_dir: &Path,
    config: &EncodingConfig,
    title: Option<&str>,
    on_progress: F,
) -> Result<PathBuf>
where
    F: Fn(f32) + Send + Sync + 'static,
{
    let ffmpeg = FfmpegRunner::new(config.custom_ffmpeg_path.as_deref())
        .context("Failed to initialize FFmpeg runner")?;

    let duration = ffmpeg
        .probe_duration(input_video)
        .context("Failed to probe video duration")?;

    let base_title = title.unwrap_or_else(|| {
        input_video
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("video")
    });

    let slug = sanitize_filename(base_title);
    let output_zip_name = format!("{}.svideo.zip", slug);
    let output_zip_path = output_dir.join(output_zip_name);

    // Isolated temp folder for FFmpeg transcoding assets
    let temp_workspace = TempDir::new().context("Failed to create temporary workspace")?;
    let work_dir = temp_workspace.path();

    // 1. Generate 16-byte random key and IV
    let creds = EncryptionCredentials::generate();
    let (key_file, keyinfo_file) = creds.prepare_ffmpeg_keyinfo(work_dir)?;

    // 2. Run transcoding
    ffmpeg.transcode(input_video, work_dir, &keyinfo_file, config, duration, on_progress)?;

    // 3. Generate thumbnail poster image
    ffmpeg.generate_thumbnail(input_video, work_dir, duration)?;

    // 4. Strict Security: Delete raw key and keyinfo files before packaging
    let _ = std::fs::remove_file(&key_file);
    let _ = std::fs::remove_file(&keyinfo_file);

    // 5. Gather HLS stats & create manifest
    let (filesize, segment_count) = Packager::calculate_hls_stats(work_dir)?;
    let manifest = PackageManifest::new(
        base_title.to_string(),
        duration,
        filesize,
        segment_count,
        config,
        &creds,
    );

    // 6. Create final .zip package
    Packager::create_package(work_dir, &output_zip_path, &manifest)?;

    Ok(output_zip_path)
}
