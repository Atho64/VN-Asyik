//! Placeholder OCR API for platforms and Android ABIs without a prebuilt ONNX
//! Runtime. The feature reports itself unsupported before reaching inference.

use vn_core::screen_translate::{CropRect, OcrLine};

use super::models::ModelPaths;

#[derive(Debug, thiserror::Error)]
pub enum OcrError {
    #[error("ONNX Runtime is not available on this device")]
    Runtime(String),
    #[error("the OCR model is not available on this device")]
    Model(String),
    #[error("OCR inference is not available on this device")]
    Inference(String),
    #[error("the captured frame has an unexpected size")]
    InvalidImage,
}

#[derive(Debug)]
pub struct OcrEngine;

impl OcrEngine {
    /// # Errors
    /// Always returns [`OcrError::Runtime`] on unsupported targets.
    pub fn load(_paths: &ModelPaths) -> Result<Self, OcrError> {
        Err(OcrError::Runtime(
            "ONNX Runtime is not available on this device".into(),
        ))
    }

    /// # Errors
    /// Always returns [`OcrError::Runtime`] on unsupported targets.
    pub fn recognize_rgba(
        &mut self,
        _width: u32,
        _height: u32,
        _rgba: &[u8],
        _crop: CropRect,
    ) -> Result<Vec<OcrLine>, OcrError> {
        Err(OcrError::Runtime(
            "ONNX Runtime is not available on this device".into(),
        ))
    }
}
