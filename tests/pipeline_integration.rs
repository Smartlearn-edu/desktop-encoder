use securevideo_encoder::config::{BitrateProfile, CompressionProfile, EncodingConfig, HardwareAccel};
use securevideo_encoder::process_video_to_package;
use securevideo_encoder::verifier::PackageVerifier;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use tempfile::TempDir;

fn get_sample_video() -> PathBuf {
    let mut p = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    p.pop(); // Go up to parent workspace
    p.push("sample_test_video.mp4");
    assert!(p.exists(), "sample_test_video.mp4 not found at: {}", p.display());
    p
}

#[test]
fn test_single_bitrate_pipeline_and_verification() {
    let input = get_sample_video();
    let temp_out = TempDir::new().expect("Failed to create temp output dir");

    let config = EncodingConfig {
        bitrate_profile: BitrateProfile::Single,
        compression_profile: CompressionProfile::Balanced,
        hardware_accel: HardwareAccel::Software,
        segment_duration: 3,
        custom_ffmpeg_path: None,
    };

    let progress_ticks = Arc::new(AtomicU32::new(0));
    let pt = Arc::clone(&progress_ticks);

    let zip_result = process_video_to_package(
        &input,
        temp_out.path(),
        &config,
        Some("Test Lesson Single"),
        move |progress| {
            pt.fetch_add(1, Ordering::SeqCst);
            assert!(progress >= 0.0 && progress <= 1.0);
        },
    );

    assert!(zip_result.is_ok(), "Encoding failed: {:?}", zip_result.err());
    let zip_path = zip_result.unwrap();
    assert!(zip_path.exists());
    assert!(progress_ticks.load(Ordering::SeqCst) > 0);

    // Verify the generated zip package
    let report = PackageVerifier::verify_package(&zip_path, None)
        .expect("Package verification failed");

    assert_eq!(report.manifest.title, "Test Lesson Single");
    assert_eq!(report.manifest.bitrateprofile, "single");
    assert_eq!(report.manifest.compressionprofile, "balanced");
    assert!(report.manifest.duration > 0);
    assert_eq!(report.manifest.encryptionkey.len(), 32);
    assert_eq!(report.manifest.encryptioniv.len(), 32);
    assert!(report.segment_count > 0);
    assert!(report.playlist_found);
    assert!(report.thumbnail_found);
    assert!(report.decryption_verified);

    println!("Single bitrate test passed: {}", report.details);
}

#[test]
fn test_multi_bitrate_pipeline_and_verification() {
    let input = get_sample_video();
    let temp_out = TempDir::new().expect("Failed to create temp output dir");

    let config = EncodingConfig {
        bitrate_profile: BitrateProfile::Multi,
        compression_profile: CompressionProfile::Balanced,
        hardware_accel: HardwareAccel::Software,
        segment_duration: 3,
        custom_ffmpeg_path: None,
    };

    let zip_result = process_video_to_package(
        &input,
        temp_out.path(),
        &config,
        Some("Test Lesson Multi"),
        |_progress| {},
    );

    assert!(zip_result.is_ok(), "Multi-bitrate encoding failed: {:?}", zip_result.err());
    let zip_path = zip_result.unwrap();
    assert!(zip_path.exists());

    // Verify the generated multi-bitrate zip package
    let report = PackageVerifier::verify_package(&zip_path, None)
        .expect("Multi-bitrate package verification failed");

    assert_eq!(report.manifest.title, "Test Lesson Multi");
    assert_eq!(report.manifest.bitrateprofile, "multi");
    assert!(report.manifest.duration > 0);
    assert_eq!(report.manifest.encryptionkey.len(), 32);
    assert_eq!(report.manifest.encryptioniv.len(), 32);
    assert!(report.segment_count > 0);
    assert!(report.playlist_found);
    assert!(report.thumbnail_found);
    assert!(report.decryption_verified);

    println!("Multi-bitrate test passed: {}", report.details);
}
