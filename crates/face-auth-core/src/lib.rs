pub mod capture;
pub mod config;
pub mod detector;
pub mod error;
pub mod i18n;
pub mod inference;
pub mod preprocess;
pub mod storage;
pub mod user;
pub mod verify;

pub use crate::capture::Camera;
pub use crate::config::FaceAuthConfig;
use crate::detector::{assess_frame, FaceDetector, FrameQuality};
use crate::error::FaceAuthError;
use crate::inference::FaceEncoder;
use crate::storage::EmbeddingStore;
use crate::verify::verify_embedding;
use anyhow::Result;
use std::time::{Duration, Instant};

/// Events emitted during a face authentication scan window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanEvent {
    /// A capture error or non-matching face occurred.
    AttemptFailed { attempt: u32, max_attempts: u32 },
}

/// Progress sink for callers that want to display scan feedback.
pub type ScanEventFn<'a> = &'a mut dyn FnMut(ScanEvent);

/// Progress reporting for the interactive enrolment paths.
///
/// The library never writes to stdout itself — `face-auth` runs under
/// `pam_exec`, where stray output lands on the user's terminal on every
/// `sudo`. Callers that *are* interactive supply a sink.
pub type ProgressFn<'a> = &'a mut dyn FnMut(EnrollProgress);

#[derive(Debug, Clone)]
pub enum EnrollProgress {
    Capturing { captured: usize, wanted: usize, attempt: usize },
    NoContent,
    NoFace,
    Captured { captured: usize, wanted: usize },
}

pub struct FaceAuth {
    config: FaceAuthConfig,
    encoder: FaceEncoder,
    detector: FaceDetector,
}

impl FaceAuth {
    pub fn new(config: FaceAuthConfig) -> Result<Self> {
        config.validate()?;
        let encoder = FaceEncoder::new(&config.model_path())?;
        let detector = FaceDetector::new(&config.detector_model_path(), config.detector_threshold())?;
        Ok(Self { config, encoder, detector })
    }

    pub fn config(&self) -> &FaceAuthConfig {
        &self.config
    }

    /// Single-shot verification. Used by the settings GUI's test button; the
    /// PAM path uses [`FaceAuth::authenticate_scan`].
    pub fn authenticate_once(&mut self, user: &str) -> Result<bool> {
        let t0 = Instant::now();
        let store = EmbeddingStore::load(user, &self.config.embeddings_dir())?;
        tracing::debug!(elapsed = ?t0.elapsed(), "store loaded");

        let t1 = Instant::now();
        let frame = crate::capture::capture_ir_frame(
            &self.config.device(),
            self.config.capture_timeout_ms(),
        )?;
        tracing::debug!(elapsed = ?t1.elapsed(), "frame captured");

        let quality = assess_frame(&frame);
        if quality != FrameQuality::Ok {
            tracing::debug!(%quality, "frame rejected before inference");
            return Err(FaceAuthError::NoFaceDetected.into());
        }

        let mut frame = frame;
        crate::preprocess::histogram_equalize(&mut frame);

        if !self.detector.detect(&frame)? {
            return Err(FaceAuthError::NoFaceDetected.into());
        }

        let input = crate::preprocess::preprocess_ir_frame(&frame)?;
        let embedding = self.encoder.encode(input.view())?;
        tracing::debug!(elapsed = ?t0.elapsed(), "authenticate_once complete");

        verify_embedding(&embedding, &store, self.config.threshold())
    }

    /// Keep capturing until a frame matches, `max_attempts` is reached, or the
    /// scan window closes.
    pub fn authenticate_scan(
        &mut self,
        user: &str,
        duration_ms: u64,
        interval_ms: u64,
    ) -> Result<bool> {
        let max_attempts = self.config.max_attempts();
        self.authenticate_scan_with_events(
            user,
            duration_ms,
            interval_ms,
            max_attempts,
            &mut |_| {},
        )
    }

