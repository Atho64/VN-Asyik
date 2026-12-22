//! Local meikiocr ONNX pipeline: detection, horizontal and vertical
//! recognition, character NMS, and normalized overlay boxes.

#![allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    clippy::cast_lossless
)]

use std::collections::HashMap;
use std::path::Path;
use std::sync::OnceLock;

use ort::session::{Session, builder::GraphOptimizationLevel};
use ort::value::Tensor;
use vn_core::screen_translate::{CropRect, NormRect, OcrChar, OcrLine};

use super::models::ModelPaths;

const DET_WIDTH: u32 = 960;
const DET_HEIGHT: u32 = 544;
const REC_HEIGHT: u32 = 32;
const REC_WIDTH: u32 = 960;
const VREC_WIDTH: u32 = 32;
const VREC_HEIGHT: u32 = 480;
const VREC_MAX_CONTENT_HEIGHT: u32 = 420;
const VREC_OVERLAP_PX: u32 = 64;
const MAX_BATCH: usize = 8;

const DET_THRESHOLD: f32 = 0.5;
const REC_THRESHOLD: f32 = 0.1;
const OVERLAP_THRESHOLD: f32 = 0.3;
const EPSILON: f32 = 1e-6;

const SWAPPED_PAIRS: [(&str, &str); 8] = [
    ("儡傀", "傀儡"),
    ("談冗", "冗談"),
    ("汰淘", "淘汰"),
    ("沱滂", "滂沱"),
    ("攣痙", "痙攣"),
    ("酊酩", "酩酊"),
    ("麭麺", "麺麭"),
    ("哭慟", "慟哭"),
];

#[derive(Debug, thiserror::Error)]
pub enum OcrError {
    #[error("ONNX Runtime could not start: {0}")]
    Runtime(String),
    #[error("the OCR model could not be loaded: {0}")]
    Model(String),
    #[error("OCR inference failed: {0}")]
    Inference(String),
    #[error("the captured frame has an unexpected size")]
    InvalidImage,
}

fn ort_error(err: impl std::fmt::Display) -> OcrError {
    OcrError::Inference(err.to_string())
}

/// One BGR image in row-major order, matching `OpenCV`'s channel order in the
/// meikiocr reference pipeline.
#[derive(Debug, Clone)]
pub struct BgrImage {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl BgrImage {
    /// Convert RGBA pixels from a captured frame into BGR.
    ///
    /// # Errors
    /// Returns [`OcrError::InvalidImage`] when the buffer length disagrees with
    /// the dimensions.
    pub fn from_rgba(width: u32, height: u32, rgba: &[u8]) -> Result<Self, OcrError> {
        let expected = (width as usize)
            .checked_mul(height as usize)
            .and_then(|pixels| pixels.checked_mul(4))
            .ok_or(OcrError::InvalidImage)?;
        if rgba.len() != expected {
            return Err(OcrError::InvalidImage);
        }
        let mut pixels = Vec::with_capacity(expected / 4 * 3);
        for pixel in rgba.as_chunks::<4>().0 {
            pixels.extend_from_slice(&[pixel[2], pixel[1], pixel[0]]);
        }
        Ok(Self {
            width,
            height,
            pixels,
        })
    }

    /// Decode a PNG/JPEG frame into BGR.
    ///
    /// # Errors
    /// Returns [`OcrError::InvalidImage`] when the bytes are not a readable
    /// image.
    pub fn from_encoded(bytes: &[u8]) -> Result<Self, OcrError> {
        let decoded = image::load_from_memory(bytes)
            .map_err(|_| OcrError::InvalidImage)?
            .to_rgba8();
        Self::from_rgba(decoded.width(), decoded.height(), decoded.as_raw())
    }

