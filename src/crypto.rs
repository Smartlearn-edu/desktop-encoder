use anyhow::{Context, Result};
use rand::{rngs::OsRng, RngCore};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct EncryptionCredentials {
    pub raw_key: [u8; 16],
    pub raw_iv: [u8; 16],
    pub hex_key: String,
    pub hex_iv: String,
}

impl EncryptionCredentials {
    /// Generate cryptographically secure random 16-byte AES-128 key and 16-byte IV.
    pub fn generate() -> Self {
        let mut raw_key = [0u8; 16];
        let mut raw_iv = [0u8; 16];
        OsRng.fill_bytes(&mut raw_key);
        OsRng.fill_bytes(&mut raw_iv);

        let hex_key = hex::encode(raw_key);
        let hex_iv = hex::encode(raw_iv);

        Self {
            raw_key,
            raw_iv,
            hex_key,
            hex_iv,
        }
    }

    /// Prepares temporary key and keyinfo files required by FFmpeg HLS encryption.
    /// Returns: (key_file_path, keyinfo_file_path)
    pub fn prepare_ffmpeg_keyinfo(&self, dir: &Path) -> Result<(PathBuf, PathBuf)> {
        let key_file = dir.join("enc.key");
        let keyinfo_file = dir.join("keyinfo.txt");

        // Write raw 16-byte binary key
        fs::write(&key_file, self.raw_key)
            .with_context(|| format!("Failed to write temporary key file: {}", key_file.display()))?;

        // Format for FFmpeg -hls_key_info_file:
        // Line 1: Key URI (placeholder, rewritten dynamically by Moodle serve.php on playback)
        // Line 2: Absolute or relative path to the binary key file
        // Line 3: Hex-encoded IV
        let key_uri = "https://moodle.local/local/securevideolibrary/key.php";
        let keyinfo_content = format!(
            "{}\n{}\n{}\n",
            key_uri,
            key_file.to_str().context("Non-UTF8 path for key file")?,
            self.hex_iv
        );

        fs::write(&keyinfo_file, keyinfo_content)
            .with_context(|| format!("Failed to write keyinfo file: {}", keyinfo_file.display()))?;

        Ok((key_file, keyinfo_file))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_credentials_generation() {
        let creds = EncryptionCredentials::generate();
        assert_eq!(creds.raw_key.len(), 16);
        assert_eq!(creds.raw_iv.len(), 16);
        assert_eq!(creds.hex_key.len(), 32);
        assert_eq!(creds.hex_iv.len(), 32);
        assert_ne!(creds.hex_key, creds.hex_iv);
    }
}
