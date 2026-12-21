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

#[derive(Debug, Clone)]
pub struct ModelPaths {
    pub detector: PathBuf,
    pub recognizer: PathBuf,
    pub vertical_recognizer: PathBuf,
}

impl ModelPaths {
    #[must_use]
    pub fn from_dir(dir: &Path) -> Self {
        Self {
            detector: dir.join(DETECTOR.file_name),
            recognizer: dir.join(RECOGNIZER.file_name),
            vertical_recognizer: dir.join(VERTICAL_RECOGNIZER.file_name),
        }
    }

    /// Last known present bytes; used only for status display, never to claim
    /// a model is verified.
    #[must_use]
    pub fn present_bytes(&self) -> u64 {
        [
            (&self.detector, DETECTOR.size),
            (&self.recognizer, RECOGNIZER.size),
            (&self.vertical_recognizer, VERTICAL_RECOGNIZER.size),
        ]
        .into_iter()
        .filter(|(path, size)| {
            std::fs::metadata(path).is_ok_and(|metadata| metadata.len() == *size)
        })
        .map(|(_, size)| size)
        .sum()
    }

    /// True when every file exists at its expected byte size. The checksum is
    /// verified when the files are prepared for loading.
    #[must_use]
    pub fn all_sized(&self) -> bool {
        self.present_bytes() == TOTAL_MODEL_BYTES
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
    Ok(paths)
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
}