    fn crop(&self, rect: vn_core::screen_translate::PixelRect) -> Self {
        let mut pixels = Vec::with_capacity((rect.width as usize) * (rect.height as usize) * 3);
        for y in rect.y..rect.y.saturating_add(rect.height) {
            let row_start = (y as usize)
                .saturating_mul(self.width as usize)
                .saturating_add(rect.x as usize)
                * 3;
            let row_end = row_start.saturating_add(rect.width as usize * 3);
            if let Some(row) = self.pixels.get(row_start..row_end) {
                pixels.extend_from_slice(row);
            }
        }
        Self {
            width: rect.width,
            height: rect.height,
            pixels,
        }
    }

    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss
    )]
    fn resize(&self, dst_width: u32, dst_height: u32) -> Self {
        if self.width == 0 || self.height == 0 || dst_width == 0 || dst_height == 0 {
            return Self {
                width: 0,
                height: 0,
                pixels: Vec::new(),
            };
        }
        let horizontal_scale = self.width as f32 / dst_width as f32;
        let vertical_scale = self.height as f32 / dst_height as f32;
        let sample = |dst: u32, scale: f32, limit: u32| -> (usize, usize, f32) {
            let position = (dst as f32 + 0.5) * scale - 0.5;
            let base = position.floor();
            let frac = (position - base).clamp(0.0, 1.0);
            let index0 = base as i32;
            let max_index = limit.saturating_sub(1) as i32;
            let x0 = index0.clamp(0, max_index) as usize;
            let x1 = (index0 + 1).clamp(0, max_index) as usize;
            (x0, x1, frac)
        };
        let x_samples: Vec<(usize, usize, f32)> = (0..dst_width)
            .map(|x| sample(x, horizontal_scale, self.width))
            .collect();
        let y_samples: Vec<(usize, usize, f32)> = (0..dst_height)
            .map(|y| sample(y, vertical_scale, self.height))
            .collect();
        let mut pixels = vec![0_u8; (dst_width as usize) * (dst_height as usize) * 3];
        let src_width = self.width as usize;
        for (dy, &(y0, y1, wy)) in y_samples.iter().enumerate() {
            for (dx, &(x0, x1, wx)) in x_samples.iter().enumerate() {
                for channel in 0..3 {
                    let pixel = |px: usize, py: usize| -> f32 {
                        let index = (py * src_width + px) * 3 + channel;
                        f32::from(self.pixels.get(index).copied().unwrap_or(0))
                    };
                    let top = pixel(x0, y0) * (1.0 - wx) + pixel(x1, y0) * wx;
                    let bottom = pixel(x0, y1) * (1.0 - wx) + pixel(x1, y1) * wx;
                    let value = top * (1.0 - wy) + bottom * wy;
                    let index = (dy * dst_width as usize + dx) * 3 + channel;
                    pixels[index] = value.round().clamp(0.0, 255.0) as u8;
                }
            }
        }
        Self {
            width: dst_width,
            height: dst_height,
            pixels,
        }
    }

    fn crop_for_box(&self, box_: PixelBox) -> Self {
        let x1 = box_.x1.max(0) as u32;
        let y1 = box_.y1.max(0) as u32;
        let x2 = (box_.x2.max(0) as u32).min(self.width);
        let y2 = (box_.y2.max(0) as u32).min(self.height);
        if x2 <= x1 || y2 <= y1 {
            return Self {
                width: 0,
                height: 0,
                pixels: Vec::new(),
            };
        }
        self.crop(vn_core::screen_translate::PixelRect {
            x: x1,
            y: y1,
            width: x2 - x1,
            height: y2 - y1,
        })
    }
}

static ORT_ENV: OnceLock<Result<ort::environment::Environment, String>> = OnceLock::new();

#[cfg(target_os = "windows")]
fn environment(
    runtime_dll: Option<&Path>,
) -> Result<&'static ort::environment::Environment, OcrError> {
    if let Some(cell) = ORT_ENV.get() {
        return cell.as_ref().map_err(|err| OcrError::Runtime(err.clone()));
    }
    let Some(dll_path) = runtime_dll else {
        return Err(OcrError::Runtime(
            "ONNX Runtime library path is missing; download Screen Translate models first"
                .to_owned(),
        ));
    };
    if !dll_path.exists() {
        return Err(OcrError::Runtime(format!(
            "ONNX Runtime library is missing at {}; download Screen Translate models first",
            dll_path.display()
        )));
    }
    let cell = ORT_ENV.get_or_init(|| {
        ort::init_from(dll_path)
            .map_err(|err| err.to_string())?
            .with_name("vn-asyik-screen-translate")
            .with_telemetry(false)
            .build()
            .map_err(|err| err.to_string())
    });
    cell.as_ref().map_err(|err| OcrError::Runtime(err.clone()))
}

#[cfg(not(target_os = "windows"))]
fn environment(
    _runtime_dll: Option<&Path>,
) -> Result<&'static ort::environment::Environment, OcrError> {
    let cell = ORT_ENV.get_or_init(|| {
        ort::init()
            .with_name("vn-asyik-screen-translate")
            .with_telemetry(false)
            .build()
            .map_err(|err| err.to_string())
    });
    cell.as_ref().map_err(|err| OcrError::Runtime(err.clone()))
}

fn build_session(
    path: &Path,
    threads: usize,
    runtime_dll: Option<&Path>,
) -> Result<Session, OcrError> {
    let env = environment(runtime_dll)?;
    let builder = Session::builder(env).map_err(ort_error)?;
    let builder = builder
        .with_optimization_level(GraphOptimizationLevel::All)
        .map_err(ort_error)?;
    let builder = builder.with_intra_threads(threads).map_err(ort_error)?;
    let builder = builder
        .with_config_entry("session.intra_op.allow_spinning", "0")
        .map_err(ort_error)?;
    let mut builder = builder
        .with_config_entry("session.inter_op.allow_spinning", "0")
        .map_err(ort_error)?;
    builder.commit_from_file(path).map_err(|err| {
        if path.exists() {
            OcrError::Model(err.to_string())
        } else {
            OcrError::Model(format!("model file is missing: {}", path.display()))
        }
    })
}

