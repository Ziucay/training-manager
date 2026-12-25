use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions, Vec2};
use image::codecs::gif::GifDecoder;
use image::{AnimationDecoder, ImageReader};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

struct AnimatedFrame {
    texture: TextureHandle,
    delay: Duration,
}

enum CachedEntry {
    Static {
        texture: TextureHandle,
        size: [usize; 2],
        mtime: Option<SystemTime>,
    },
    Animated {
        frames: Vec<AnimatedFrame>,
        size: [usize; 2],
        total_duration: Duration,
        started_at: Instant,
        mtime: Option<SystemTime>,
    },
    Failed {
        error: String,
        mtime: Option<SystemTime>,
    },
}

/// Decodes and caches PNG, JPEG, and GIF images (including animated GIFs) as GPU textures.
#[derive(Default)]
pub struct ImageCache {
    entries: HashMap<PathBuf, CachedEntry>,
}

/// Texture ready to render alongside its natural pixel dimensions.
pub struct LoadedImage {
    pub texture_id: egui::TextureId,
    pub natural_size: Vec2,
}

impl ImageCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// Drops all cached textures.
    pub fn clear(&mut self) {
        self.entries.clear();
    }

    /// Returns a GPU texture for `path`, decoding and caching it on first access.
    ///
    /// Automatically schedules repaints for animated GIFs.
    pub fn get(&mut self, ctx: &egui::Context, path: &Path) -> Result<LoadedImage, String> {
        let current_mtime = file_mtime(path);
        let needs_reload = match self.entries.get(path) {
            Some(CachedEntry::Static { mtime, .. })
            | Some(CachedEntry::Animated { mtime, .. })
            | Some(CachedEntry::Failed { mtime, .. }) => *mtime != current_mtime,
            None => true,
        };

        if needs_reload {
            let entry = load_entry(ctx, path, current_mtime);
            self.entries.insert(path.to_path_buf(), entry);
        }

        match self.entries.get(path).expect("entry was just inserted") {
            CachedEntry::Static { texture, size, .. } => Ok(LoadedImage {
                texture_id: texture.id(),
                natural_size: Vec2::new(size[0] as f32, size[1] as f32),
            }),
            CachedEntry::Animated {
                frames,
                size,
                total_duration,
                started_at,
                ..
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
                    ctx.request_repaint_after(remaining.max(Duration::from_millis(16)));
                }

                Ok(LoadedImage {
                    texture_id: chosen.texture.id(),
                    natural_size: Vec2::new(size[0] as f32, size[1] as f32),
                })
            }
            CachedEntry::Failed { error, .. } => Err(error.clone()),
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

fn file_mtime(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).ok().and_then(|m| m.modified().ok())
}

fn load_entry(ctx: &egui::Context, path: &Path, mtime: Option<SystemTime>) -> CachedEntry {
    let is_gif = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("gif"));

    if is_gif {
        if let Ok(entry) = try_load_gif(ctx, path, mtime) {
            return entry;
        }
    }

    match load_static_image(ctx, path, mtime) {
        Ok(entry) => entry,
        Err(error) => CachedEntry::Failed { error, mtime },
    }
}

fn try_load_gif(
    ctx: &egui::Context,
    path: &Path,
    mtime: Option<SystemTime>,
) -> Result<CachedEntry, String> {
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
        let color_image = ColorImage::from_rgba_unmultiplied(size, first_buf.as_raw());
        let texture = ctx.load_texture(
            path.display().to_string(),
            color_image,
            TextureOptions::LINEAR,
        );
        return Ok(CachedEntry::Static {
            texture,
            size,
            mtime,
        });
    }

    let mut frames = Vec::with_capacity(decoded_frames.len());
    let mut total_duration = Duration::ZERO;
    for (idx, frame) in decoded_frames.into_iter().enumerate() {
        let delay: Duration = frame.delay().into();
        let delay = if delay.is_zero() {
            Duration::from_millis(100)
        } else {
            delay
        };
        total_duration += delay;
        let buffer = frame.into_buffer();
        let frame_size = [buffer.width() as usize, buffer.height() as usize];
        let color_image = ColorImage::from_rgba_unmultiplied(frame_size, buffer.as_raw());
        let texture = ctx.load_texture(
            format!("{}#frame{idx}", path.display()),
            color_image,
            TextureOptions::LINEAR,
        );
        frames.push(AnimatedFrame { texture, delay });
    }

    Ok(CachedEntry::Animated {
        frames,
        size,
        total_duration,
        started_at: Instant::now(),
        mtime,
    })
}

fn load_static_image(
    ctx: &egui::Context,
    path: &Path,
    mtime: Option<SystemTime>,
) -> Result<CachedEntry, String> {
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
    let texture = ctx.load_texture(
        path.display().to_string(),
        color_image,
        TextureOptions::LINEAR,
    );

    Ok(CachedEntry::Static {
        texture,
        size,
        mtime,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
