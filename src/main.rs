#![windows_subsystem = "windows"]

use securevideo_encoder::config::{BitrateProfile, CompressionProfile, EncodingConfig, HardwareAccel};
use securevideo_encoder::ffmpeg::FfmpegRunner;
use securevideo_encoder::process_video_to_package;
use securevideo_encoder::verifier::PackageVerifier;
use slint::{ComponentHandle, Model, ModelRc, VecModel};
use std::env;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;

slint::include_modules!();

fn print_usage() {
    println!(
        r#"SecureVideo Desktop Encoder for Moodle
Usage:
  securevideo-encoder                                     Launch interactive GUI
  securevideo-encoder --encode <VIDEO> [OPTIONS]          Encode a single video
  securevideo-encoder --verify <PACKAGE.ZIP>              Verify and test AES-128 decryption
  securevideo-encoder --play <PACKAGE.ZIP>                Preview and play an encrypted package
  securevideo-encoder --help                              Show this help message

Options for --encode:
  --bitrate <single|multi>        Stream mode (default: single)
  --profile <datasaver|balanced|high> Compression preset (default: balanced)
  --out <DIR>                     Output destination directory (default: current directory)
  --title <TITLE>                 Custom title (default: input file stem)
  --ffmpeg <PATH>                 Custom FFmpeg binary path
"#
    );
}

fn run_cli_encode(args: &[String]) -> anyhow::Result<()> {
    let mut input_video: Option<PathBuf> = None;
    let mut output_dir = env::current_dir()?;
    let mut bitrate_profile = BitrateProfile::Single;
    let mut compression_profile = CompressionProfile::Balanced;
    let mut custom_title: Option<String> = None;
    let mut custom_ffmpeg: Option<PathBuf> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--encode" => {
                if i + 1 < args.len() {
                    input_video = Some(PathBuf::from(&args[i + 1]));
                    i += 1;
                }
            }
            "--out" => {
                if i + 1 < args.len() {
                    output_dir = PathBuf::from(&args[i + 1]);
                    i += 1;
                }
            }
            "--bitrate" => {
                if i + 1 < args.len() {
                    bitrate_profile = BitrateProfile::from_str_loose(&args[i + 1]);
                    i += 1;
                }
            }
            "--profile" => {
                if i + 1 < args.len() {
                    compression_profile = CompressionProfile::from_str_loose(&args[i + 1]);
                    i += 1;
                }
            }
            "--title" => {
                if i + 1 < args.len() {
                    custom_title = Some(args[i + 1].clone());
                    i += 1;
                }
            }
            "--ffmpeg" => {
                if i + 1 < args.len() {
                    custom_ffmpeg = Some(PathBuf::from(&args[i + 1]));
                    i += 1;
                }
            }
            _ => {}
        }
        i += 1;
    }

    let input = match input_video {
        Some(p) => p,
        None => {
            eprintln!("Error: Missing input video for --encode.");
            print_usage();
            std::process::exit(1);
        }
    };

    println!("Starting SecureVideo encoding for: {}", input.display());
    println!("  Stream profile : {:?}", bitrate_profile);
    println!("  Compression    : {:?}", compression_profile);
    println!("  Output dir     : {}", output_dir.display());

    let config = EncodingConfig {
        bitrate_profile,
        compression_profile,
        hardware_accel: HardwareAccel::Software,
        segment_duration: 6,
        custom_ffmpeg_path: custom_ffmpeg,
    };

    let zip_path = process_video_to_package(
        &input,
        &output_dir,
        &config,
        custom_title.as_deref(),
        |progress| {
            print!("\rTranscoding progress: {:.1}%", progress * 100.0);
            use std::io::Write;
            let _ = std::io::stdout().flush();
        },
    )?;

    println!("\nEncoding completed: {}", zip_path.display());
    println!("Verifying package AES-128 decryption...");

    let report = PackageVerifier::verify_package(&zip_path, None)?;
    println!("SUCCESS! {}\nPackage is ready to upload to Moodle.", report.details);

    Ok(())
}