fn worker_threads() -> usize {
    std::thread::available_parallelism().map_or(2, |count| count.get().clamp(1, 4))
}

/// Loaded ONNX Runtime sessions for the meikiocr pipeline.
pub struct OcrEngine {
    detector: Session,
    recognizer: Session,
    vertical: Option<Session>,
    vertical_path: std::path::PathBuf,
}

impl std::fmt::Debug for OcrEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OcrEngine")
            .field("vertical_loaded", &self.vertical.is_some())
            .finish_non_exhaustive()
    }
}

impl OcrEngine {
    /// Load the detector and horizontal recognizer. The vertical recognizer
    /// loads lazily on the first vertical text box.
    ///
    /// # Errors
    /// Returns [`OcrError`] when ONNX Runtime or a model fails to load.
    pub fn load(paths: &ModelPaths) -> Result<Self, OcrError> {
        let threads = worker_threads();
        let runtime_dll = paths.runtime_dll.as_deref();
        Ok(Self {
            detector: build_session(&paths.detector, threads, runtime_dll)?,
            recognizer: build_session(&paths.recognizer, threads, runtime_dll)?,
            vertical: None,
            vertical_path: paths.vertical_recognizer.clone(),
        })
    }

    /// Run the full OCR pipeline on a captured RGBA frame, cropped to `crop`.
    ///
    /// # Errors
    /// Returns [`OcrError`] for an invalid frame or inference failure.
    pub fn recognize_rgba(
        &mut self,
        width: u32,
        height: u32,
        rgba: &[u8],
        crop: CropRect,
    ) -> Result<Vec<OcrLine>, OcrError> {
        let image = BgrImage::from_rgba(width, height, rgba)?;
        self.recognize_bgr(&image, crop)
    }

    /// Run OCR on a BGR frame, cropped to `crop`, returning boxes normalized to
    /// the full frame.
    ///
    /// # Errors
    /// Returns [`OcrError`] for an invalid frame or inference failure.
    pub fn recognize_bgr(
        &mut self,
        image: &BgrImage,
        crop_rect: CropRect,
    ) -> Result<Vec<OcrLine>, OcrError> {
        let full_width = image.width;
        let full_height = image.height;
        let pixel_rect = crop_rect
            .pixel_rect(full_width, full_height)
            .map_err(|_| OcrError::InvalidImage)?;
        let cropped = image.crop(pixel_rect);
        if cropped.width == 0 || cropped.height == 0 {
            return Ok(Vec::new());
        }
        let boxes = self.detect(&cropped)?;
        if boxes.is_empty() {
            return Ok(Vec::new());
        }
        let mut raw: Vec<Option<RawLine>> = (0..boxes.len()).map(|_| None).collect();
        let horizontal: Vec<usize> = boxes
            .iter()
            .enumerate()
            .filter(|(_, box_)| {
                let width = box_.x2 - box_.x1;
                let height = box_.y2 - box_.y1;
                width > 0 && height > 0 && height <= width
            })
            .map(|(index, _)| index)
            .collect();
        let vertical: Vec<usize> = boxes
            .iter()
            .enumerate()
            .filter(|(_, box_)| {
                let width = box_.x2 - box_.x1;
                let height = box_.y2 - box_.y1;
                width > 0 && height > width
            })
            .map(|(index, _)| index)
            .collect();

        if !horizontal.is_empty() {
            let lines = recognize_horizontal(&mut self.recognizer, &cropped, &boxes, &horizontal)?;
            for (index, line) in lines {
                if let Some(slot) = raw.get_mut(index) {
                    *slot = Some(line);
                }
            }
        }
        if !vertical.is_empty() {
            if self.vertical.is_none() {
                self.vertical = Some(build_session(&self.vertical_path, worker_threads(), None)?);
            }
            let Some(session) = self.vertical.as_mut() else {
                return Err(OcrError::Model("vertical recognizer is unavailable".into()));
            };
            let lines = recognize_vertical(session, &cropped, &boxes, &vertical)?;
            for (index, line) in lines {
                if let Some(slot) = raw.get_mut(index) {
                    *slot = Some(line);
                }
            }
        }

        let offset_x = pixel_rect.x as i32;
        let offset_y = pixel_rect.y as i32;
        let mut lines = Vec::new();
        for item in raw.into_iter().flatten() {
            if item.text.is_empty() || item.chars.is_empty() {
                continue;
            }
            let bbox = NormRect::from_pixels(
                (item.bbox.x1 + offset_x) as f32,
                (item.bbox.y1 + offset_y) as f32,
                (item.bbox.x2 + offset_x) as f32,
                (item.bbox.y2 + offset_y) as f32,
                full_width,
                full_height,
            );
            let chars: Vec<OcrChar> = item
                .chars
                .into_iter()
                .map(|character| OcrChar {
                    ch: character.ch,
                    bbox: NormRect::from_pixels(
                        (character.bbox[0] + offset_x) as f32,
                        (character.bbox[1] + offset_y) as f32,
                        (character.bbox[2] + offset_x) as f32,
                        (character.bbox[3] + offset_y) as f32,
                        full_width,
                        full_height,
                    ),
                    confidence: character.confidence,
                })
                .collect();
            if chars.is_empty() {
                continue;
            }
            lines.push(OcrLine {
                text: item.text,
                bbox,
                chars,
                vertical: item.vertical,
            });
        }
        Ok(lines)
    }

