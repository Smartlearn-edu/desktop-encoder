# SecureVideo Desktop Encoder for Moodle

A fast, lightweight, standalone desktop application built with **Rust** and **Slint**. It enables Moodle administrators, instructors, and content creators on shared hosting to transcode, segment, and AES-128 encrypt video content locally on their computers, outputting self-contained `.zip` packages ready for direct import into Moodle's `local_securevideolibrary`.

---

## Key Features

1. **Bypasses Shared Hosting Limitations:**
   * No `ffmpeg` binary or `exec()` server execution needed on your web host.
   * Eliminates hosting CPU throttling, timeouts, and memory exhaustion.
   * Utilizes the local computer's fast multi-core CPU and GPU acceleration.
2. **Cryptographically Secure AES-128 Encryption:**
   * Generates a 16-byte random key and 16-byte random IV (`OsRng`) per video.
   * Encrypts all HLS `.ts` video segments with AES-128 encryption.
   * **Zero Key Leakage:** Raw encryption key files (`enc.key`, `keyinfo.txt`) are excluded from the output package. Only `manifest.json` holds the key/IV so Moodle can store it securely in the database and immediately delete `manifest.json`.
3. **Moodle Profile Compatibility:**
   * **Single Stream:** Data Saver (480p), Balanced (720p), High Quality (1080p).
   * **Adaptive Multi-Bitrate (ABR):** Generates an educational 3-tier ladder (360p, 480p, 720p) for seamless playback on slow or fluctuating mobile networks.
4. **Built-in Decryption & Verification Engine:**
   * Automated verification test via FFmpeg null sink to confirm every segment decrypts with 0 errors.
   * Interactive preview player (`ffplay`) to visually check playback before uploading to Moodle.
5. **Dual Mode:**
   * **Interactive Native GUI** built with Slint (supports single files and batch queues).
   * **Headless CLI** for script automation and CI/CD pipelines.

---

## Installation & Requirements

* **FFmpeg:** Must be installed on your computer (`ffmpeg` and `ffplay` on PATH, or selected via the app).
* **Linux / Windows:** Standalone native executable.

### Building from Source
```bash
git clone https://github.com/<your-username>/desktop-encoder.git
cd desktop-encoder

# Debug build
cargo build

# Optimized release binary
cargo build --release
```

---

## Usage

### 1. Interactive Desktop GUI (Default)
Run with no arguments to launch the Slint GUI:
```bash
./target/release/securevideo-encoder
```
* Click **+ Add Videos...** to queue one or more videos (`.mp4`, `.mkv`, `.mov`, `.ts`, etc.).
* Select output destination folder and stream profile (Multi-bitrate ABR or Single).
* Click **Start Encoding Queue**.
* Once ready, click **Play Preview** to verify encrypted playback in `ffplay`.

### 2. Command Line Interface (CLI)

#### Encode a video:
```bash
./target/release/securevideo-encoder --encode /path/to/video.mp4 --out ./dist --bitrate multi --profile balanced --title "Lecture 1"
```

#### Verify a package:
```bash
./target/release/securevideo-encoder --verify ./dist/Lecture_1.svideo.zip
```

#### Play and preview an encrypted package:
```bash
./target/release/securevideo-encoder --play ./dist/Lecture_1.svideo.zip
```

---

## Package Specification

The output `.zip` archive contains:
* `manifest.json` — metadata and encryption credentials
* `playlist.m3u8` — master HLS playlist
* `variant_*.m3u8` — quality level playlists (for multi-bitrate)
* `seg_*.ts` — AES-128 encrypted MPEG-TS video chunks
* `thumbnail.jpg` — auto-generated poster image

### `manifest.json` Schema:
```json
{
  "format": "local_securevideolibrary_package",
  "version": 1,
  "title": "Lecture 1",
  "duration": 645,
  "filesize": 18452910,
  "bitrateprofile": "multi",
  "compressionprofile": "balanced",
  "encryptionkey": "4a8f9c2e1b0d3f5a6c7e8d9f0a1b2c3d",
  "encryptioniv": "9e8d7c6b5a4f3e2d1c0b9a8f7e6d5c4b",
  "segmentcount": 107,
  "createdat": 1762525200
}
```

---

## Running Automated Tests
```bash
cargo test -- --nocapture
```
Executes the full pipeline integration test using `sample_test_video.mp4`, testing single-bitrate, multi-bitrate ladder, manifest generation, ZIP packaging, and full stream decryption.