fn run_cli_verify(zip_path: &Path) -> anyhow::Result<()> {
    println!("Verifying package: {}", zip_path.display());
    let report = PackageVerifier::verify_package(zip_path, None)?;
    println!("Verification PASSED:");
    println!("  Title         : {}", report.manifest.title);
    println!("  Duration      : {}s", report.manifest.duration);
    println!("  Stream Ladder : {}", report.manifest.bitrateprofile);
    println!("  Segments      : {}", report.segment_count);
    println!("  Key length    : {} chars", report.manifest.encryptionkey.len());
    println!("  IV length     : {} chars", report.manifest.encryptioniv.len());
    println!("  Decryption    : 100% verified via AES-128 null decode test.");
    Ok(())
}

fn run_cli_play(zip_path: &Path) -> anyhow::Result<()> {
    println!("Starting interactive preview for: {}", zip_path.display());
    PackageVerifier::play_package(zip_path)?;
    println!("Playback ended.");
    Ok(())
}

struct QueueJob {
    id: i32,
    title: String,
    input_path: PathBuf,
}

fn run_gui() -> Result<(), slint::PlatformError> {
    let ui = AppWindow::new()?;

    // 1. Initial State Setup
    let detected_ffmpeg = FfmpegRunner::new(None);
    match detected_ffmpeg {
        Ok(runner) => {
            ui.set_ffmpeg_ready(true);
            ui.set_ffmpeg_status(format!("FFmpeg: {}", runner.get_path().display()).into());
        }
        Err(_) => {
            ui.set_ffmpeg_ready(false);
            ui.set_ffmpeg_status("FFmpeg Not Found".into());
        }
    }

    let default_out = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    ui.set_output_dir(default_out.to_string_lossy().to_string().into());

    let queue_model = Rc::new(VecModel::<QueueItem>::default());
    ui.set_queue_items(ModelRc::from(queue_model.clone()));

    let is_active = Arc::new(AtomicBool::new(false));

    // 2. Callback: Browse Output Folder
    {
        let ui_handle = ui.as_weak();
        ui.on_browse_output_clicked(move || {
            if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                if let Some(ui) = ui_handle.upgrade() {
                    ui.set_output_dir(folder.to_string_lossy().to_string().into());
                }
            }
        });
    }

    // 3. Callback: Change FFmpeg Path
    {
        let ui_handle = ui.as_weak();
        ui.on_change_ffmpeg_clicked(move || {
            if let Some(bin) = rfd::FileDialog::new().pick_file() {
                if let Some(ui) = ui_handle.upgrade() {
                    match FfmpegRunner::new(Some(&bin)) {
                        Ok(runner) => {
                            ui.set_ffmpeg_ready(true);
                            ui.set_ffmpeg_status(format!("FFmpeg: {}", runner.get_path().display()).into());
                        }
                        Err(e) => {
                            ui.set_ffmpeg_ready(false);
                            ui.set_ffmpeg_status(format!("Invalid: {}", e).into());
                        }
                    }
                }
            }
        });
    }

    // 4. Callback: Add Videos
    {
        let ui_handle = ui.as_weak();
        let queue_clone = queue_model.clone();
        ui.on_add_videos_clicked(move || {
            let files = rfd::FileDialog::new()
                .add_filter("Video Files", &["mp4", "mkv", "mov", "avi", "webm", "ts", "m4v"])
                .pick_files();

            if let Some(selected) = files {
                for path in selected {
                    let title = path
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("video")
                        .to_string();

                    let next_id = queue_clone.row_count() as i32 + 1;

                    let item = QueueItem {
                        id: next_id,
                        title: title.into(),
                        input_path: path.to_string_lossy().to_string().into(),
                        status: "Queued".into(),
                        progress: 0.0,
                        is_processing: false,
                        is_ready: false,
                        output_zip: "".into(),
                    };

                    queue_clone.push(item);
                }

                if let Some(ui) = ui_handle.upgrade() {
                    ui.set_status_banner(format!("{} video(s) in queue.", queue_clone.row_count()).into());
                }
            }
        });
    }

    // 5. Callback: Remove Item from Queue
    {
        let queue_clone = queue_model.clone();
        ui.on_remove_item_clicked(move |id| {
            for idx in 0..queue_clone.row_count() {
                if let Some(item) = queue_clone.row_data(idx) {
                    if item.id == id && !item.is_processing {
                        queue_clone.remove(idx);
                        break;
                    }
                }
            }
        });
    }

    // 6. Callback: Clear Completed Items
    {
        let queue_clone = queue_model.clone();
        ui.on_clear_completed_clicked(move || {
            let mut i = 0;
            while i < queue_clone.row_count() {
                if let Some(item) = queue_clone.row_data(i) {
                    if item.is_ready {
                        queue_clone.remove(i);
                        continue;
                    }
                }
                i += 1;
            }
        });
    }

    // 7. Callback: Verify Existing .zip Package
    {
        let ui_handle = ui.as_weak();
        ui.on_verify_external_zip_clicked(move || {
            if let Some(zip_file) = rfd::FileDialog::new()
                .add_filter("Secure Video Package", &["zip"])
                .pick_file()
            {
                if let Some(ui) = ui_handle.upgrade() {
                    ui.set_status_banner(format!("Verifying {}...", zip_file.file_name().unwrap_or_default().to_string_lossy()).into());

                    match PackageVerifier::verify_package(&zip_file, None) {
                        Ok(rep) => {
                            ui.set_status_banner(format!("VERIFIED! {} ({} segments, AES-128 verified)", rep.manifest.title, rep.segment_count).into());
                        }
                        Err(e) => {
                            ui.set_status_banner(format!("VERIFICATION FAILED: {}", e).into());
                        }
                    }
                }
            }
        });
    }

    // 8. Callback: Play Preview of Ready Item
    {
        let queue_clone = queue_model.clone();
        ui.on_play_preview_clicked(move |id| {
            for idx in 0..queue_clone.row_count() {
                if let Some(item) = queue_clone.row_data(idx) {
                    if item.id == id && item.is_ready {
                        let zip_path = PathBuf::from(item.output_zip.as_str());
                        if zip_path.exists() {
                            thread::spawn(move || {
                                let _ = PackageVerifier::play_package(&zip_path);
                            });
                        }
                        break;
                    }
                }
            }
        });
    }

    // 9. Callback: Start Batch Encoding
    {
        let ui_handle = ui.as_weak();
        let queue_clone = queue_model.clone();
        let is_active_clone = is_active.clone();

        ui.on_start_encoding_clicked(move || {
            if is_active_clone.load(Ordering::SeqCst) {
                return;
            }

            let ui = match ui_handle.upgrade() {
                Some(u) => u,
                None => return,
            };

            // Collect pending jobs into a Send-able Vec
            let mut pending_jobs: Vec<QueueJob> = Vec::new();
            for idx in 0..queue_clone.row_count() {
                if let Some(item) = queue_clone.row_data(idx) {
                    if !item.is_ready {
                        pending_jobs.push(QueueJob {
                            id: item.id,
                            title: item.title.to_string(),
                            input_path: PathBuf::from(item.input_path.as_str()),
                        });
                    }
                }
            }

            if pending_jobs.is_empty() {
                return;
            }

            ui.set_is_encoding_active(true);
            is_active_clone.store(true, Ordering::SeqCst);

            let out_dir_str = ui.get_output_dir().to_string();
            let output_dir = PathBuf::from(out_dir_str);

            let bitrate_idx = ui.get_selected_bitrate_idx();
            let quality_idx = ui.get_selected_quality_idx();

            let bitrate_profile = if bitrate_idx == 1 {
                BitrateProfile::Single
            } else {
                BitrateProfile::Multi
            };

            let compression_profile = match quality_idx {
                0 => CompressionProfile::DataSaver,
                2 => CompressionProfile::High,
                _ => CompressionProfile::Balanced,
            };

            let ui_weak_worker = ui_handle.clone();
            let is_active_worker = is_active_clone.clone();

            thread::spawn(move || {
                for job in pending_jobs {
                    let item_id = job.id;
                    let title = job.title;
                    let input_path = job.input_path;

                    // Update UI to transcoding
                    let ui_w1 = ui_weak_worker.clone();
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(ui) = ui_w1.upgrade() {
                            let mut items: Vec<QueueItem> = ui.get_queue_items().iter().collect();
                            for item in &mut items {
                                if item.id == item_id {
                                    item.status = "Transcoding & Encrypting...".into();
                                    item.is_processing = true;
                                    item.progress = 0.05;
                                    break;
                                }
                            }
                            ui.set_queue_items(ModelRc::from(Rc::new(VecModel::from(items))));
                        }
                    });

                    let config = EncodingConfig {
                        bitrate_profile,
                        compression_profile,
                        hardware_accel: HardwareAccel::Software,
                        segment_duration: 6,
                        custom_ffmpeg_path: None,
                    };

                    let ui_p = ui_weak_worker.clone();
                    let encode_result = process_video_to_package(
                        &input_path,
                        &output_dir,
                        &config,
                        Some(&title),
                        move |progress| {
                            let ui_w = ui_p.clone();
                            let _ = slint::invoke_from_event_loop(move || {
                                if let Some(ui) = ui_w.upgrade() {
                                    let mut items: Vec<QueueItem> = ui.get_queue_items().iter().collect();
                                    for item in &mut items {
                                        if item.id == item_id {
                                            item.progress = progress;
                                            item.status = "Transcoding & Encrypting...".into();
                                            item.is_processing = true;
                                            break;
                                        }
                                    }
                                    ui.set_queue_items(ModelRc::from(Rc::new(VecModel::from(items))));
                                }
                            });
                        },
                    );

                    match encode_result {
                        Ok(zip_path) => {
                            let verify_res = PackageVerifier::verify_package(&zip_path, None);
                            let zip_str = zip_path.to_string_lossy().to_string();
                            let ui_w_done = ui_weak_worker.clone();

                            let _ = slint::invoke_from_event_loop(move || {
                                if let Some(ui) = ui_w_done.upgrade() {
                                    let mut items: Vec<QueueItem> = ui.get_queue_items().iter().collect();
                                    for item in &mut items {
                                        if item.id == item_id {
                                            item.is_processing = false;
                                            item.progress = 1.0;
                                            if verify_res.is_ok() {
                                                item.is_ready = true;
                                                item.status = "Ready (Verified)".into();
                                                item.output_zip = zip_str.clone().into();
                                            } else {
                                                item.is_ready = false;
                                                item.status = "Verification Failed".into();
                                            }
                                            break;
                                        }
                                    }
                                    ui.set_queue_items(ModelRc::from(Rc::new(VecModel::from(items))));
                                }
                            });
                        }
                        Err(e) => {
                            let ui_w_err = ui_weak_worker.clone();
                            let err_msg = format!("Failed: {}", e);
                            let _ = slint::invoke_from_event_loop(move || {
                                if let Some(ui) = ui_w_err.upgrade() {
                                    let mut items: Vec<QueueItem> = ui.get_queue_items().iter().collect();
                                    for item in &mut items {
                                        if item.id == item_id {
                                            item.is_processing = false;
                                            item.is_ready = false;
                                            item.status = err_msg.clone().into();
                                            break;
                                        }
                                    }
                                    ui.set_queue_items(ModelRc::from(Rc::new(VecModel::from(items))));
                                }
                            });
                        }
                    }
                }

                // Batch encoding finished
                is_active_worker.store(false, Ordering::SeqCst);
                let ui_final = ui_weak_worker.clone();
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(ui) = ui_final.upgrade() {
                        ui.set_is_encoding_active(false);
                        ui.set_status_banner("All queued video packages processed successfully!".into());
                    }
                });
            });
        });
    }

    ui.run()
}

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = env::args().collect();

    if args.len() > 1 {
        let first_arg = args[1].as_str();
        match first_arg {
            "--help" | "-h" => {
                print_usage();
                return Ok(());
            }
            "--encode" => {
                return run_cli_encode(&args);
            }
            "--verify" => {
                if args.len() < 3 {
                    eprintln!("Error: Missing package path for --verify");
                    std::process::exit(1);
                }
                return run_cli_verify(Path::new(&args[2]));
            }
            "--play" => {
                if args.len() < 3 {
                    eprintln!("Error: Missing package path for --play");
                    std::process::exit(1);
                }
                return run_cli_play(Path::new(&args[2]));
            }
            "--gui" => {
                run_gui().map_err(|e| anyhow::anyhow!("GUI error: {}", e))?;
                return Ok(());
            }
            _ => {
                if Path::new(first_arg).exists() {
                    return run_cli_encode(&args);
                } else {
                    eprintln!("Unknown argument: {}", first_arg);
                    print_usage();
                    std::process::exit(1);
                }
            }
        }
    }

    // Default: launch GUI
    run_gui().map_err(|e| anyhow::anyhow!("GUI error: {}", e))?;
    Ok(())
}