    fn detect(&mut self, image: &BgrImage) -> Result<Vec<PixelBox>, OcrError> {
        let input = detection_input(image);
        let image_tensor = Tensor::from_array((
            [1_usize, 3, DET_HEIGHT as usize, DET_WIDTH as usize],
            input.tensor,
        ))
        .map_err(ort_error)?;
        let size_tensor =
            Tensor::from_array(([1_usize, 2], vec![input.target_width, input.target_height]))
                .map_err(ort_error)?;
        let outputs = self
            .detector
            .run(ort::inputs![image_tensor, size_tensor])
            .map_err(ort_error)?;
        let (_, boxes) = outputs[1].try_extract_tensor::<f32>().map_err(ort_error)?;
        let (_, scores) = outputs[2].try_extract_tensor::<f32>().map_err(ort_error)?;
        let mut found = Vec::new();
        for (index, score) in scores.iter().enumerate() {
            if *score <= DET_THRESHOLD {
                continue;
            }
            let Some(box_slice) = boxes.get(index * 4..index * 4 + 4) else {
                continue;
            };
            let x1 = box_slice[0].clamp(0.0, image.width as f32) as i32;
            let y1 = box_slice[1].clamp(0.0, image.height as f32) as i32;
            let x2 = box_slice[2].clamp(0.0, image.width as f32) as i32;
            let y2 = box_slice[3].clamp(0.0, image.height as f32) as i32;
            if x2 > x1 && y2 > y1 {
                found.push(PixelBox { x1, y1, x2, y2 });
            }
        }
        found.sort_by_key(|box_| box_.y1);
        Ok(found)
    }
}

#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
fn detection_input(image: &BgrImage) -> DetInput {
    let width = image.width.max(1) as f32;
    let height = image.height.max(1) as f32;
    let scale = (DET_WIDTH as f32 / width).min(DET_HEIGHT as f32 / height);
    let resized_width = ((image.width as f32 * scale) as u32).clamp(1, DET_WIDTH);
    let resized_height = ((image.height as f32 * scale) as u32).clamp(1, DET_HEIGHT);
    let resized = image.resize(resized_width, resized_height);
    let plane = DET_HEIGHT as usize * DET_WIDTH as usize;
    let mut tensor = vec![0.0_f32; 3 * plane];
    for y in 0..resized_height as usize {
        for x in 0..resized_width as usize {
            let source = (y * resized_width as usize + x) * 3;
            for channel in 0..3 {
                let index = channel * plane + y * DET_WIDTH as usize + x;
                tensor[index] =
                    f32::from(resized.pixels.get(source + channel).copied().unwrap_or(0)) / 255.0;
            }
        }
    }
    DetInput {
        tensor,
        target_width: ((DET_WIDTH as f32 / scale) as i64).max(1),
        target_height: ((DET_HEIGHT as f32 / scale) as i64).max(1),
    }
}

#[derive(Debug, Clone, Copy)]
struct PixelBox {
    x1: i32,
    y1: i32,
    x2: i32,
    y2: i32,
}

struct DetInput {
    tensor: Vec<f32>,
    target_width: i64,
    target_height: i64,
}

struct RawLine {
    text: String,
    chars: Vec<PixelChar>,
    bbox: PixelBox,
    vertical: bool,
}

struct PixelChar {
    ch: String,
    bbox: [i32; 4],
    confidence: f32,
}

#[derive(Debug, Clone)]
struct RecMeta {
    orig_index: usize,
    orig_box: [i32; 4],
    effective_width: f32,
    effective_height: f32,
}

#[derive(Debug, Clone)]
struct Candidate {
    ch: char,
    bbox: [i32; 4],
    conf: f32,
    interval_start: f32,
    interval_end: f32,
}

struct RecOutputs {
    labels: Vec<i32>,
    boxes: Vec<f32>,
    scores: Vec<f32>,
}

