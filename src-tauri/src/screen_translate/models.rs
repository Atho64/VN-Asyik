//! meikiocr ONNX model metadata, checksum verification, and one-time download.
//!
//! Models are never bundled with the installer or APK. They live under the
//! app data directory and are fetched only after the user enables Screen
//! Translate and saves a provider key.

use std::path::{Path, PathBuf};
use std::time::Duration;

use sha2::{Digest, Sha256};

use crate::commands::CommandError;

/// One pinned ONNX model artifact.
#[derive(Debug, Clone, Copy)]
pub struct ModelSpec {
    pub file_name: &'static str,
    pub url: &'static str,
    pub sha256: &'static str,
    pub size: u64,
}

/// meikiocr detection model, pinned to the Hugging Face repository commit and
/// the file's SHA-256 digest.
pub const DETECTOR: ModelSpec = ModelSpec {
    file_name: "meiki.text.detect.v0.1.960x544.onnx",
    url: "https://huggingface.co/rtr46/meiki.text.detect.v0/resolve/a9cffa4f60cbf72ddb87edf19c6f98a01cd042e6/meiki.text.detect.v0.1.960x544.onnx",
    sha256: "40b6a016667745cae7d3055929ae3b8b1e7716aac795f5904cd3c2c7c3b8404b",
    size: 14_503_825,
};

/// meikiocr horizontal text recognition model.
pub const RECOGNIZER: ModelSpec = ModelSpec {
    file_name: "meiki.text.rec.v0.960x32.onnx",
    url: "https://huggingface.co/rtr46/meiki.txt.recognition.v0/resolve/a28cf5874dc2438ebb1c86336be26bcec51e3375/meiki.text.rec.v0.960x32.onnx",
    sha256: "3e96bc772fbee9717e536a6353032bb944c3382dd2f6960ef4890decda43b000",
    size: 18_593_254,
};

/// meikiocr vertical text recognition model.
pub const VERTICAL_RECOGNIZER: ModelSpec = ModelSpec {
    file_name: "meiki.text.rec.v0.vertical.32x480.onnx",
    url: "https://huggingface.co/rtr46/meiki.txt.recognition.v0/resolve/a28cf5874dc2438ebb1c86336be26bcec51e3375/meiki.text.rec.v0.vertical.32x480.onnx",
    sha256: "2c2a83a23bc3b7e6c63962175f507ecc6c5e85cc174f17bdec37d9bbd0bf895a",
    size: 12_872_961,
};

/// Every artifact downloaded before OCR runs.
pub const ALL_MODELS: [ModelSpec; 3] = [DETECTOR, RECOGNIZER, VERTICAL_RECOGNIZER];

/// Total bytes of all model artifacts.
pub const TOTAL_MODEL_BYTES: u64 = DETECTOR.size + RECOGNIZER.size + VERTICAL_RECOGNIZER.size;

/// Official Microsoft ONNX Runtime 1.22.0 CPU wheel for Windows x64, downloaded
/// on demand so the installer stays lean without bundling DirectML.dll.
#[cfg(target_os = "windows")]
pub const WINDOWS_RUNTIME_ARCHIVE: ModelSpec = ModelSpec {
    file_name: "onnxruntime-1.22.0-cp312-cp312-win_amd64.whl",
    url: "https://files.pythonhosted.org/packages/36/b4/3f1c71ce1d3d21078a6a74c5483bfa2b07e41a8d2b8fb1e9993e6a26d8d3/onnxruntime-1.22.0-cp312-cp312-win_amd64.whl",
    sha256: "c0d534a43d1264d1273c2d4f00a5a588fa98d21117a3345b7104fa0bbcaadb9a",
    size: 12_692_233,
};

/// Extracted `onnxruntime.dll` entry inside [`WINDOWS_RUNTIME_ARCHIVE`].
#[cfg(target_os = "windows")]
pub const WINDOWS_RUNTIME_ZIP_ENTRY: &str = "onnxruntime/capi/onnxruntime.dll";

