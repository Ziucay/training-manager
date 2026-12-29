use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions, Vec2};
use image::codecs::gif::GifDecoder;
use image::{AnimationDecoder, ImageReader};
use std::collections::HashMap;
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

/// Minimum repaint interval for animated GIF playback (~30 FPS max).
const MIN_ANIM_REPAINT_INTERVAL: Duration = Duration::from_millis(33);

/// Default frame delay used when a GIF frame declares a zero delay.
const DEFAULT_GIF_FRAME_DELAY: Duration = Duration::from_millis(100);

struct AnimatedFrame {
    texture: TextureHandle,
    delay: Duration,
}

enum CachedEntry {
    Loading,
    Static {
        texture: TextureHandle,
        size: [usize; 2],
    },
    Animated {
        frames: Vec<AnimatedFrame>,
        size: [usize; 2],
        total_duration: Duration,
        started_at: Instant,
    },
    Failed {
        error: String,
    },
}

struct DecodedFrame {
    image: ColorImage,
    delay: Duration,
}

enum DecodedPayload {
    Static {
        image: ColorImage,
        size: [usize; 2],
    },
    Animated {
        frames: Vec<DecodedFrame>,
        size: [usize; 2],
    },
    Failed {
        error: String,
    },
}

struct DecodeRequest {
    path: PathBuf,
    generation: u64,
    ctx: egui::Context,
}

struct DecodeResponse {
    path: PathBuf,
    generation: u64,
    payload: DecodedPayload,
}

/// Texture ready to render alongside its natural pixel dimensions.
pub struct LoadedImage {
    pub texture_id: egui::TextureId,
    pub natural_size: Vec2,
}

/// Result of querying [`ImageCache::get`].
pub enum ImageLoadState {
    /// Image is decoded and ready to draw.
    Ready(LoadedImage),
    /// Image is currently being decoded on a background thread.
    Loading,
    /// Decoding failed with a human-readable error message.
    Failed(String),
}

/// Shared, non-blocking cache that decodes PNG, JPEG, and GIF images (including
/// animated GIFs) on a background worker thread and caches GPU textures on the
/// UI thread.
///
/// Checking disk metadata is intentionally NOT performed per frame to avoid
/// blocking the UI event loop. Call [`ImageCache::invalidate`] or
/// [`ImageCache::clear`] after modifying files on disk or refreshing.
pub struct ImageCache {
    entries: HashMap<PathBuf, CachedEntry>,
    request_tx: Sender<DecodeRequest>,
    response_rx: Receiver<DecodeResponse>,
    generation: u64,
}

impl Default for ImageCache {
    fn default() -> Self {
        Self::new()
    }
}

impl ImageCache {
    /// Creates a new image cache with a dedicated background decoder thread.
    pub fn new() -> Self {
        let (request_tx, request_rx) = mpsc::channel::<DecodeRequest>();
        let (response_tx, response_rx) = mpsc::channel::<DecodeResponse>();

        thread::Builder::new()
            .name("image-decoder".into())
            .spawn(move || {
                while let Ok(req) = request_rx.recv() {
                    let payload = decode_path(&req.path);
                    let send_ok = response_tx
                        .send(DecodeResponse {
                            path: req.path,
                            generation: req.generation,
                            payload,
                        })
                        .is_ok();
                    req.ctx.request_repaint();
                    if !send_ok {
                        break;
                    }
                }
            })
            .expect("failed to spawn image decoder thread");

        Self {
            entries: HashMap::new(),
            request_tx,
            response_rx,
            generation: 0,
        }
    }

    /// Drops all cached textures and ignores any in-flight decode results from
    /// earlier generations.
    pub fn clear(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.entries.clear();
    }

    /// Drops a single cached image so it will be re-decoded on next access.
    pub fn invalidate(&mut self, path: &Path) {
        self.entries.remove(path);
    }

