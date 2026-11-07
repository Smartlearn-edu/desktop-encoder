use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum BitrateProfile {
    #[default]
    Single,
    Multi,
}

impl BitrateProfile {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Single => "single",
            Self::Multi => "multi",
        }
    }

    pub fn from_str_loose(s: &str) -> Self {
        match s.to_lowercase().as_str() {
            "multi" | "abr" | "adaptive" => Self::Multi,
            _ => Self::Single,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum CompressionProfile {
    #[serde(rename = "datasaver")]
    DataSaver,
    #[default]
    #[serde(rename = "balanced")]
    Balanced,
    #[serde(rename = "high")]
    High,
}

impl CompressionProfile {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::DataSaver => "datasaver",
            Self::Balanced => "balanced",
            Self::High => "high",
        }
    }

    pub fn from_str_loose(s: &str) -> Self {
        match s.to_lowercase().replace(['-', '_', ' '], "").as_str() {
            "datasaver" | "low" | "480p" => Self::DataSaver,
            "high" | "hd" | "1080p" => Self::High,
            _ => Self::Balanced,
        }
    }

    /// Returns: (scale_filter, crf, maxrate, bufsize, audio_bitrate, audio_channels)
    pub fn ffmpeg_parameters(&self) -> (&'static str, u32, &'static str, &'static str, &'static str, u32) {
        match self {
            Self::DataSaver => ("scale='min(iw,854)':-2", 28, "350k", "700k", "48k", 1),
            Self::Balanced => ("scale='min(iw,1280)':-2", 26, "700k", "1400k", "64k", 1),
            Self::High => ("scale='min(iw,1920)':-2", 22, "1800k", "3600k", "128k", 2),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum HardwareAccel {
    #[default]
    Software,
    Nvenc,
    Qsv,
    Vaapi,
}

impl HardwareAccel {
    pub fn encoder_name(&self) -> &'static str {
        match self {
            Self::Software => "libx264",
            Self::Nvenc => "h264_nvenc",
            Self::Qsv => "h264_qsv",
            Self::Vaapi => "h264_vaapi",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EncodingConfig {
    pub bitrate_profile: BitrateProfile,
    pub compression_profile: CompressionProfile,
    pub hardware_accel: HardwareAccel,
    pub segment_duration: u32,
    pub custom_ffmpeg_path: Option<PathBuf>,
}

impl Default for EncodingConfig {
    fn default() -> Self {
        Self {
            bitrate_profile: BitrateProfile::Single,
            compression_profile: CompressionProfile::Balanced,
            hardware_accel: HardwareAccel::Software,
            segment_duration: 6,
            custom_ffmpeg_path: None,
        }
    }
}