fn run_recognition_batch(
    session: &mut Session,
    tensor: Vec<f32>,
    count: usize,
    vertical: bool,
) -> Result<RecOutputs, OcrError> {
    if count == 0 {
        return Ok(RecOutputs {
            labels: Vec::new(),
            boxes: Vec::new(),
            scores: Vec::new(),
        });
    }
    let (shape, width, height) = if vertical {
        (
            [count, 3, VREC_HEIGHT as usize, VREC_WIDTH as usize],
            VREC_WIDTH,
            VREC_HEIGHT,
        )
    } else {
        (
            [count, 3, REC_HEIGHT as usize, REC_WIDTH as usize],
            REC_WIDTH,
            REC_HEIGHT,
        )
    };
    let image_tensor = Tensor::from_array((shape, tensor)).map_err(ort_error)?;
    let size_tensor = Tensor::from_array(([1_usize, 2], vec![i64::from(width), i64::from(height)]))
        .map_err(ort_error)?;
    let outputs = session
        .run(ort::inputs![image_tensor, size_tensor])
        .map_err(ort_error)?;
    let (_, labels) = outputs[0].try_extract_tensor::<i32>().map_err(ort_error)?;
    let (_, boxes) = outputs[1].try_extract_tensor::<f32>().map_err(ort_error)?;
    let (_, scores) = outputs[2].try_extract_tensor::<f32>().map_err(ort_error)?;
    Ok(RecOutputs {
        labels: labels.to_vec(),
        boxes: boxes.to_vec(),
        scores: scores.to_vec(),
    })
}

fn push_character(
    candidates: &mut HashMap<usize, Vec<Candidate>>,
    outputs: &RecOutputs,
    metas: &[RecMeta],
    vertical: bool,
) {
    if metas.is_empty() {
        return;
    }
    let slots = outputs.scores.len() / metas.len();
    for (batch_index, meta) in metas.iter().enumerate() {
        let box_left = meta.orig_box[0];
        let box_top = meta.orig_box[1];
        let crop_width = f32::from(meta.orig_box[2].saturating_sub(box_left).max(0) as u16);
        let crop_height = f32::from(meta.orig_box[3].saturating_sub(box_top).max(0) as u16);
        for slot in 0..slots {
            let score_index = batch_index * slots + slot;
            let score = outputs.scores.get(score_index).copied().unwrap_or(0.0);
            if score < REC_THRESHOLD {
                continue;
            }
            let label = outputs.labels.get(score_index).copied().unwrap_or(0);
            let Ok(code) = u32::try_from(label) else {
                continue;
            };
            let Some(ch) = char::from_u32(code) else {
                continue;
            };
            let box_start = score_index * 4;
            let Some(box_slice) = outputs.boxes.get(box_start..box_start + 4) else {
                continue;
            };
            let rx1 = box_slice[0];
            let ry1 = box_slice[1];
            let rx2 = box_slice[2];
            let ry2 = box_slice[3];

            if vertical {
                if ry1 >= meta.effective_height || meta.effective_height <= 0.0 {
                    continue;
                }
                let ry1 = ry1.max(0.0).min(meta.effective_height);
                let ry2 = ry2.max(0.0).min(meta.effective_height);
                let rx1 = rx1.clamp(0.0, meta.effective_width);
                let rx2 = rx2.clamp(0.0, meta.effective_width);
                let cx1 = (rx1 / meta.effective_width) * crop_width;
                let cx2 = (rx2 / meta.effective_width) * crop_width;
                let cy1 = (ry1 / meta.effective_height) * crop_height;
                let cy2 = (ry2 / meta.effective_height) * crop_height;
                let gx1 = box_left + cx1 as i32;
                let gy1 = box_top + cy1 as i32;
                let gx2 = box_left + cx2 as i32;
                let gy2 = box_top + cy2 as i32;
                if gy2 <= gy1 {
                    continue;
                }
                candidates
                    .entry(meta.orig_index)
                    .or_default()
                    .push(Candidate {
                        ch,
                        bbox: [gx1, gy1, gx2, gy2],
                        conf: score,
                        interval_start: gy1 as f32,
                        interval_end: gy2 as f32,
                    });
            } else {
                if rx1 >= meta.effective_width || meta.effective_width <= 0.0 {
                    continue;
                }
                let rx1 = rx1.max(0.0).min(meta.effective_width);
                let rx2 = rx2.max(0.0).min(meta.effective_width);
                let cx1 = (rx1 / meta.effective_width) * crop_width;
                let cx2 = (rx2 / meta.effective_width) * crop_width;
                let cy1 = (ry1 / f32::from(REC_HEIGHT as u16)) * crop_height;
                let cy2 = (ry2 / f32::from(REC_HEIGHT as u16)) * crop_height;
                let gx1 = box_left + cx1 as i32;
                let gy1 = box_top + cy1 as i32;
                let gx2 = box_left + cx2 as i32;
                let gy2 = box_top + cy2 as i32;
                candidates
                    .entry(meta.orig_index)
                    .or_default()
                    .push(Candidate {
                        ch,
                        bbox: [gx1, gy1, gx2, gy2],
                        conf: score,
                        interval_start: gx1 as f32,
                        interval_end: gx2 as f32,
                    });
            }
        }
    }
}