    /// Like [`FaceAuth::authenticate_scan`], reporting failed attempts via
    /// `on_event` so interactive callers (such as `sudo` on a TTY) can update
    /// the user prompt cleanly.
    pub fn authenticate_scan_with_events(
        &mut self,
        user: &str,
        duration_ms: u64,
        interval_ms: u64,
        max_attempts: u32,
        on_event: ScanEventFn<'_>,
    ) -> Result<bool> {
        self.authenticate_scan_cancellable(
            user,
            duration_ms,
            interval_ms,
            max_attempts,
            on_event,
            &|| false,
        )
    }

    /// Like [`FaceAuth::authenticate_scan_with_events`], also polling
    /// `is_cancelled` between frames so interactive desktop dialogs (e.g. a
    /// GNOME "Use Password" button) can abort scanning immediately.
    pub fn authenticate_scan_cancellable(
        &mut self,
        user: &str,
        duration_ms: u64,
        interval_ms: u64,
        max_attempts: u32,
        on_event: ScanEventFn<'_>,
        is_cancelled: &dyn Fn() -> bool,
    ) -> Result<bool> {
        let t0 = Instant::now();
        let store = EmbeddingStore::load(user, &self.config.embeddings_dir())?;
        tracing::debug!(elapsed = ?t0.elapsed(), "store loaded");

        let mut cam = Camera::open(&self.config.device())?;
        tracing::debug!(elapsed = ?t0.elapsed(), "camera open");

        let max_attempts = max_attempts.max(1);
        let attempt_window = attempt_window_duration(duration_ms, max_attempts);
        let scan_start = Instant::now();
        let deadline = scan_start + Duration::from_millis(duration_ms);
        let mut attempt_start = scan_start;
        let mut frame_num: usize = 0;
        let mut failed_attempts: u32 = 0;
        let mut consecutive_errors = 0u32;
        let mut last_reject: Option<FrameQuality> = None;

        // Wait out the remainder of the interval without overrunning the window.
        let nap = |deadline: Instant| {
            let sleep =
                Duration::from_millis(interval_ms).min(deadline.saturating_duration_since(Instant::now()));
            if !sleep.is_zero() {
                std::thread::sleep(sleep);
            }
        };

        // Advance the logical attempt counter at most once per `attempt_window`
        // so a fast camera/CPU cannot burn all 5 attempts in ~300ms while the
        // user is still turning to face the sensor.
        let mut advance_attempt_if_elapsed = |attempt_start: &mut Instant,
                                              failed_attempts: &mut u32|
         -> bool {
            if attempt_start.elapsed() >= attempt_window {
                *failed_attempts += 1;
                *attempt_start = Instant::now();
                tracing::debug!(
                    failed_attempts = *failed_attempts,
                    max_attempts,
                    "attempt window elapsed without match"
                );
                if *failed_attempts >= max_attempts {
                    return true;
                }
                on_event(ScanEvent::AttemptFailed {
                    attempt: *failed_attempts,
                    max_attempts,
                });
            }
            false
        };

        loop {
            if is_cancelled() {
                tracing::debug!(frames = frame_num, "scan cancelled by caller");
                return Ok(false);
            }
            if Instant::now() >= deadline {
                // If nothing ever reached the detector, say why: "no match" and
                // "the illuminator never fired" need very different fixes.
                match last_reject {
                    Some(q) => tracing::debug!(
                        frames = frame_num,
                        failed_attempts,
                        "scan window elapsed; no frame passed quality checks — last: {q}"
                    ),
                    None => tracing::debug!(
                        frames = frame_num,
                        failed_attempts,
                        "scan window elapsed without a match"
                    ),
                }
                return Ok(false);
            }

            frame_num += 1;
            let frame = match cam.capture_illuminated_frame(self.config.capture_timeout_ms()) {
                Ok(f) => {
                    consecutive_errors = 0;
                    f
                }
                Err(e) => {
                    consecutive_errors += 1;
                    tracing::warn!(frame = frame_num, consecutive_errors, error = %e, "capture failed");
                    if consecutive_errors >= 3 {
                        return Err(e);
                    }
                    if advance_attempt_if_elapsed(&mut attempt_start, &mut failed_attempts) {
                        return Err(e);
                    }
                    nap(deadline);
                    continue;
                }
            };

            let quality = assess_frame(&frame);
            if quality != FrameQuality::Ok {
                tracing::trace!(frame = frame_num, %quality, "frame rejected");
                last_reject = Some(quality);
                if advance_attempt_if_elapsed(&mut attempt_start, &mut failed_attempts) {
                    return Ok(false);
                }
                nap(deadline);
                continue;
            }

            let mut frame = frame;
            crate::preprocess::histogram_equalize(&mut frame);

            if !self.detector.detect(&frame)? {
                if advance_attempt_if_elapsed(&mut attempt_start, &mut failed_attempts) {
                    return Ok(false);
                }
                nap(deadline);
                continue;
            }

            let input = crate::preprocess::preprocess_ir_frame(&frame)?;
            let embedding = self.encoder.encode(input.view())?;

            if verify_embedding(&embedding, &store, self.config.threshold())? {
                tracing::debug!(frame = frame_num, elapsed = ?t0.elapsed(), "match");
                return Ok(true);
            }

            tracing::debug!(frame = frame_num, "frame did not match");
            if advance_attempt_if_elapsed(&mut attempt_start, &mut failed_attempts) {
                return Ok(false);
            }

            nap(deadline);
        }
    }