/// Pinned extracted Windows ONNX Runtime DLL verified before dynamic loading.
#[cfg(target_os = "windows")]
pub const WINDOWS_RUNTIME_DLL: ModelSpec = ModelSpec {
    file_name: "onnxruntime.dll",
    url: WINDOWS_RUNTIME_ARCHIVE.url,
    sha256: "013017fa3ce78faf9d7144b35fe5369668eacd39420f228dcdb1aae6195f47d0",
    size: 14_855_240,
};

/// Additional bytes required for the on-demand ONNX Runtime library on this platform.
#[cfg(target_os = "windows")]
pub const RUNTIME_BYTES: u64 = WINDOWS_RUNTIME_DLL.size;
/// Additional bytes required for the on-demand ONNX Runtime library on this platform.
#[cfg(not(target_os = "windows"))]
pub const RUNTIME_BYTES: u64 = 0;

/// Total bytes of all OCR model and runtime artifacts required on this platform.
pub const TOTAL_REQUIRED_BYTES: u64 = TOTAL_MODEL_BYTES + RUNTIME_BYTES;

const USER_AGENT: &str = concat!(
    "VN-Tracker/",
    env!("CARGO_PKG_VERSION"),
    " (Screen Translate local OCR model downloader)"
);

/// Directory under the app data dir that holds the downloaded models.
#[must_use]
pub fn models_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("screen-translate").join("models")
}

/// Directory under the app data dir that holds the on-demand ONNX Runtime DLL.
#[must_use]
pub fn runtime_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("screen-translate").join("runtime")
}

#[derive(Debug, Clone)]
pub struct ModelPaths {
    pub detector: PathBuf,
    pub recognizer: PathBuf,
    pub vertical_recognizer: PathBuf,
    pub runtime_dll: Option<PathBuf>,
}

impl ModelPaths {
    #[must_use]
    pub fn from_dir(dir: &Path) -> Self {
        #[cfg(target_os = "windows")]
        let runtime_dll = Some(
            dir.parent()
                .unwrap_or(dir)
                .join("runtime")
                .join(WINDOWS_RUNTIME_DLL.file_name),
        );
        #[cfg(not(target_os = "windows"))]
        let runtime_dll = None;
        Self {
            detector: dir.join(DETECTOR.file_name),
            recognizer: dir.join(RECOGNIZER.file_name),
            vertical_recognizer: dir.join(VERTICAL_RECOGNIZER.file_name),
            runtime_dll,
        }
    }

    /// Last known present bytes; used only for status display, never to claim
    /// a model is verified.
    #[must_use]
    pub fn present_bytes(&self) -> u64 {
        let model_bytes: u64 = [
            (&self.detector, DETECTOR.size),
            (&self.recognizer, RECOGNIZER.size),
            (&self.vertical_recognizer, VERTICAL_RECOGNIZER.size),
        ]
        .into_iter()
        .filter(|(path, size)| {
            std::fs::metadata(path).is_ok_and(|metadata| metadata.len() == *size)
        })
        .map(|(_, size)| size)
        .sum();
        #[cfg(target_os = "windows")]
        let runtime_bytes = self
            .runtime_dll
            .as_ref()
            .filter(|path| {
                std::fs::metadata(path).is_ok_and(|metadata| metadata.len() == RUNTIME_BYTES)
            })
            .map_or(0, |_| RUNTIME_BYTES);
        #[cfg(not(target_os = "windows"))]
        let runtime_bytes = 0;
        model_bytes + runtime_bytes
    }