#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
fn recognize_horizontal(
    session: &mut Session,
    image: &BgrImage,
    boxes: &[PixelBox],
    indices: &[usize],
) -> Result<HashMap<usize, RawLine>, OcrError> {
    let mut candidates: HashMap<usize, Vec<Candidate>> = HashMap::new();
    for chunk in indices.chunks(MAX_BATCH) {
        let mut tensors = Vec::new();
        let mut metas = Vec::new();
        for &orig_index in chunk {
            let box_ = boxes[orig_index];
            let crop = image.crop_for_box(box_);
            if crop.width == 0 || crop.height == 0 {
                continue;
            }
            let scale = REC_HEIGHT as f32 / crop.height as f32;
            let mut new_h = REC_HEIGHT;
            let mut new_w = (crop.width as f32 * scale).round().max(1.0) as u32;
            if new_w > REC_WIDTH {
                let scale_w = REC_WIDTH as f32 / new_w as f32;
                new_w = REC_WIDTH;
                new_h = ((new_h as f32 * scale_w).round().max(1.0) as u32).min(REC_HEIGHT);
            }
            let resized = crop.resize(new_w, new_h);
            let plane = REC_HEIGHT as usize * REC_WIDTH as usize;
            let mut line = vec![0.0_f32; 3 * plane];
            for y in 0..new_h as usize {
                for x in 0..new_w as usize {
                    let source = (y * new_w as usize + x) * 3;
                    for channel in 0..3 {
                        let index = channel * plane + y * REC_WIDTH as usize + x;
                        line[index] =
                            f32::from(resized.pixels.get(source + channel).copied().unwrap_or(0))
                                / 255.0;
                    }
                }
            }
            tensors.extend_from_slice(&line);
            metas.push(RecMeta {
                orig_index,
                orig_box: [box_.x1, box_.y1, box_.x2, box_.y2],
                effective_width: new_w as f32,
                effective_height: new_h as f32,
            });
        }
        if metas.is_empty() {
            continue;
        }
        let outputs = run_recognition_batch(session, tensors, metas.len(), false)?;
        push_character(&mut candidates, &outputs, &metas, false);
    }
    let mut results = HashMap::new();
    for &index in indices {
        if let Some(line) = candidates
            .remove(&index)
            .and_then(|items| finalize_line(index, items, boxes[index], false))
        {
            results.insert(index, line);
        }
    }
    Ok(results)
}

#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
fn build_vertical_segments(
    image: &BgrImage,
    boxes: &[PixelBox],
    indices: &[usize],
) -> Vec<(Vec<f32>, RecMeta)> {
    let plane = VREC_HEIGHT as usize * VREC_WIDTH as usize;
    let mut segments = Vec::new();
    for &orig_index in indices {
        let box_ = boxes[orig_index];
        let width = f32::from(box_.x2.saturating_sub(box_.x1).max(0) as u16);
        let height = f32::from(box_.y2.saturating_sub(box_.y1).max(0) as u16);
        if width <= 0.0 || height <= 0.0 {
            continue;
        }
        let scale = f32::from(VREC_WIDTH as u16) / width;
        let h_scaled_full = height * scale;
        let (max_h_scaled, segment_h_orig, y_starts) = if h_scaled_full > VREC_HEIGHT as f32 {
            let segment_h = f32::from(VREC_MAX_CONTENT_HEIGHT as u16) / scale;
            let stride = f32::from((VREC_MAX_CONTENT_HEIGHT - VREC_OVERLAP_PX) as u16) / scale;
            let mut starts = Vec::new();
            let mut current = box_.y1 as f32;
            while current + segment_h < box_.y2 as f32 {
                starts.push(current);
                current += stride;
            }
            let last = box_.y2 as f32 - segment_h;
            if starts.is_empty() || last > starts.last().copied().unwrap_or(f32::MIN) + 1.0 {
                starts.push(last);
            }
            (VREC_MAX_CONTENT_HEIGHT, segment_h, starts)
        } else {
            (VREC_HEIGHT, height, vec![box_.y1 as f32])
        };
        for start in y_starts {
            let sy1 = start.round() as i32;
            let sy2 = ((start + segment_h_orig).round() as i32).min(box_.y2);
            if sy2 <= sy1 {
                continue;
            }
            let segment = image.crop_for_box(PixelBox {
                x1: box_.x1,
                y1: sy1,
                x2: box_.x2,
                y2: sy2,
            });
            if segment.width == 0 || segment.height == 0 {
                continue;
            }
            let seg_new_h = ((segment.height as f32 * scale).round() as u32).clamp(1, max_h_scaled);
            let resized = segment.resize(VREC_WIDTH, seg_new_h);
            let mut line = vec![0.0_f32; 3 * plane];
            for y in 0..seg_new_h as usize {
                for x in 0..VREC_WIDTH as usize {
                    let source = (y * VREC_WIDTH as usize + x) * 3;
                    for channel in 0..3 {
                        let index = channel * plane + y * VREC_WIDTH as usize + x;
                        line[index] =
                            f32::from(resized.pixels.get(source + channel).copied().unwrap_or(0))
                                / 255.0;
                    }
                }
            }
            segments.push((
                line,
                RecMeta {
                    orig_index,
                    orig_box: [box_.x1, sy1, box_.x2, sy2],
                    effective_width: VREC_WIDTH as f32,
                    effective_height: seg_new_h as f32,
                },
            ));
        }
    }
    segments
}

