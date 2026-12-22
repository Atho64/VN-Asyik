//! Pure auto-mode gating, downsampled visual diff, OCR settle confirmation,
//! session deduplication, cooldown, and token/request budget enforcement.

use std::collections::VecDeque;

use super::CropRect;

/// Downsampled grid width and height inside the crop region.
const GRID_W: u32 = 64;
const GRID_H: u32 = 24;
/// Normalized luma mean-absolute-difference threshold (`~12.75 / 255`).
///
/// Raised from `0.03` so a subtle background glow/pulse across the crop no
/// longer counts as a text change on its own.
pub const DEFAULT_VISUAL_DIFF_THRESHOLD: f32 = 0.05;
/// Per-sample intensity delta treated as a high-contrast text/stroke change.
const STRONG_PIXEL_DELTA: u8 = 24;
/// Fraction of grid points with high-contrast delta that flags visual change.
///
/// `0.008` of 64x24 samples is ~12 samples. The previous `0.004` (~7 samples)
/// let a small cursor, caret blink or particle reset the settle timer; a real
/// short text change still clears this bar.
const STRONG_CHANGE_RATIO: f32 = 0.008;
const MAX_ATTEMPTS_PER_CHANGE: u8 = 8;
const MAX_CACHE_ENTRIES: usize = 128;

/// Samples per cell edge for the block-averaged luma signature.
const LUMA_BLOCK: u32 = 4;

/// Downsample an RGBA frame's crop region into a `64x24` luma signature.
///
/// Each grid cell averages a `LUMA_BLOCK x LUMA_BLOCK` sample pattern across
/// the cell instead of reading one pixel. Single-pixel sampling made a full
/// line of dialogue look like a handful of random hits, so thresholds tuned
/// to ignore cursors also missed real text changes.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn sample_crop_luma(width: u32, height: u32, rgba: &[u8], crop: CropRect) -> Option<Vec<u8>> {
    let expected_len = usize::try_from(width)
        .ok()?
        .checked_mul(usize::try_from(height).ok()?)?
        .checked_mul(4)?;
    if rgba.len() < expected_len {
        return None;
    }
    let rect = crop.pixel_rect(width, height).ok()?;
    let rect_right = (rect.x + rect.width).min(width);
    let rect_bottom = (rect.y + rect.height).min(height);
    let mut out = Vec::with_capacity((GRID_W * GRID_H) as usize);
    for gy in 0..GRID_H {
        let cy0 = rect.y + (gy * rect.height) / GRID_H;
        let cy1 = (rect.y + ((gy + 1) * rect.height) / GRID_H)
            .max(cy0 + 1)
            .min(rect_bottom);
        let cy0 = cy0.min(height - 1);
        let cy1 = cy1.max(cy0 + 1).min(height);
        let span_y = cy1 - cy0;
        for gx in 0..GRID_W {
            let cx0 = rect.x + (gx * rect.width) / GRID_W;
            let cx1 = (rect.x + ((gx + 1) * rect.width) / GRID_W)
                .max(cx0 + 1)
                .min(rect_right);
            let cx0 = cx0.min(width - 1);
            let cx1 = cx1.max(cx0 + 1).min(width);
            let span_x = cx1 - cx0;
            let mut sum: u32 = 0;
            let mut count: u32 = 0;
            for sy in 0..LUMA_BLOCK {
                let py = (cy0 + (sy * span_y) / LUMA_BLOCK).min(cy1 - 1);
                for sx in 0..LUMA_BLOCK {
                    let px = (cx0 + (sx * span_x) / LUMA_BLOCK).min(cx1 - 1);
                    let idx = ((py as usize) * (width as usize) + (px as usize)) * 4;
                    let r = u32::from(rgba[idx]);
                    let g = u32::from(rgba[idx + 1]);
                    let b = u32::from(rgba[idx + 2]);
                    sum += (r * 77 + g * 150 + b * 29) >> 8;
                    count += 1;
                }
            }
            #[allow(clippy::cast_possible_truncation)]
            out.push((sum / count.max(1)) as u8);
        }
    }
    Some(out)
}

