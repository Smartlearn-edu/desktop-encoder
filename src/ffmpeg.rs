use crate::config::{BitrateProfile, EncodingConfig};
use anyhow::{bail, Context, Result};
use regex::Regex;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;

pub struct FfmpegRunner {
    ffmpeg_path: PathBuf,
}

impl FfmpegRunner {
    /// Discover or validate the FFmpeg executable.
    pub fn new(custom_path: Option<&Path>) -> Result<Self> {
        let path = if let Some(p) = custom_path {
            if !p.exists() {
                bail!("Specified FFmpeg binary does not exist: {}", p.display());
            }
            p.to_path_buf()
        } else {
            which::which("ffmpeg").context("FFmpeg not found in system PATH. Please install FFmpeg or set custom path.")?
        };

        // Test running ffmpeg -version
        let output = Command::new(&path)
            .arg("-version")
            .output()
            .with_context(|| format!("Failed to execute FFmpeg at: {}", path.display()))?;

        if !output.status.success() {
            bail!("FFmpeg returned non-zero status when probed at: {}", path.display());
        }

        Ok(Self { ffmpeg_path: path })
    }

    pub fn get_path(&self) -> &Path {
        &self.ffmpeg_path
    }

    /// Probe video duration in seconds using FFmpeg stderr output.
    pub fn probe_duration(&self, input_video: &Path) -> Result<u64> {
        let output = Command::new(&self.ffmpeg_path)
            .arg("-i")
            .arg(input_video)
            .output()
            .with_context(|| format!("Failed to probe video: {}", input_video.display()))?;

        let stderr = String::from_utf8_lossy(&output.stderr);

        // Pattern: Duration: 00:01:23.45
        let re = Regex::new(r"Duration:\s*(\d{2}):(\d{2}):(\d{2})\.(\d+)").unwrap();
        if let Some(caps) = re.captures(&stderr) {
            let hours: u64 = caps[1].parse().unwrap_or(0);
            let mins: u64 = caps[2].parse().unwrap_or(0);
            let secs: u64 = caps[3].parse().unwrap_or(0);
            let total = (hours * 3600) + (mins * 60) + secs;
            return Ok(total);
        }

        bail!("Could not parse video duration from FFmpeg output for: {}", input_video.display());
    }

    /// Generate video thumbnail image at second 2 (or second 0 if duration < 3).
    pub fn generate_thumbnail(&self, input_video: &Path, output_dir: &Path, duration_secs: u64) -> Result<PathBuf> {
        let thumbnail_path = output_dir.join("thumbnail.jpg");
        let seek_time = if duration_secs >= 3 { "00:00:02" } else { "00:00:00" };

        let status = Command::new(&self.ffmpeg_path)
            .arg("-y")
            .arg("-ss")
            .arg(seek_time)
            .arg("-i")
            .arg(input_video)
            .arg("-vframes")
            .arg("1")
            .arg("-q:v")
            .arg("2")
            .arg(&thumbnail_path)
            .status()
            .with_context(|| "Failed to execute FFmpeg thumbnail generation")?;

        if !status.success() || !thumbnail_path.exists() {
            bail!("Failed to generate thumbnail at: {}", thumbnail_path.display());
        }

        Ok(thumbnail_path)
    }

    /// Run HLS AES-128 transcoding pipeline with progress callbacks.
    pub fn transcode<F>(
        &self,
        input_video: &Path,
        output_dir: &Path,
        keyinfo_path: &Path,
        config: &EncodingConfig,
        duration_secs: u64,
        on_progress: F,
    ) -> Result<()>
    where
        F: Fn(f32) + Send + Sync + 'static,
    {
        let progress_arc = Arc::new(on_progress);

        match config.bitrate_profile {
            BitrateProfile::Single => {
                let p = Arc::clone(&progress_arc);
                self.transcode_single(input_video, output_dir, keyinfo_path, config, duration_secs, move |v| p(v))
            }
            BitrateProfile::Multi => {
                let p1 = Arc::clone(&progress_arc);
                let res = self.transcode_multi(input_video, output_dir, keyinfo_path, config, duration_secs, move |v| p1(v));
                if res.is_err() {
                    let p2 = Arc::clone(&progress_arc);
                    self.transcode_single(input_video, output_dir, keyinfo_path, config, duration_secs, move |v| p2(v))
                } else {
                    res
                }
            }
        }
    }

    /// Single-bitrate transcode
    fn transcode_single<F>(
        &self,
        input_video: &Path,
        output_dir: &Path,
        keyinfo_path: &Path,
        config: &EncodingConfig,
        duration_secs: u64,
        on_progress: F,
    ) -> Result<()>
    where
        F: Fn(f32) + Send + 'static,
    {
        let playlist_path = output_dir.join("playlist.m3u8");
        let segment_pattern = output_dir.join("seg_%04d.ts");

        let (scalefilter, crf, maxrate, bufsize, audio_bitrate, audio_channels) =
            config.compression_profile.ffmpeg_parameters();

        let encoder = config.hardware_accel.encoder_name();

        let mut cmd = Command::new(&self.ffmpeg_path);
        cmd.arg("-y")
            .arg("-progress")
            .arg("pipe:1")
            .arg("-nostats")
            .arg("-i")
            .arg(input_video)
            .arg("-vf")
            .arg(scalefilter)
            .arg("-c:v")
            .arg(encoder)
            .arg("-preset")
            .arg("fast")
            .arg("-crf")
            .arg(crf.to_string())
            .arg("-maxrate")
            .arg(maxrate)
            .arg("-bufsize")
            .arg(bufsize)
            .arg("-c:a")
            .arg("aac")
            .arg("-b:a")
            .arg(audio_bitrate)
            .arg("-ac")
            .arg(audio_channels.to_string())
            .arg("-hls_time")
            .arg(config.segment_duration.to_string())
            .arg("-hls_playlist_type")
            .arg("vod")
            .arg("-hls_key_info_file")
            .arg(keyinfo_path)
            .arg("-hls_segment_filename")
            .arg(segment_pattern.to_str().unwrap())
            .arg(&playlist_path)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        self.run_with_progress(cmd, duration_secs, on_progress)?;

        if !playlist_path.exists() {
            bail!("Playlist file not found after transcoding: {}", playlist_path.display());
        }

        Ok(())
    }