    /// True when every file exists at its expected byte size. The checksum is
    /// verified when the files are prepared for loading.
    #[must_use]
    pub fn all_sized(&self) -> bool {
        self.present_bytes() == TOTAL_REQUIRED_BYTES
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ModelError {
    #[error("the model download failed: {0}")]
    Download(String),
    #[error("the downloaded model failed checksum verification: {0}")]
    Checksum(String),
    #[error("the model files could not be written: {0}")]
    Io(String),
}

impl From<ModelError> for CommandError {
    fn from(err: ModelError) -> Self {
        let code = match err {
            ModelError::Checksum(_) => "screen_translate_model_corrupt",
            ModelError::Download(_) | ModelError::Io(_) => "screen_translate_model_download_failed",
        };
        Self::new(code, err.to_string())
    }
}

/// Verify a file against a spec's size and SHA-256 digest.
pub async fn verify_file(path: &Path, spec: &ModelSpec) -> bool {
    let Ok(metadata) = tokio::fs::metadata(path).await else {
        return false;
    };
    if metadata.len() != spec.size {
        return false;
    }
    let Ok(bytes) = tokio::fs::read(path).await else {
        return false;
    };
    verify_bytes(&bytes, spec)
}

pub(super) fn verify_bytes(bytes: &[u8], spec: &ModelSpec) -> bool {
    bytes.len() as u64 == spec.size && hex_digest(bytes).eq_ignore_ascii_case(spec.sha256)
}

fn hex_digest(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(digest.len() * 2);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(out, "{byte:02x}");
    }
    out
}

/// Build the HTTP client used for model downloads.
///
/// Uses the shared reqwest builder so Android keeps the bundled root
/// certificates instead of panicking in rustls-platform-verifier.
///
/// # Errors
/// Returns a download error when the client cannot be constructed.
pub fn http_client() -> Result<reqwest::Client, ModelError> {
    crate::vndb::http_client_builder()
        .user_agent(USER_AGENT)
        .timeout(Duration::from_mins(3))
        .connect_timeout(Duration::from_secs(15))
        .build()
        .map_err(|err| ModelError::Download(err.to_string()))
}

/// Ensure all pinned models exist and match their checksums, downloading any
/// missing or damaged files. Safe to call repeatedly.
///
/// # Errors
/// Returns [`ModelError`] when a download, checksum, or write fails.
pub async fn ensure_models(data_dir: &Path) -> Result<ModelPaths, ModelError> {
    let dir = models_dir(data_dir);
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|err| ModelError::Io(err.to_string()))?;
    let paths = ModelPaths::from_dir(&dir);
    let client = http_client()?;
    for (spec, path) in [
        (DETECTOR, &paths.detector),
        (RECOGNIZER, &paths.recognizer),
        (VERTICAL_RECOGNIZER, &paths.vertical_recognizer),
    ] {
        if verify_file(path, &spec).await {
            continue;
        }
        download_one(&client, &dir, path, &spec).await?;
    }
    #[cfg(target_os = "windows")]
    if let Some(runtime_path) = &paths.runtime_dll {
        ensure_windows_runtime(&client, &runtime_dir(data_dir), runtime_path).await?;
    }
    Ok(paths)
}

#[cfg(target_os = "windows")]
async fn ensure_windows_runtime(
    client: &reqwest::Client,
    dir: &Path,
    target: &Path,
) -> Result<(), ModelError> {
    if verify_file(target, &WINDOWS_RUNTIME_DLL).await {
        return Ok(());
    }
    tokio::fs::create_dir_all(dir)
        .await
        .map_err(|err| ModelError::Io(err.to_string()))?;
    let response = client
        .get(WINDOWS_RUNTIME_ARCHIVE.url)
        .send()
        .await
        .map_err(|err| ModelError::Download(err.to_string()))?;
    if !response.status().is_success() {
        return Err(ModelError::Download(format!(
            "{} returned HTTP {}",
            WINDOWS_RUNTIME_ARCHIVE.file_name,
            response.status()
        )));
    }
    let archive_bytes = response
        .bytes()
        .await
        .map_err(|err| ModelError::Download(err.to_string()))?;
    if !verify_bytes(&archive_bytes, &WINDOWS_RUNTIME_ARCHIVE) {
        return Err(ModelError::Checksum(
            WINDOWS_RUNTIME_ARCHIVE.file_name.to_owned(),
        ));
    }
    let dll_bytes = extract_zip_entry(&archive_bytes, WINDOWS_RUNTIME_ZIP_ENTRY)
        .ok_or_else(|| ModelError::Checksum(WINDOWS_RUNTIME_DLL.file_name.to_owned()))?;
    if !verify_bytes(&dll_bytes, &WINDOWS_RUNTIME_DLL) {
        return Err(ModelError::Checksum(
            WINDOWS_RUNTIME_DLL.file_name.to_owned(),
        ));
    }
    let temp = dir.join(format!("{}.part", WINDOWS_RUNTIME_DLL.file_name));
    tokio::fs::write(&temp, &dll_bytes)
        .await
        .map_err(|err| ModelError::Io(err.to_string()))?;
    if target.exists() {
        let _ = tokio::fs::remove_file(target).await;
    }
    tokio::fs::rename(&temp, target)
        .await
        .map_err(|err| ModelError::Io(err.to_string()))?;
    Ok(())
}