/// Normalized mean absolute luma difference (`0.0..=1.0`) between two signatures.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn luma_diff(a: &[u8], b: &[u8]) -> f32 {
    if a.len() != b.len() || a.is_empty() {
        return 1.0;
    }
    let total: u64 = a
        .iter()
        .zip(b.iter())
        .map(|(&x, &y)| u64::from(x.abs_diff(y)))
        .sum();
    (total as f32) / ((a.len() as f32) * 255.0)
}

/// Fraction of luma samples (`0.0..=1.0`) whose delta meets `STRONG_PIXEL_DELTA`.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn strong_change_ratio(a: &[u8], b: &[u8]) -> f32 {
    if a.len() != b.len() || a.is_empty() {
        return 1.0;
    }
    let changed = a
        .iter()
        .zip(b.iter())
        .filter(|&(&x, &y)| x.abs_diff(y) >= STRONG_PIXEL_DELTA)
        .count();
    (changed as f32) / (a.len() as f32)
}

/// Whether two luma signatures differ enough to count as a visual change.
///
/// A change needs either a meaningful number of high-contrast samples (text
/// strokes changing) or a broad brightness shift across the crop. Small moving
/// objects and subtle background shimmer stay below both bars.
#[must_use]
pub fn visual_change_exceeded(a: &[u8], b: &[u8]) -> bool {
    strong_change_ratio(a, b) >= STRONG_CHANGE_RATIO
        || luma_diff(a, b) > DEFAULT_VISUAL_DIFF_THRESHOLD
}

/// Budget & timing policy for auto mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AutoPolicy {
    pub settle_ms: u64,
    pub min_cooldown_ms: u64,
    pub max_requests: u32,
    pub max_tokens: u64,
    pub required_ocr_matches: u8,
}

impl Default for AutoPolicy {
    fn default() -> Self {
        Self {
            settle_ms: 700,
            min_cooldown_ms: 2000,
            max_requests: 60,
            max_tokens: 50_000,
            required_ocr_matches: 2,
        }
    }
}

/// Decision after checking a new frame's visual signature.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameCheck {
    /// Visuals just changed or have not settled long enough yet.
    WaitingSettle,
    /// Visuals settled; run local OCR to inspect text.
    RunOcr,
}

/// Normalise OCR text for the auto-mode duplicate cache: line wrapping and
/// spacing jitter from two OCR passes of the same line must share one key.
fn cache_text(text: &str) -> String {
    text.chars().filter(|ch| !ch.is_whitespace()).collect()
}

/// Decision after local OCR returns text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OcrDecision {
    /// Text is empty or has not matched enough consecutive settled checks yet.
    WaitConfirm,
    /// Same text was already processed for this game/mode/language in this session.
    Duplicate,
    /// Cooldown between AI requests is still active.
    Cooldown,
    /// Session request or token cap has been reached.
    BudgetReached,
    /// Approved to run translation/enrichment and update overlay.
    Trigger,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct CacheKey {
    game_id: String,
    text: String,
    target_language: String,
    use_ai: bool,
}

/// Pure auto-mode coordinator.
#[derive(Debug, Default)]
pub struct AutoGuard {
    game_id: Option<String>,
    last_luma: Option<Vec<u8>>,
    /// First sighting of a frame that differs from `last_luma`. A change is
    /// accepted only once the next observation still matches this candidate,
    /// so continuous animation never resets settle or triggers OCR.
    pending_luma: Option<Vec<u8>>,
    /// Timestamp of the candidate's first sighting; settle counts from here so
    /// a persistent text change keeps the same OCR latency as before.
    pending_since_ms: Option<i64>,
    changed_at_ms: Option<i64>,
    settled_done: bool,
    attempts_since_change: u8,
    pending_text: Option<String>,
    confirm_count: u8,
    last_ai_at_ms: Option<i64>,
    cache: VecDeque<CacheKey>,
}