    /// Returns the current load state for `path`, scheduling background decoding
    /// on first access without blocking the UI thread.
    ///
    /// Automatically schedules throttled repaints for animated GIFs.
    pub fn get(&mut self, ctx: &egui::Context, path: &Path) -> ImageLoadState {
        self.drain_responses(ctx);

        if !self.entries.contains_key(path) {
            self.entries.insert(path.to_path_buf(), CachedEntry::Loading);
            let _ = self.request_tx.send(DecodeRequest {
                path: path.to_path_buf(),
                generation: self.generation,
                ctx: ctx.clone(),
            });
            return ImageLoadState::Loading;
        }

        match self.entries.get(path).expect("entry exists") {
            CachedEntry::Loading => ImageLoadState::Loading,
            CachedEntry::Static { texture, size } => ImageLoadState::Ready(LoadedImage {
                texture_id: texture.id(),
                natural_size: Vec2::new(size[0] as f32, size[1] as f32),
            }),
            CachedEntry::Animated {
                frames,
                size,
                total_duration,
                started_at,
            } => {
                let elapsed_nanos = started_at.elapsed().as_nanos();
                let total_nanos = total_duration.as_nanos().max(1);
                let mut cursor = Duration::from_nanos((elapsed_nanos % total_nanos) as u64);

                let mut chosen = &frames[0];
                let mut remaining = frames[0].delay;
                for frame in frames {
                    if cursor < frame.delay {
                        chosen = frame;
                        remaining = frame.delay.saturating_sub(cursor);
                        break;
                    }
                    cursor = cursor.saturating_sub(frame.delay);
                }

                if frames.len() > 1 {
                    ctx.request_repaint_after(remaining.max(MIN_ANIM_REPAINT_INTERVAL));
                }

                ImageLoadState::Ready(LoadedImage {
                    texture_id: chosen.texture.id(),
                    natural_size: Vec2::new(size[0] as f32, size[1] as f32),
                })
            }
            CachedEntry::Failed { error } => ImageLoadState::Failed(error.clone()),
        }
    }

    fn drain_responses(&mut self, ctx: &egui::Context) {
        while let Ok(response) = self.response_rx.try_recv() {
            if response.generation != self.generation {
                continue;
            }
            // Ignore responses for entries that were invalidated while decoding.
            if !matches!(self.entries.get(&response.path), Some(CachedEntry::Loading)) {
                continue;
            }
            let entry = upload_payload(ctx, &response.path, response.payload);
            self.entries.insert(response.path, entry);
        }
    }
}

/// Scales `natural` dimensions to fit within `bounds` while preserving aspect ratio.
pub fn compute_fit_size(natural: Vec2, bounds: Vec2) -> Vec2 {
    if natural.x <= 0.0 || natural.y <= 0.0 || bounds.x <= 0.0 || bounds.y <= 0.0 {
        return Vec2::ZERO;
    }
    let scale = (bounds.x / natural.x).min(bounds.y / natural.y);
    natural * scale
}

fn upload_payload(ctx: &egui::Context, path: &Path, payload: DecodedPayload) -> CachedEntry {
    match payload {
        DecodedPayload::Static { image, size } => {
            let texture = ctx.load_texture(
                path.display().to_string(),
                image,
                TextureOptions::LINEAR,
            );
            CachedEntry::Static { texture, size }
        }
        DecodedPayload::Animated { frames, size } => {
            let mut uploaded = Vec::with_capacity(frames.len());
            let mut total_duration = Duration::ZERO;
            for (idx, frame) in frames.into_iter().enumerate() {
                total_duration += frame.delay;
                let texture = ctx.load_texture(
                    format!("{}#frame{idx}", path.display()),
                    frame.image,
                    TextureOptions::LINEAR,
                );
                uploaded.push(AnimatedFrame {
                    texture,
                    delay: frame.delay,
                });
            }
            CachedEntry::Animated {
                frames: uploaded,
                size,
                total_duration,
                started_at: Instant::now(),
            }
        }
        DecodedPayload::Failed { error } => CachedEntry::Failed { error },
    }
}

fn decode_path(path: &Path) -> DecodedPayload {
    let is_gif = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("gif"));

    if is_gif {
        if let Ok(payload) = try_decode_gif(path) {
            return payload;
        }
    }

    match decode_static_image(path) {
        Ok(payload) => payload,
        Err(error) => DecodedPayload::Failed { error },
    }
}