fn recognize_vertical(
    session: &mut Session,
    image: &BgrImage,
    boxes: &[PixelBox],
    indices: &[usize],
) -> Result<HashMap<usize, RawLine>, OcrError> {
    let mut candidates: HashMap<usize, Vec<Candidate>> = HashMap::new();
    let segments = build_vertical_segments(image, boxes, indices);
    for chunk in segments.chunks(MAX_BATCH) {
        let mut tensors =
            Vec::with_capacity(chunk.len() * 3 * VREC_HEIGHT as usize * VREC_WIDTH as usize);
        let mut metas = Vec::with_capacity(chunk.len());
        for (line, meta) in chunk {
            tensors.extend_from_slice(line);
            metas.push(meta.clone());
        }
        let outputs = run_recognition_batch(session, tensors, metas.len(), true)?;
        push_character(&mut candidates, &outputs, &metas, true);
    }
    let mut results = HashMap::new();
    for &index in indices {
        if let Some(line) = candidates
            .remove(&index)
            .and_then(|items| finalize_line(index, items, boxes[index], true))
        {
            results.insert(index, line);
        }
    }
    Ok(results)
}

fn finalize_line(
    _index: usize,
    mut candidates: Vec<Candidate>,
    bbox: PixelBox,
    vertical: bool,
) -> Option<RawLine> {
    if candidates.is_empty() {
        return None;
    }
    candidates.sort_by(|a, b| b.conf.total_cmp(&a.conf));
    let mut accepted: Vec<Candidate> = Vec::new();
    let mut intervals: Vec<(f32, f32)> = Vec::new();
    for candidate in candidates {
        let len_candidate =
            (candidate.interval_end - candidate.interval_start + EPSILON).max(EPSILON);
        let mut overlaps = false;
        for &(start, end) in &intervals {
            if candidate.interval_start >= end || start >= candidate.interval_end {
                continue;
            }
            let intersection =
                (candidate.interval_end.min(end) - candidate.interval_start.max(start)).max(0.0);
            let len_existing = (end - start + EPSILON).max(EPSILON);
            if intersection / len_candidate.min(len_existing) > OVERLAP_THRESHOLD {
                overlaps = true;
                break;
            }
        }
        if !overlaps {
            intervals.push((candidate.interval_start, candidate.interval_end));
            accepted.push(candidate);
        }
    }
    accepted.sort_by(|a, b| a.interval_start.total_cmp(&b.interval_start));
    let mut chars: Vec<PixelChar> = accepted
        .into_iter()
        .map(|candidate| PixelChar {
            ch: candidate.ch.to_string(),
            bbox: candidate.bbox,
            confidence: candidate.conf,
        })
        .collect();
    if chars.is_empty() {
        return None;
    }
    fix_swapped_pairs(&mut chars);
    let text: String = chars.iter().map(|item| item.ch.as_str()).collect();
    if text.is_empty() {
        return None;
    }
    Some(RawLine {
        text,
        chars,
        bbox,
        vertical,
    })
}