impl AutoGuard {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Clear transient tracking when the active game changes or auto mode stops.
    pub fn reset_active(&mut self, game_id: Option<&str>) {
        let changed = self.game_id.as_deref() != game_id;
        if changed {
            self.game_id = game_id.map(str::to_owned);
            self.last_luma = None;
            self.pending_luma = None;
            self.pending_since_ms = None;
            self.changed_at_ms = None;
            self.settled_done = false;
            self.attempts_since_change = 0;
            self.pending_text = None;
            self.confirm_count = 0;
        }
    }

    fn accept_change(&mut self, signature: Vec<u8>, first_seen_ms: i64) {
        self.last_luma = Some(signature);
        self.pending_luma = None;
        self.pending_since_ms = None;
        self.changed_at_ms = Some(first_seen_ms);
        self.settled_done = false;
        self.attempts_since_change = 0;
        self.pending_text = None;
        self.confirm_count = 0;
    }

    /// Inspect a new crop luma signature and decide whether to run local OCR.
    ///
    /// A frame that differs from the last accepted scene is held as a candidate
    /// and only accepted when the next observation still matches it. Moving
    /// cursors, blinking effects and continuous background animation therefore
    /// never reset the settle timer; a persistent text change confirms on the
    /// next tick with its settle clock starting at first sighting.
    pub fn observe_luma(
        &mut self,
        game_id: &str,
        signature: Vec<u8>,
        now_ms: i64,
        policy: AutoPolicy,
    ) -> FrameCheck {
        self.reset_active(Some(game_id));
        let Some(prev) = self.last_luma.as_ref() else {
            self.accept_change(signature, now_ms);
            return FrameCheck::WaitingSettle;
        };
        if visual_change_exceeded(prev, &signature) {
            let candidate_matches = self
                .pending_luma
                .as_ref()
                .is_some_and(|pending| !visual_change_exceeded(pending, &signature));
            if candidate_matches {
                // Confirmed: accept the new scene and fall through to the
                // settle check, whose clock starts at the first sighting.
                let first_seen = self.pending_since_ms.unwrap_or(now_ms);
                self.accept_change(signature, first_seen);
            } else {
                self.pending_luma = Some(signature);
                self.pending_since_ms = Some(now_ms);
                return FrameCheck::WaitingSettle;
            }
        } else {
            // Matches the last accepted scene: any pending candidate was transient.
            self.pending_luma = None;
            self.pending_since_ms = None;
        }
        let Some(changed_at) = self.changed_at_ms else {
            return FrameCheck::WaitingSettle;
        };
        let elapsed = u64::try_from(now_ms.saturating_sub(changed_at)).unwrap_or(0);
        if self.settled_done
            || self.attempts_since_change >= MAX_ATTEMPTS_PER_CHANGE
            || elapsed < policy.settle_ms
        {
            return FrameCheck::WaitingSettle;
        }
        FrameCheck::RunOcr
    }

    /// Evaluate OCR text against stability confirmation, dedup cache, cooldown, and budget.
    #[allow(clippy::too_many_arguments)]
    pub fn observe_ocr(
        &mut self,
        game_id: &str,
        text: &str,
        target_language: &str,
        use_ai: bool,
        now_ms: i64,
        session_requests: u32,
        session_tokens: u64,
        policy: AutoPolicy,
    ) -> OcrDecision {
        self.reset_active(Some(game_id));
        let normalized = cache_text(text);
        if normalized.is_empty() {
            self.attempts_since_change = self.attempts_since_change.saturating_add(1);
            self.pending_text = None;
            self.confirm_count = 0;
            return OcrDecision::WaitConfirm;
        }
        if self.pending_text.as_deref() == Some(normalized.as_str()) {
            self.confirm_count = self.confirm_count.saturating_add(1);
        } else {
            self.pending_text = Some(normalized.clone());
            self.confirm_count = 1;
            self.attempts_since_change = 1;
        }
        if self.confirm_count < policy.required_ocr_matches.max(1) {
            self.attempts_since_change = self.attempts_since_change.saturating_add(1);
            return OcrDecision::WaitConfirm;
        }

        let key = CacheKey {
            game_id: game_id.to_owned(),
            text: normalized,
            target_language: target_language.to_owned(),
            use_ai,
        };
        if self.cache.contains(&key) {
            self.settled_done = true;
            return OcrDecision::Duplicate;
        }

        if use_ai {
            if (policy.max_requests > 0 && session_requests >= policy.max_requests)
                || (policy.max_tokens > 0 && session_tokens >= policy.max_tokens)
            {
                self.settled_done = true;
                return OcrDecision::BudgetReached;
            }
            if let Some(last_ai) = self.last_ai_at_ms {
                let since = u64::try_from(now_ms.saturating_sub(last_ai)).unwrap_or(0);
                if since < policy.min_cooldown_ms {
                    return OcrDecision::Cooldown;
                }
            }
        }

        self.settled_done = true;
        OcrDecision::Trigger
    }