    fn capture_embeddings(
        &mut self,
        cam: &mut Camera,
        frames: usize,
        interval_ms: u64,
        progress: ProgressFn<'_>,
    ) -> Result<Vec<Vec<f32>>> {
        let mut captured = Vec::with_capacity(frames);
        let mut attempts = 0usize;
        let max_attempts = frames.saturating_mul(3);
        let mut last_reject: Option<FrameQuality> = None;

        while captured.len() < frames && attempts < max_attempts {
            attempts += 1;
            progress(EnrollProgress::Capturing {
                captured: captured.len(),
                wanted: frames,
                attempt: attempts,
            });

            let frame = cam.capture_illuminated_frame(self.config.capture_timeout_ms())?;

            let quality = assess_frame(&frame);
            if quality != FrameQuality::Ok {
                last_reject = Some(quality);
                progress(EnrollProgress::NoContent);
                std::thread::sleep(Duration::from_millis(interval_ms));
                continue;
            }

            let mut frame = frame;
            crate::preprocess::histogram_equalize(&mut frame);

            if !self.detector.detect(&frame)? {
                progress(EnrollProgress::NoFace);
                std::thread::sleep(Duration::from_millis(interval_ms));
                continue;
            }

            let input = crate::preprocess::preprocess_ir_frame(&frame)?;
            let embedding = self.encoder.encode(input.view())?;
            captured.push(embedding);
            progress(EnrollProgress::Captured {
                captured: captured.len(),
                wanted: frames,
            });

            if captured.len() < frames {
                std::thread::sleep(Duration::from_millis(interval_ms));
            }
        }

        if captured.is_empty() {
            match last_reject {
                Some(q) => anyhow::bail!(
                    "no usable frame in {} attempts: {}\n\
                     Run `cargo run --example frame-stats` to see what the sensor is \
                     delivering.",
                    attempts,
                    q
                ),
                None => anyhow::bail!(
                    "no face detected in any of {} attempts — check the camera is the IR \
                     sensor and that your face is lit and in frame",
                    attempts
                ),
            }
        }

        Ok(captured)
    }