fn fix_swapped_pairs(chars: &mut [PixelChar]) {
    let mut text: String = chars.iter().map(|item| item.ch.as_str()).collect();
    for (wrong, _correct) in SWAPPED_PAIRS {
        let wrong_chars: Vec<char> = wrong.chars().collect();
        if wrong_chars.len() != 2 {
            continue;
        }
        let current: Vec<char> = text.chars().collect();
        let Some(position) = current
            .windows(2)
            .position(|window| window == wrong_chars.as_slice())
        else {
            continue;
        };
        if position + 1 < chars.len() {
            let first = chars[position].ch.clone();
            let second = chars[position + 1].ch.clone();
            chars[position].ch = second;
            chars[position + 1].ch = first;
            text = chars.iter().map(|item| item.ch.as_str()).collect();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rgba_conversion_swaps_red_and_blue_and_rejects_short_buffers() {
        let image = BgrImage::from_rgba(2, 1, &[10, 20, 30, 255, 40, 50, 60, 255]).unwrap();
        assert_eq!(image.pixels, vec![30, 20, 10, 60, 50, 40]);
        assert!(matches!(
            BgrImage::from_rgba(2, 1, &[1, 2, 3, 4]),
            Err(OcrError::InvalidImage)
        ));
    }

    #[test]
    fn cropping_takes_the_requested_pixels_without_resizing() {
        let image = BgrImage {
            width: 3,
            height: 2,
            pixels: (0..18).collect(),
        };
        let crop = image.crop(vn_core::screen_translate::PixelRect {
            x: 1,
            y: 1,
            width: 2,
            height: 1,
        });
        assert_eq!(crop.width, 2);
        assert_eq!(crop.height, 1);
        assert_eq!(crop.pixels, vec![12, 13, 14, 15, 16, 17]);
    }

    #[test]
    fn resize_keeps_solid_colour_and_dimensions() {
        let image = BgrImage {
            width: 2,
            height: 2,
            pixels: vec![10, 20, 30, 10, 20, 30, 10, 20, 30, 10, 20, 30],
        };
        let resized = image.resize(4, 3);
        assert_eq!((resized.width, resized.height), (4, 3));
        assert_eq!(resized.pixels.len(), 4 * 3 * 3);
        assert!(resized.pixels.chunks(3).all(|pixel| pixel == [10, 20, 30]));
    }

    #[test]
    fn resize_handles_a_single_pixel_source() {
        let image = BgrImage {
            width: 1,
            height: 1,
            pixels: vec![1, 2, 3],
        };
        let resized = image.resize(2, 2);
        assert_eq!(resized.pixels, vec![1, 2, 3, 1, 2, 3, 1, 2, 3, 1, 2, 3]);
    }

    #[test]
    fn detection_preprocessing_pads_to_the_model_size_and_normalizes() {
        let image = BgrImage {
            width: 1920,
            height: 1080,
            pixels: [255, 0, 0].repeat(1920 * 1080),
        };
        let input = detection_input(&image);
        assert_eq!(input.tensor.len(), 3 * 544 * 960);
        let plane = 544 * 960;
        assert!((input.tensor[0] - 1.0).abs() < 1e-6);
        assert!(input.tensor[plane].abs() < 1e-6);
        assert!(input.tensor[2 * plane].abs() < 1e-6);
        assert_eq!(input.target_width, 1920);
        assert_eq!(input.target_height, 1088);
        // Rows below the 540-pixel scaled image are zero padding.
        assert!(input.tensor[540 * 960].abs() < 1e-6);
    }

    #[test]
    #[ignore = "needs local meikiocr models and VN_ASYIK_OCR_IMAGE"]
    fn real_ocr_reads_reference_image() {
        let dir = std::path::PathBuf::from(
            std::env::var("VN_ASYIK_OCR_MODELS").expect("set VN_ASYIK_OCR_MODELS"),
        );
        let image_path = std::env::var("VN_ASYIK_OCR_IMAGE").expect("set VN_ASYIK_OCR_IMAGE");
        let bytes = std::fs::read(&image_path).expect("read reference image");
        let image = BgrImage::from_encoded(&bytes).expect("decode reference image");
        let paths = ModelPaths::from_dir(&dir);
        let load_started = std::time::Instant::now();
        let mut engine = OcrEngine::load(&paths).expect("load models");
        println!(
            "load_ms={:.2}",
            load_started.elapsed().as_secs_f64() * 1000.0
        );
        let cold_started = std::time::Instant::now();
        let lines = engine
            .recognize_bgr(&image, CropRect::default())
            .expect("cold ocr");
        println!(
            "cold_ocr_ms={:.2}",
            cold_started.elapsed().as_secs_f64() * 1000.0
        );
        for line in &lines {
            println!(
                "LINE {} chars={} text={}",
                line.text,
                line.chars.len(),
                line.text
            );
        }
        let joined: String = lines
            .iter()
            .map(|line| line.text.as_str())
            .collect::<Vec<_>>()
            .join("\\n");
        assert!(joined.contains("ナルホド"), "got {joined}");
        assert!(joined.contains("小学校の学級裁判"), "got {joined}");
        let mut warm = Vec::new();
        for run in 0..5 {
            let started = std::time::Instant::now();
            let repeat = engine
                .recognize_bgr(&image, CropRect::default())
                .expect("warm ocr");
            let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
            warm.push(elapsed_ms);
            println!("warm_ocr_ms_{run}={elapsed_ms:.2} lines={}", repeat.len());
        }
        warm.sort_by(f64::total_cmp);
        println!("median_ocr_ms={:.2}", warm[warm.len() / 2]);
    }

    #[test]
    fn candidate_nms_keeps_one_char_and_orders_left_to_right() {
        let candidates = vec![
            Candidate {
                ch: 'あ',
                bbox: [10, 0, 20, 10],
                conf: 0.5,
                interval_start: 10.0,
                interval_end: 20.0,
            },
            Candidate {
                ch: 'あ',
                bbox: [11, 0, 19, 10],
                conf: 0.9,
                interval_start: 11.0,
                interval_end: 19.0,
            },
            Candidate {
                ch: 'い',
                bbox: [30, 0, 40, 10],
                conf: 0.8,
                interval_start: 30.0,
                interval_end: 40.0,
            },
        ];
        let line = finalize_line(
            0,
            candidates,
            PixelBox {
                x1: 0,
                y1: 0,
                x2: 100,
                y2: 20,
            },
            false,
        )
        .unwrap();
        assert_eq!(line.text, "あい");
        assert_eq!(line.chars.len(), 2);
        assert_eq!(line.chars[0].bbox, [11, 0, 19, 10]);
        assert!(!line.vertical);
    }
}