/// Extract one stored or deflated entry from a standard ZIP archive in memory.
#[cfg(any(target_os = "windows", test))]
fn extract_zip_entry(zip: &[u8], target_name: &str) -> Option<Vec<u8>> {
    use std::io::Read as _;

    const EOCD_SIG: [u8; 4] = [0x50, 0x4b, 0x05, 0x06];
    const CD_SIG: [u8; 4] = [0x50, 0x4b, 0x01, 0x02];
    const LFH_SIG: [u8; 4] = [0x50, 0x4b, 0x03, 0x04];

    if zip.len() < 22 {
        return None;
    }
    let min_eocd = zip.len().saturating_sub(22 + 65_535);
    let mut eocd_pos = None;
    for pos in (min_eocd..=zip.len() - 22).rev() {
        if zip[pos..pos + 4] == EOCD_SIG {
            let comment_len = usize::from(u16::from_le_bytes([zip[pos + 20], zip[pos + 21]]));
            if pos + 22 + comment_len == zip.len() {
                eocd_pos = Some(pos);
                break;
            }
        }
    }
    let eocd = eocd_pos?;
    let entry_count = usize::from(u16::from_le_bytes([zip[eocd + 10], zip[eocd + 11]]));
    let cd_offset = usize::try_from(u32::from_le_bytes([
        zip[eocd + 16],
        zip[eocd + 17],
        zip[eocd + 18],
        zip[eocd + 19],
    ]))
    .ok()?;

    let mut cursor = cd_offset;
    for _ in 0..entry_count {
        if cursor.checked_add(46)? > zip.len() || zip[cursor..cursor + 4] != CD_SIG {
            return None;
        }
        let method = u16::from_le_bytes([zip[cursor + 10], zip[cursor + 11]]);
        let comp_size = usize::try_from(u32::from_le_bytes([
            zip[cursor + 20],
            zip[cursor + 21],
            zip[cursor + 22],
            zip[cursor + 23],
        ]))
        .ok()?;
        let uncomp_size = usize::try_from(u32::from_le_bytes([
            zip[cursor + 24],
            zip[cursor + 25],
            zip[cursor + 26],
            zip[cursor + 27],
        ]))
        .ok()?;
        let name_len = usize::from(u16::from_le_bytes([zip[cursor + 28], zip[cursor + 29]]));
        let extra_len = usize::from(u16::from_le_bytes([zip[cursor + 30], zip[cursor + 31]]));
        let comment_len = usize::from(u16::from_le_bytes([zip[cursor + 32], zip[cursor + 33]]));
        let lfh_offset = usize::try_from(u32::from_le_bytes([
            zip[cursor + 42],
            zip[cursor + 43],
            zip[cursor + 44],
            zip[cursor + 45],
        ]))
        .ok()?;
        let name_start = cursor + 46;
        let name_end = name_start.checked_add(name_len)?;
        let entry_name = std::str::from_utf8(zip.get(name_start..name_end)?).ok()?;
        cursor = name_end.checked_add(extra_len)?.checked_add(comment_len)?;
        if entry_name != target_name {
            continue;
        }
        if lfh_offset.checked_add(30)? > zip.len() || zip[lfh_offset..lfh_offset + 4] != LFH_SIG {
            return None;
        }
        let lfh_name_len = usize::from(u16::from_le_bytes([
            zip[lfh_offset + 26],
            zip[lfh_offset + 27],
        ]));
        let lfh_extra_len = usize::from(u16::from_le_bytes([
            zip[lfh_offset + 28],
            zip[lfh_offset + 29],
        ]));
        let data_start = lfh_offset
            .checked_add(30)?
            .checked_add(lfh_name_len)?
            .checked_add(lfh_extra_len)?;
        let data_end = data_start.checked_add(comp_size)?;
        let payload = zip.get(data_start..data_end)?;
        return match method {
            0 => Some(payload.to_vec()),
            8 => {
                let mut decoder = flate2::read::DeflateDecoder::new(payload);
                let mut out = Vec::with_capacity(uncomp_size);
                decoder.read_to_end(&mut out).ok()?;
                (out.len() == uncomp_size).then_some(out)
            }
            _ => None,
        };
    }
    None
}