    fn persist_store(&self, user: &str, store: &EmbeddingStore) -> Result<()> {
        let dir = self.config.embeddings_dir();
        store.save(user, &dir)?;
        if dir == std::path::Path::new(crate::config::DEFAULT_EMBEDDINGS_DIR) {
            if let Err(e) =
                store.save_metadata(user, std::path::Path::new(crate::storage::DEFAULT_METADATA_DIR))
            {
                tracing::warn!("could not update face metadata mirror: {e}");
            }
        }
        Ok(())
    }

    fn load_store_or_empty(&self, user: &str) -> Result<EmbeddingStore> {
        match EmbeddingStore::load(user, &self.config.embeddings_dir()) {
            Ok(s) => Ok(s),
            Err(e)
                if matches!(
                    e.downcast_ref::<FaceAuthError>(),
                    Some(FaceAuthError::NoEmbeddings)
                ) =>
            {
                Ok(EmbeddingStore::default())
            }
            Err(e) => Err(e.context("existing embeddings unreadable")),
        }
    }

    /// Enroll a new named face profile for `user`, enforcing `max_faces`.
    /// Returns `(profile_id, resolved_alias, captured_count)`.
    pub fn enroll_profile(
        &mut self,
        user: &str,
        alias: Option<&str>,
        frames: usize,
        interval_ms: u64,
        progress: ProgressFn<'_>,
    ) -> Result<(u32, String, usize)> {
        let mut store = self.load_store_or_empty(user)?;
        let max_faces = self.config.max_faces() as usize;
        if store.profile_count() >= max_faces {
            anyhow::bail!("maximum number of enrolled faces ({max_faces}) reached");
        }

        let next_id = store.next_profile_id();
        let resolved_alias = match alias {
            Some(a) => crate::storage::validate_alias(a)?,
            None => crate::i18n::Locale::detect().default_face_alias(next_id),
        };

        let mut cam = Camera::open(&self.config.device())?;
        let captured = self.capture_embeddings(&mut cam, frames, interval_ms, progress)?;
        let count = captured.len();
        let id = store.add_profile(&resolved_alias, captured, max_faces)?;
        self.persist_store(user, &store)?;
        Ok((id, resolved_alias, count))
    }

    /// Replace all enrolled face profiles for `user` with a single fresh capture.
    pub fn enroll(
        &mut self,
        user: &str,
        frames: usize,
        interval_ms: u64,
        progress: ProgressFn<'_>,
    ) -> Result<usize> {
        let (_, _, count) = self.replace_all(user, None, frames, interval_ms, progress)?;
        Ok(count)
    }

    /// Replace all enrolled face profiles for `user` with one named profile.
    pub fn replace_all(
        &mut self,
        user: &str,
        alias: Option<&str>,
        frames: usize,
        interval_ms: u64,
        progress: ProgressFn<'_>,
    ) -> Result<(u32, String, usize)> {
        let resolved_alias = match alias {
            Some(a) => crate::storage::validate_alias(a)?,
            None => crate::i18n::Locale::detect().default_face_alias(1),
        };
        let mut store = EmbeddingStore::default();
        let mut cam = Camera::open(&self.config.device())?;
        let captured = self.capture_embeddings(&mut cam, frames, interval_ms, progress)?;
        let count = captured.len();
        let id = store.add_profile(&resolved_alias, captured, self.config.max_faces() as usize)?;
        self.persist_store(user, &store)?;
        Ok((id, resolved_alias, count))
    }

    /// Append new captures to a specific enrolled face profile (or the most
    /// recent profile when `id` is `None`), improving coverage across lighting
    /// and angles.
    pub fn improve_profile(
        &mut self,
        user: &str,
        id: Option<u32>,
        frames: usize,
        interval_ms: u64,
        progress: ProgressFn<'_>,
    ) -> Result<(u32, usize, usize)> {
        let mut store = self.load_store_or_empty(user)?;
        let target_id = match id {
            Some(id) => {
                if !store.profiles.iter().any(|p| p.id == id) {
                    anyhow::bail!("face profile #{id} not found");
                }
                id
            }
            None => match store.profiles.last() {
                Some(p) => p.id,
                None => {
                    let (new_id, _, count) =
                        self.enroll_profile(user, None, frames, interval_ms, progress)?;
                    return Ok((new_id, count, count));
                }
            },
        };

        let mut cam = Camera::open(&self.config.device())?;
        let captured = self.capture_embeddings(&mut cam, frames, interval_ms, progress)?;
        let added = captured.len();
        let profile_total = store.append_to_profile(target_id, captured)?;
        self.persist_store(user, &store)?;
        Ok((target_id, added, profile_total))
    }