    /// Mark that an analysis for `(game_id, text, target_language, use_ai)` completed.
    pub fn record_dispatched(
        &mut self,
        game_id: &str,
        text: &str,
        target_language: &str,
        use_ai: bool,
        now_ms: i64,
    ) {
        let normalized = cache_text(text);
        if normalized.is_empty() {
            return;
        }
        if use_ai {
            self.last_ai_at_ms = Some(now_ms);
        }
        let key = CacheKey {
            game_id: game_id.to_owned(),
            text: normalized,
            target_language: target_language.to_owned(),
            use_ai,
        };
        if !self.cache.contains(&key) {
            if self.cache.len() >= MAX_CACHE_ENTRIES {
                self.cache.pop_front();
            }
            self.cache.push_back(key);
        }
    }

    /// Clear session dedup cache (e.g. when feature is disabled).
    pub fn clear_all(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid_sig(value: u8) -> Vec<u8> {
        vec![value; (GRID_W * GRID_H) as usize]
    }

    #[test]
    fn waits_for_settle_and_two_matching_ocr_reads() {
        let mut guard = AutoGuard::new();
        let policy = AutoPolicy::default();

        // t=0: initial visual -> WaitingSettle
        assert_eq!(
            guard.observe_luma("g1", solid_sig(20), 0, policy),
            FrameCheck::WaitingSettle
        );
        // t=400: unchanged, not settled yet (< 700ms)
        assert_eq!(
            guard.observe_luma("g1", solid_sig(20), 400, policy),
            FrameCheck::WaitingSettle
        );
        // t=800: settled -> RunOcr
        assert_eq!(
            guard.observe_luma("g1", solid_sig(20), 800, policy),
            FrameCheck::RunOcr
        );
        // First OCR read: still animating ("今")
        assert_eq!(
            guard.observe_ocr("g1", "今", "id", true, 800, 0, 0, policy),
            OcrDecision::WaitConfirm
        );
        // Next OCR read: text grew ("今日は") -> count resets to 1
        assert_eq!(
            guard.observe_luma("g1", solid_sig(20), 1200, policy),
            FrameCheck::RunOcr
        );
        assert_eq!(
            guard.observe_ocr("g1", "今日は", "id", true, 1200, 0, 0, policy),
            OcrDecision::WaitConfirm
        );
        // Wait: if text kept growing to "今日はいい", still count 1; only 2 identical reads trigger!
        // Reset visual to test 2 matching reads cleanly:
        assert_eq!(
            guard.observe_luma("g1", solid_sig(80), 1600, policy),
            FrameCheck::WaitingSettle
        );
        assert_eq!(
            guard.observe_luma("g1", solid_sig(80), 2400, policy),
            FrameCheck::RunOcr
        );
        assert_eq!(
            guard.observe_ocr("g1", "今日は", "id", true, 2400, 0, 0, policy),
            OcrDecision::WaitConfirm
        );
        assert_eq!(
            guard.observe_luma("g1", solid_sig(80), 2800, policy),
            FrameCheck::RunOcr
        );
        assert_eq!(
            guard.observe_ocr("g1", "今日は", "id", true, 2800, 0, 0, policy),
            OcrDecision::Trigger
        );
        guard.record_dispatched("g1", "今日は", "id", true, 2800);

        // Same dialog after visual flicker is deduplicated
        assert_eq!(
            guard.observe_luma("g1", solid_sig(120), 3000, policy),
            FrameCheck::WaitingSettle
        );
        assert_eq!(
            guard.observe_luma("g1", solid_sig(120), 3800, policy),
            FrameCheck::RunOcr
        );
        assert_eq!(
            guard.observe_ocr("g1", "今日は", "id", true, 3800, 1, 100, policy),
            OcrDecision::WaitConfirm
        );
        assert_eq!(
            guard.observe_luma("g1", solid_sig(120), 4200, policy),
            FrameCheck::RunOcr
        );
        assert_eq!(
            guard.observe_ocr("g1", "今日は", "id", true, 4200, 1, 100, policy),
            OcrDecision::Duplicate
        );
    }

    #[test]
    fn enforces_cooldown_and_budget_and_game_switch_reset() {
        let mut guard = AutoGuard::new();
        let policy = AutoPolicy {
            settle_ms: 500,
            min_cooldown_ms: 2000,
            max_requests: 2,
            max_tokens: 1000,
            required_ocr_matches: 1,
        };
        guard.record_dispatched("g1", "A", "id", true, 1000);

        // t=1800 -> cooldown active (< 2000ms since 1000)
        assert_eq!(
            guard.observe_luma("g1", solid_sig(10), 1100, policy),
            FrameCheck::WaitingSettle
        );
        assert_eq!(
            guard.observe_luma("g1", solid_sig(10), 1800, policy),
            FrameCheck::RunOcr
        );
        assert_eq!(
            guard.observe_ocr("g1", "B", "id", true, 1800, 1, 100, policy),
            OcrDecision::Cooldown
        );

        // Switching game resets active state
        assert_eq!(
            guard.observe_luma("g2", solid_sig(10), 2000, policy),
            FrameCheck::WaitingSettle
        );
        assert_eq!(
            guard.observe_luma("g2", solid_sig(10), 3500, policy),
            FrameCheck::RunOcr
        );
        assert_eq!(
            guard.observe_ocr("g2", "B", "id", true, 3500, 2, 100, policy),
            OcrDecision::BudgetReached
        );
        assert_eq!(
            guard.observe_ocr("g2", "B", "id", true, 3500, 1, 1000, policy),
            OcrDecision::BudgetReached
        );
        // Offline-only (use_ai = false) bypasses AI budget/cooldown
        assert_eq!(
            guard.observe_ocr("g2", "B", "id", false, 3500, 2, 1000, policy),
            OcrDecision::Trigger
        );
    }

    #[test]
    fn sample_crop_luma_detects_change() {
        let frame_a = vec![10_u8; 40 * 20 * 4];
        let frame_b = vec![200_u8; 40 * 20 * 4];
        let crop = CropRect::default();
        let sig_a = sample_crop_luma(40, 20, &frame_a, crop).expect("sig a");
        let sig_b = sample_crop_luma(40, 20, &frame_b, crop).expect("sig b");
        assert!(luma_diff(&sig_a, &sig_a) < 1e-6);
        assert!(luma_diff(&sig_a, &sig_b) > 0.5);
    }

    #[test]
    fn high_contrast_small_text_change_triggers_without_full_box_shift() {
        let mut guard = AutoGuard::new();
        let policy = AutoPolicy::default();
        let base = solid_sig(20);
        assert_eq!(
            guard.observe_luma("g1", base, 0, policy),
            FrameCheck::WaitingSettle
        );
        assert_eq!(
            guard.observe_luma("g1", solid_sig(20), 800, policy),
            FrameCheck::RunOcr
        );

        // Simulate a short 2-3 character white stroke change: 16 high-contrast
        // samples on a dark box (>= 0.8% of the 64x24 grid).
        let mut small_text = solid_sig(20);
        for pixel in small_text.iter_mut().take(16) {
            *pixel = 230;
        }
        // First sighting: held as a candidate until the next observation matches.
        assert_eq!(
            guard.observe_luma("g1", small_text.clone(), 1000, policy),
            FrameCheck::WaitingSettle
        );
        // Next tick confirms; settle counts from the first sighting (1000).
        assert_eq!(
            guard.observe_luma("g1", small_text.clone(), 1400, policy),
            FrameCheck::WaitingSettle
        );
        assert_eq!(
            guard.observe_luma("g1", small_text, 1800, policy),
            FrameCheck::RunOcr
        );
    }

    #[test]
    fn small_cursor_or_caret_motion_below_threshold_does_not_reset_settle() {
        let mut guard = AutoGuard::new();
        let policy = AutoPolicy::default();
        assert_eq!(
            guard.observe_luma("g1", solid_sig(40), 0, policy),
            FrameCheck::WaitingSettle
        );
        // A small cursor/caret covers 8 high-contrast samples (0.52%) plus a
        // faint background shimmer (+5 luma everywhere): mean diff ~0.022.
        // Both are below the raised thresholds, so this is not a text change.
        let mut cursor = solid_sig(45);
        for pixel in cursor.iter_mut().take(8) {
            *pixel = 220;
        }
        assert!(!visual_change_exceeded(&solid_sig(40), &cursor));
        assert_eq!(
            guard.observe_luma("g1", cursor.clone(), 300, policy),
            FrameCheck::WaitingSettle
        );
        // The settle clock from t=0 is intact, so OCR runs at t=800 as usual.
        assert_eq!(
            guard.observe_luma("g1", cursor, 800, policy),
            FrameCheck::RunOcr
        );
    }

    #[test]
    fn single_transient_frame_does_not_reset_a_settled_scene() {
        let mut guard = AutoGuard::new();
        let policy = AutoPolicy::default();
        let base = solid_sig(20);
        assert_eq!(
            guard.observe_luma("g1", base.clone(), 0, policy),
            FrameCheck::WaitingSettle
        );
        assert_eq!(
            guard.observe_luma("g1", base.clone(), 800, policy),
            FrameCheck::RunOcr
        );
        assert_eq!(
            guard.observe_ocr("g1", "今日は", "id", true, 800, 0, 0, policy),
            OcrDecision::WaitConfirm
        );
        assert_eq!(
            guard.observe_luma("g1", base.clone(), 1200, policy),
            FrameCheck::RunOcr
        );
        assert_eq!(
            guard.observe_ocr("g1", "今日は", "id", true, 1200, 0, 0, policy),
            OcrDecision::Trigger
        );
        guard.record_dispatched("g1", "今日は", "id", true, 1200);

        // A one-frame flash (e.g. an effect) is only a candidate...
        assert_eq!(
            guard.observe_luma("g1", solid_sig(220), 1600, policy),
            FrameCheck::WaitingSettle
        );
        // ...and the original scene returning discards it without re-running OCR.
        assert_eq!(
            guard.observe_luma("g1", base.clone(), 2000, policy),
            FrameCheck::WaitingSettle
        );
        assert_eq!(
            guard.observe_luma("g1", base, 2800, policy),
            FrameCheck::WaitingSettle
        );
    }

    #[test]
    fn persistent_change_confirms_on_next_tick_and_keeps_ocr_latency() {
        let mut guard = AutoGuard::new();
        let policy = AutoPolicy::default();
        let old_scene = solid_sig(20);
        assert_eq!(
            guard.observe_luma("g1", old_scene.clone(), 0, policy),
            FrameCheck::WaitingSettle
        );
        assert_eq!(
            guard.observe_luma("g1", old_scene.clone(), 800, policy),
            FrameCheck::RunOcr
        );
        assert_eq!(
            guard.observe_ocr("g1", "最初", "id", true, 800, 0, 0, policy),
            OcrDecision::WaitConfirm
        );
        assert_eq!(
            guard.observe_luma("g1", old_scene, 1200, policy),
            FrameCheck::RunOcr
        );
        assert_eq!(
            guard.observe_ocr("g1", "最初", "id", true, 1200, 0, 0, policy),
            OcrDecision::Trigger
        );
        guard.record_dispatched("g1", "最初", "id", true, 1200);

        // A large new dialogue line appears at t=1600.
        let new_scene = solid_sig(200);
        assert_eq!(
            guard.observe_luma("g1", new_scene.clone(), 1600, policy),
            FrameCheck::WaitingSettle
        );
        // Confirmed at the next tick; settle counts from first sighting (1600),
        // so OCR runs at 2400 exactly as it did before the stability check.
        assert_eq!(
            guard.observe_luma("g1", new_scene.clone(), 2000, policy),
            FrameCheck::WaitingSettle
        );
        assert_eq!(
            guard.observe_luma("g1", new_scene, 2400, policy),
            FrameCheck::RunOcr
        );
    }

    #[test]
    fn continuous_alternating_animation_never_triggers_ocr() {
        let mut guard = AutoGuard::new();
        let policy = AutoPolicy::default();
        assert_eq!(
            guard.observe_luma("g1", solid_sig(20), 0, policy),
            FrameCheck::WaitingSettle
        );
        assert_eq!(
            guard.observe_luma("g1", solid_sig(20), 800, policy),
            FrameCheck::RunOcr
        );
        assert_eq!(
            guard.observe_ocr("g1", "A", "id", false, 800, 0, 0, policy),
            OcrDecision::WaitConfirm
        );
        // Animated background alternates between two very different frames
        // every 400 ms: no candidate is ever observed twice in a row.
        for (tick, value) in [60_u8, 180, 60, 180, 60, 180, 60].into_iter().enumerate() {
            let now = 1200 + i64::try_from(tick).expect("tick") * 400;
            assert_eq!(
                guard.observe_luma("g1", solid_sig(value), now, policy),
                FrameCheck::WaitingSettle,
                "tick {tick} must not run OCR"
            );
        }
    }

    #[test]
    fn tiny_flicker_and_subtle_shimmer_do_not_reset_settle() {
        let mut guard = AutoGuard::new();
        let policy = AutoPolicy::default();
        assert_eq!(
            guard.observe_luma("g1", solid_sig(40), 0, policy),
            FrameCheck::WaitingSettle
        );
        // Subtle <16 background shimmer across box + 2 high-contrast cursor points (< 0.4%)
        let mut shimmer = solid_sig(45);
        shimmer[0] = 220;
        shimmer[1] = 220;
        assert_eq!(
            guard.observe_luma("g1", shimmer, 800, policy),
            FrameCheck::RunOcr
        );
    }

    #[test]
    fn typewriter_growth_confirms_without_lockout_and_cooldown_recovers() {
        let mut guard = AutoGuard::new();
        let policy = AutoPolicy {
            settle_ms: 500,
            min_cooldown_ms: 2000,
            max_requests: 10,
            max_tokens: 10_000,
            required_ocr_matches: 2,
        };
        guard.record_dispatched("g1", "最初", "id", true, 100);

        assert_eq!(
            guard.observe_luma("g1", solid_sig(10), 200, policy),
            FrameCheck::WaitingSettle
        );
        // Settled, typewriter reads "今" -> "今日は" -> "今日は" (still within same visual settle)
        assert_eq!(
            guard.observe_luma("g1", solid_sig(10), 800, policy),
            FrameCheck::RunOcr
        );
        assert_eq!(
            guard.observe_ocr("g1", "今", "id", true, 800, 1, 50, policy),
            OcrDecision::WaitConfirm
        );
        assert_eq!(
            guard.observe_luma("g1", solid_sig(10), 1100, policy),
            FrameCheck::RunOcr
        );
        assert_eq!(
            guard.observe_ocr("g1", "今日は", "id", true, 1100, 1, 50, policy),
            OcrDecision::WaitConfirm
        );
        // Cooldown is still active at t=1400 (< 2100), so it returns Cooldown without locking out
        assert_eq!(
            guard.observe_luma("g1", solid_sig(10), 1400, policy),
            FrameCheck::RunOcr
        );
        assert_eq!(
            guard.observe_ocr("g1", "今日は", "id", true, 1400, 1, 50, policy),
            OcrDecision::Cooldown
        );
        // Once cooldown expires at t=2200, next tick runs OCR and triggers immediately
        assert_eq!(
            guard.observe_luma("g1", solid_sig(10), 2200, policy),
            FrameCheck::RunOcr
        );
        assert_eq!(
            guard.observe_ocr("g1", "今日は", "id", true, 2200, 1, 50, policy),
            OcrDecision::Trigger
        );
        // After trigger, settled_done blocks redundant OCR until visuals change again
        assert_eq!(
            guard.observe_luma("g1", solid_sig(10), 2600, policy),
            FrameCheck::WaitingSettle
        );
    }

    fn solid_frame(width: u32, height: u32, value: u8) -> Vec<u8> {
        let mut rgba = vec![255_u8; (width * height * 4) as usize];
        for chunk in rgba.as_chunks_mut::<4>().0 {
            chunk[0] = value;
            chunk[1] = value;
            chunk[2] = value;
        }
        rgba
    }

    fn fill_frame_rect(rgba: &mut [u8], width: u32, x: u32, y: u32, w: u32, h: u32, value: u8) {
        for py in y..(y + h) {
            for px in x..(x + w) {
                let idx = ((py * width + px) * 4) as usize;
                rgba[idx] = value;
                rgba[idx + 1] = value;
                rgba[idx + 2] = value;
            }
        }
    }

    #[test]
    fn averaged_crop_luma_detects_text_line_and_ignores_small_cursor() {
        let (width, height) = (640, 360);
        let crop = CropRect::default();
        let base = solid_frame(width, height, 24);
        let sig_base = sample_crop_luma(width, height, &base, crop).expect("base");

        // Three short glyphs (roughly 14x27 px each) on a dark dialogue box.
        let mut text = base.clone();
        for glyph in 0..3_u32 {
            let gx = 80 + glyph * 18;
            for row in [0_u32, 12, 24] {
                fill_frame_rect(&mut text, width, gx, 240 + row, 14, 3, 235);
            }
            fill_frame_rect(&mut text, width, gx + 5, 240, 4, 27, 235);
        }
        let sig_text = sample_crop_luma(width, height, &text, crop).expect("text");
        assert!(
            visual_change_exceeded(&sig_base, &sig_text),
            "short dialogue line must trigger: strong={} diff={}",
            strong_change_ratio(&sig_base, &sig_text),
            luma_diff(&sig_base, &sig_text)
        );

        // A tiny cursor/caret is averaged into at most a couple of cells, below
        // both thresholds.
        let mut cursor = base.clone();
        fill_frame_rect(&mut cursor, width, 300, 250, 3, 8, 235);
        let sig_cursor = sample_crop_luma(width, height, &cursor, crop).expect("cursor");
        assert!(
            !visual_change_exceeded(&sig_base, &sig_cursor),
            "cursor must stay below thresholds: strong={} diff={}",
            strong_change_ratio(&sig_base, &sig_cursor),
            luma_diff(&sig_base, &sig_cursor)
        );
    }

    #[test]
    fn ocr_dedupe_ignores_whitespace_and_line_wrap_jitter() {
        let mut guard = AutoGuard::new();
        let policy = AutoPolicy {
            settle_ms: 700,
            min_cooldown_ms: 0,
            max_requests: 0,
            max_tokens: 0,
            required_ocr_matches: 1,
        };
        assert_eq!(
            guard.observe_ocr("g1", "今日は いい天気", "id", false, 1_000, 0, 0, policy),
            OcrDecision::Trigger
        );
        guard.record_dispatched("g1", "今日は いい天気", "id", false, 1_000);
        assert_eq!(
            guard.observe_ocr("g1", "今日は\nいい天気", "id", false, 1_400, 0, 0, policy),
            OcrDecision::Duplicate
        );
    }
}