fn try_decode_gif(path: &Path) -> Result<DecodedPayload, String> {
    let file = File::open(path).map_err(|e| format!("Could not open GIF: {e}"))?;
    let decoder =
        GifDecoder::new(BufReader::new(file)).map_err(|e| format!("Invalid GIF header: {e}"))?;
    let decoded_frames = decoder
        .into_frames()
        .collect_frames()
        .map_err(|e| format!("Could not decode GIF frames: {e}"))?;

    if decoded_frames.is_empty() {
        return Err("GIF contains no frames.".into());
    }

    let first_buf = decoded_frames[0].buffer();
    let size = [first_buf.width() as usize, first_buf.height() as usize];

    if decoded_frames.len() == 1 {
        let image = ColorImage::from_rgba_unmultiplied(size, first_buf.as_raw());
        return Ok(DecodedPayload::Static { image, size });
    }

    let frames = decoded_frames
        .into_iter()
        .map(|frame| {
            let delay: Duration = frame.delay().into();
            let delay = if delay.is_zero() {
                DEFAULT_GIF_FRAME_DELAY
            } else {
                delay
            };
            let buffer = frame.into_buffer();
            let frame_size = [buffer.width() as usize, buffer.height() as usize];
            let image = ColorImage::from_rgba_unmultiplied(frame_size, buffer.as_raw());
            DecodedFrame { image, delay }
        })
        .collect();

    Ok(DecodedPayload::Animated { frames, size })
}

fn decode_static_image(path: &Path) -> Result<DecodedPayload, String> {
    let reader = ImageReader::open(path)
        .map_err(|e| format!("Could not open image: {e}"))?
        .with_guessed_format()
        .map_err(|e| format!("Could not detect image format: {e}"))?;
    let image = reader
        .decode()
        .map_err(|e| format!("Could not decode image: {e}"))?
        .to_rgba8();

    let size = [image.width() as usize, image.height() as usize];
    let color_image = ColorImage::from_rgba_unmultiplied(size, image.as_raw());

    Ok(DecodedPayload::Static {
        image: color_image,
        size,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    #[test]
    fn compute_fit_size_preserves_aspect_ratio() {
        let fitted = compute_fit_size(Vec2::new(400.0, 200.0), Vec2::new(200.0, 200.0));
        assert_eq!(fitted, Vec2::new(200.0, 100.0));

        let tall = compute_fit_size(Vec2::new(100.0, 400.0), Vec2::new(200.0, 200.0));
        assert_eq!(tall, Vec2::new(50.0, 200.0));
    }

    #[test]
    fn compute_fit_size_handles_zero_dimensions() {
        assert_eq!(
            compute_fit_size(Vec2::ZERO, Vec2::new(100.0, 100.0)),
            Vec2::ZERO
        );
        assert_eq!(
            compute_fit_size(Vec2::new(100.0, 100.0), Vec2::ZERO),
            Vec2::ZERO
        );
    }

    #[test]
    fn clear_and_invalidate_update_cache_state() {
        let mut cache = ImageCache::new();
        let path = PathBuf::from("nonexistent-image.png");
        cache.entries.insert(
            path.clone(),
            CachedEntry::Failed {
                error: "err".into(),
            },
        );
        assert!(cache.entries.contains_key(&path));

        cache.invalidate(&path);
        assert!(!cache.entries.contains_key(&path));

        let gen_before = cache.generation;
        cache.entries.insert(path.clone(), CachedEntry::Loading);
        cache.clear();
        assert!(cache.entries.is_empty());
        assert_ne!(cache.generation, gen_before);
    }

    #[test]
    fn decode_path_reports_error_for_invalid_file() {
        let tmp = TempDir::new().unwrap();
        let bad = tmp.path().join("broken.png");
        fs::write(&bad, b"not a valid png").unwrap();
        assert!(matches!(decode_path(&bad), DecodedPayload::Failed { .. }));
    }
}