    /// Backward-compatible wrapper around [`FaceAuth::improve_profile`].
    pub fn enroll_append(
        &mut self,
        user: &str,
        frames: usize,
        interval_ms: u64,
        progress: ProgressFn<'_>,
    ) -> Result<(usize, usize)> {
        let (_, added, total) = self.improve_profile(user, None, frames, interval_ms, progress)?;
        Ok((added, total))
    }
}

/// Permanently revoke and remove one enrolled face profile without loading
/// ONNX models.
pub fn delete_profile(
    user: &str,
    id: u32,
    embeddings_dir: &std::path::Path,
) -> Result<crate::storage::FaceProfile> {
    let mut store = EmbeddingStore::load(user, embeddings_dir)?;
    let removed = store.remove_profile(id)?;
    store.save(user, embeddings_dir)?;
    if embeddings_dir == std::path::Path::new(crate::config::DEFAULT_EMBEDDINGS_DIR) {
        let _ = store.save_metadata(user, std::path::Path::new(crate::storage::DEFAULT_METADATA_DIR));
    }
    Ok(removed)
}

/// Rename an enrolled face profile without loading ONNX models.
pub fn rename_profile(
    user: &str,
    id: u32,
    new_alias: &str,
    embeddings_dir: &std::path::Path,
) -> Result<()> {
    let mut store = EmbeddingStore::load(user, embeddings_dir)?;
    store.rename_profile(id, new_alias)?;
    store.save(user, embeddings_dir)?;
    if embeddings_dir == std::path::Path::new(crate::config::DEFAULT_EMBEDDINGS_DIR) {
        let _ = store.save_metadata(user, std::path::Path::new(crate::storage::DEFAULT_METADATA_DIR));
    }
    Ok(())
}

/// Sync the non-sensitive metadata mirror for `user` from the root-owned store.
pub fn sync_user_metadata(
    user: &str,
    embeddings_dir: &std::path::Path,
    metadata_dir: &std::path::Path,
) -> Result<usize> {
    let store = match EmbeddingStore::load(user, embeddings_dir) {
        Ok(s) => s,
        Err(e)
            if matches!(
                e.downcast_ref::<FaceAuthError>(),
                Some(FaceAuthError::NoEmbeddings)
            ) =>
        {
            EmbeddingStore::default()
        }
        Err(e) => return Err(e),
    };
    let count = store.profile_count();
    store.save_metadata(user, metadata_dir)?;
    Ok(count)
}

/// Minimum pacing per logical failed attempt so rapid non-matching frames
/// never exhaust `max_attempts` before the user has time to face the camera.
fn attempt_window_duration(duration_ms: u64, max_attempts: u32) -> Duration {
    let per_attempt = duration_ms / u64::from(max_attempts.max(1));
    Duration::from_millis(per_attempt.max(700))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_defaults_are_sane() {
        let config = FaceAuthConfig::default();
        assert_eq!(config.threshold(), 0.6);
        assert!(config.validate().is_ok());
    }

    #[test]
    fn attempt_window_paces_retries_across_scan_duration() {
        assert_eq!(attempt_window_duration(5000, 5), Duration::from_millis(1000));
        assert_eq!(attempt_window_duration(10_000, 5), Duration::from_millis(2000));
        assert_eq!(attempt_window_duration(2000, 5), Duration::from_millis(700));
    }
}