pub(super) async fn download_one(
    client: &reqwest::Client,
    dir: &Path,
    target: &Path,
    spec: &ModelSpec,
) -> Result<(), ModelError> {
    let response = client
        .get(spec.url)
        .send()
        .await
        .map_err(|err| ModelError::Download(err.to_string()))?;
    if !response.status().is_success() {
        return Err(ModelError::Download(format!(
            "{} returned HTTP {}",
            spec.file_name,
            response.status()
        )));
    }
    let bytes = response
        .bytes()
        .await
        .map_err(|err| ModelError::Download(err.to_string()))?;
    if !verify_bytes(&bytes, spec) {
        return Err(ModelError::Checksum(spec.file_name.to_owned()));
    }
    let temp = dir.join(format!("{}.part", spec.file_name));
    tokio::fs::write(&temp, &bytes)
        .await
        .map_err(|err| ModelError::Io(err.to_string()))?;
    if target.exists() {
        let _ = tokio::fs::remove_file(target).await;
    }
    tokio::fs::rename(&temp, target)
        .await
        .map_err(|err| ModelError::Io(err.to_string()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_specs_are_all_pinned_to_https_and_sha256() {
        for spec in ALL_MODELS {
            assert!(spec.url.starts_with("https://huggingface.co/"));
            assert_eq!(spec.sha256.len(), 64);
            assert!(spec.sha256.chars().all(|ch| ch.is_ascii_hexdigit()));
            assert!(spec.size > 0);
            assert_eq!(
                Path::new(spec.file_name)
                    .extension()
                    .and_then(|ext| ext.to_str()),
                Some("onnx")
            );
        }
        assert_eq!(TOTAL_MODEL_BYTES, 45_970_040);
    }

    #[test]
    fn checksum_verification_rejects_wrong_size_and_wrong_bytes() {
        let payload = b"small model placeholder";
        let spec = ModelSpec {
            file_name: "test.onnx",
            url: "https://example.invalid/test.onnx",
            sha256: "5b1a4b8c4b6f6e3f2e6f9f7d3a4c2e8b8b0e5d6c7a8f9e0d1c2b3a4f5e6d7c8b",
            size: payload.len() as u64,
        };
        // The placeholder digest above is intentionally wrong.
        assert!(!verify_bytes(payload, &spec));
        let real = ModelSpec {
            sha256: Box::leak(hex_digest(payload).into_boxed_str()),
            ..spec
        };
        assert!(verify_bytes(payload, &real));
        assert!(!verify_bytes(b"other", &real));

        let wrong_size = ModelSpec {
            size: payload.len() as u64 + 1,
            ..real
        };
        assert!(!verify_bytes(payload, &wrong_size));
    }

    #[test]
    fn paths_report_only_files_with_the_expected_size() {
        let dir = std::env::temp_dir().join(format!(
            "vn-asyik-screen-translate-test-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let paths = ModelPaths::from_dir(&dir);
        assert!(!paths.all_sized());
        assert_eq!(paths.present_bytes(), 0);
        std::fs::write(
            &paths.detector,
            vec![0_u8; usize::try_from(DETECTOR.size).expect("model size fits usize")],
        )
        .expect("write det");
        assert_eq!(paths.present_bytes(), DETECTOR.size);
        assert!(!paths.all_sized());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn extract_zip_entry_reads_stored_and_deflated_files() {
        use flate2::{Compression, write::DeflateEncoder};
        use std::io::Write as _;

        let name = b"onnxruntime/capi/onnxruntime.dll";
        let payload = b"ONNX-RUNTIME-TEST-PAYLOAD-1234567890";
        let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(payload).expect("compress");
        let compressed = encoder.finish().expect("finish deflate");

        let mut zip = Vec::new();
        // Local file header
        zip.extend_from_slice(&[0x50, 0x4b, 0x03, 0x04]);
        zip.extend_from_slice(&20u16.to_le_bytes()); // version
        zip.extend_from_slice(&0u16.to_le_bytes()); // flags
        zip.extend_from_slice(&8u16.to_le_bytes()); // deflate
        zip.extend_from_slice(&0u16.to_le_bytes()); // mod time
        zip.extend_from_slice(&0u16.to_le_bytes()); // mod date
        zip.extend_from_slice(&0u32.to_le_bytes()); // crc
        zip.extend_from_slice(&u32::try_from(compressed.len()).unwrap().to_le_bytes());
        zip.extend_from_slice(&u32::try_from(payload.len()).unwrap().to_le_bytes());
        zip.extend_from_slice(&u16::try_from(name.len()).unwrap().to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes()); // extra len
        zip.extend_from_slice(name);
        zip.extend_from_slice(&compressed);

        let cd_offset = u32::try_from(zip.len()).unwrap();
        // Central directory header
        zip.extend_from_slice(&[0x50, 0x4b, 0x01, 0x02]);
        zip.extend_from_slice(&20u16.to_le_bytes()); // made by
        zip.extend_from_slice(&20u16.to_le_bytes()); // version
        zip.extend_from_slice(&0u16.to_le_bytes()); // flags
        zip.extend_from_slice(&8u16.to_le_bytes()); // deflate
        zip.extend_from_slice(&0u16.to_le_bytes()); // mod time
        zip.extend_from_slice(&0u16.to_le_bytes()); // mod date
        zip.extend_from_slice(&0u32.to_le_bytes()); // crc
        zip.extend_from_slice(&u32::try_from(compressed.len()).unwrap().to_le_bytes());
        zip.extend_from_slice(&u32::try_from(payload.len()).unwrap().to_le_bytes());
        zip.extend_from_slice(&u16::try_from(name.len()).unwrap().to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes()); // extra
        zip.extend_from_slice(&0u16.to_le_bytes()); // comment
        zip.extend_from_slice(&0u16.to_le_bytes()); // disk
        zip.extend_from_slice(&0u16.to_le_bytes()); // internal attr
        zip.extend_from_slice(&0u32.to_le_bytes()); // external attr
        zip.extend_from_slice(&0u32.to_le_bytes()); // local header offset
        zip.extend_from_slice(name);

        let cd_size = u32::try_from(zip.len()).unwrap() - cd_offset;
        // End of central directory
        zip.extend_from_slice(&[0x50, 0x4b, 0x05, 0x06]);
        zip.extend_from_slice(&0u16.to_le_bytes()); // disk
        zip.extend_from_slice(&0u16.to_le_bytes()); // cd disk
        zip.extend_from_slice(&1u16.to_le_bytes()); // entries on disk
        zip.extend_from_slice(&1u16.to_le_bytes()); // total entries
        zip.extend_from_slice(&cd_size.to_le_bytes());
        zip.extend_from_slice(&cd_offset.to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes()); // comment len

        let extracted = extract_zip_entry(&zip, "onnxruntime/capi/onnxruntime.dll")
            .expect("extract deflated entry");
        assert_eq!(extracted, payload);
        assert!(extract_zip_entry(&zip, "missing.dll").is_none());
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn windows_runtime_specs_are_pinned_to_https_and_sha256() {
        assert!(
            WINDOWS_RUNTIME_ARCHIVE
                .url
                .starts_with("https://files.pythonhosted.org/")
        );
        assert_eq!(WINDOWS_RUNTIME_ARCHIVE.sha256.len(), 64);
        assert_eq!(WINDOWS_RUNTIME_DLL.sha256.len(), 64);
        const { assert!(WINDOWS_RUNTIME_DLL.size > 0) };
    }
}