    /// Multi-bitrate ABR ladder transcode
    fn transcode_multi<F>(
        &self,
        input_video: &Path,
        output_dir: &Path,
        keyinfo_path: &Path,
        config: &EncodingConfig,
        duration_secs: u64,
        on_progress: F,
    ) -> Result<()>
    where
        F: Fn(f32) + Send + 'static,
    {
        let playlist_path = output_dir.join("playlist.m3u8");
        let segment_pattern = output_dir.join("seg_%v_%04d.ts");
        let variant_pattern = output_dir.join("variant_%v.m3u8");

        let encoder = config.hardware_accel.encoder_name();

        let filter_complex = "[v:0]split=3[v1][v2][v3];[v1]scale=w=-2:h=360[v1out];[v2]scale=w=-2:h=480[v2out];[v3]scale=w=-2:h=720[v3out]";

        let mut cmd = Command::new(&self.ffmpeg_path);
        cmd.arg("-y")
            .arg("-progress")
            .arg("pipe:1")
            .arg("-nostats")
            .arg("-i")
            .arg(input_video)
            .arg("-filter_complex")
            .arg(filter_complex)
            .arg("-map")
            .arg("[v1out]")
            .arg("-c:v:0")
            .arg(encoder)
            .arg("-preset")
            .arg("fast")
            .arg("-b:v:0")
            .arg("240k")
            .arg("-maxrate:v:0")
            .arg("260k")
            .arg("-bufsize:v:0")
            .arg("400k")
            .arg("-map")
            .arg("[v2out]")
            .arg("-c:v:1")
            .arg(encoder)
            .arg("-preset")
            .arg("fast")
            .arg("-b:v:1")
            .arg("450k")
            .arg("-maxrate:v:1")
            .arg("480k")
            .arg("-bufsize:v:1")
            .arg("700k")
            .arg("-map")
            .arg("[v3out]")
            .arg("-c:v:2")
            .arg(encoder)
            .arg("-preset")
            .arg("fast")
            .arg("-b:v:2")
            .arg("900k")
            .arg("-maxrate:v:2")
            .arg("960k")
            .arg("-bufsize:v:2")
            .arg("1400k")
            .arg("-map")
            .arg("a:0")
            .arg("-c:a:0")
            .arg("aac")
            .arg("-b:a:0")
            .arg("48k")
            .arg("-ac")
            .arg("1")
            .arg("-map")
            .arg("a:0")
            .arg("-c:a:1")
            .arg("aac")
            .arg("-b:a:1")
            .arg("64k")
            .arg("-ac")
            .arg("1")
            .arg("-map")
            .arg("a:0")
            .arg("-c:a:2")
            .arg("aac")
            .arg("-b:a:2")
            .arg("64k")
            .arg("-ac")
            .arg("1")
            .arg("-f")
            .arg("hls")
            .arg("-hls_time")
            .arg(config.segment_duration.to_string())
            .arg("-hls_playlist_type")
            .arg("vod")
            .arg("-hls_key_info_file")
            .arg(keyinfo_path)
            .arg("-hls_segment_filename")
            .arg(segment_pattern.to_str().unwrap())
            .arg("-master_pl_name")
            .arg("playlist.m3u8")
            .arg("-var_stream_map")
            .arg("v:0,a:0 v:1,a:1 v:2,a:2")
            .arg(variant_pattern.to_str().unwrap())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        self.run_with_progress(cmd, duration_secs, on_progress)?;

        if !playlist_path.exists() {
            bail!("Master playlist file not found after multi-bitrate transcode: {}", playlist_path.display());
        }

        Ok(())
    }

    /// Internal runner that reads FFmpeg progress pipe and drives the on_progress callback.
    fn run_with_progress<F>(&self, mut cmd: Command, duration_secs: u64, on_progress: F) -> Result<()>
    where
        F: Fn(f32) + Send + 'static,
    {
        let mut child = cmd.spawn().context("Failed to spawn FFmpeg process")?;

        let stdout = child.stdout.take().context("Failed to capture FFmpeg stdout")?;
        let reader = BufReader::new(stdout);

        for line in reader.lines() {
            if let Ok(l) = line {
                if let Some(time_str) = l.strip_prefix("out_time_us=") {
                    if let Ok(us) = time_str.trim().parse::<u64>() {
                        let current_secs = us as f32 / 1_000_000.0;
                        if duration_secs > 0 {
                            let ratio = (current_secs / duration_secs as f32).clamp(0.0, 1.0);
                            on_progress(ratio);
                        }
                    }
                } else if l.trim() == "progress=end" {
                    on_progress(1.0);
                }
            }
        }

        let status = child.wait().context("FFmpeg process wait error")?;
        if !status.success() {
            bail!("FFmpeg process failed with exit status: {}", status);
        }

        on_progress(1.0);
        Ok(())
    }
}
