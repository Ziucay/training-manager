use std::collections::HashSet;
use std::error::Error;
use std::fmt;
use std::path::{Path, PathBuf};

/// Canonical filename for an exercise's plain-text description.
pub const DESCRIPTION_FILENAME: &str = "description.txt";

/// Canonical filename for an exercise's space-separated tags.
pub const TAGS_FILENAME: &str = "tags.txt";

/// Canonical base name (without extension) for an exercise's image file.
pub const IMAGE_BASENAME: &str = "Image";

/// Supported image file extensions (compared case-insensitively).
pub const ALLOWED_IMAGE_EXTENSIONS: &[&str] = &["jpg", "jpeg", "png", "gif"];

/// A single gym exercise loaded from disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exercise {
    /// Unique folder name of the exercise inside `exercise-library`.
    pub name: String,
    /// Full path to the exercise's directory on disk.
    pub folder_path: PathBuf,
    /// Full path to the exercise's image file (`Image.{jpg,jpeg,png,gif}`).
    pub image_path: PathBuf,
    /// Plain-text exercise description.
    pub description: String,
    /// Deduplicated tags (case-insensitive uniqueness, original order preserved).
    pub tags: Vec<String>,
}

/// Input payload used when creating or updating an exercise.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExerciseInput {
    /// Desired folder name (must be unique case-insensitively).
    pub name: String,
    /// Plain-text description.
    pub description: String,
    /// Raw tags (whitespace-separated words).
    pub tags: Vec<String>,
    /// Source image path to copy into the exercise folder.
    /// When updating an existing exercise, `None` keeps the current image.
    pub image_source: Option<PathBuf>,
}

/// Errors produced by exercise validation or library filesystem operations.
#[derive(Debug)]
pub enum ExerciseError {
    /// The exercise folder name is empty or contains invalid characters.
    InvalidName(String),
    /// Another exercise already uses the same folder name (case-insensitive).
    DuplicateName(String),
    /// The requested exercise folder does not exist.
    NotFound(String),
    /// An image path was required but not provided.
    MissingImage,
    /// The image file does not exist or has an unsupported extension.
    InvalidImage(String),
    /// A required file inside an exercise folder is missing or ambiguous.
    InvalidFolder { folder: String, reason: String },
    /// Underlying filesystem error.
    Io {
        context: String,
        source: std::io::Error,
    },
}

impl fmt::Display for ExerciseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidName(msg) => write!(f, "Invalid exercise name: {msg}"),
            Self::DuplicateName(name) => {
                write!(f, "An exercise named '{name}' already exists.")
            }
            Self::NotFound(name) => write!(f, "Exercise '{name}' was not found."),
            Self::MissingImage => write!(f, "Please select an image (JPG, JPEG, PNG, or GIF)."),
            Self::InvalidImage(msg) => write!(f, "Invalid image: {msg}"),
            Self::InvalidFolder { folder, reason } => {
                write!(f, "Invalid exercise folder '{folder}': {reason}")
            }
            Self::Io { context, source } => write!(f, "{context}: {source}"),
        }
    }
}

impl Error for ExerciseError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

/// Validates and trims an exercise folder name.
///
/// Rejects empty names, `.`/`..`, null bytes, and path separators (`/` or `\`).
pub fn validate_folder_name(raw_name: &str) -> Result<String, ExerciseError> {
    let trimmed = raw_name.trim();
    if trimmed.is_empty() {
        return Err(ExerciseError::InvalidName("name cannot be empty.".into()));
    }
    if trimmed == "." || trimmed == ".." {
        return Err(ExerciseError::InvalidName(
            "name cannot be '.' or '..'.".into(),
        ));
    }
    if trimmed.contains('/') || trimmed.contains('\\') || trimmed.contains('\0') {
        return Err(ExerciseError::InvalidName(
            "name cannot contain path separators or null characters.".into(),
        ));
    }
    Ok(trimmed.to_string())
}

/// Returns `true` if `ext` is an allowed image extension (case-insensitive).
pub fn is_allowed_image_extension(ext: &str) -> bool {
    let lower = ext.to_ascii_lowercase();
    ALLOWED_IMAGE_EXTENSIONS
        .iter()
        .any(|allowed| *allowed == lower)
}

/// Returns `true` if `filename` matches `Image.<ext>` case-insensitively,
/// where `<ext>` is one of [`ALLOWED_IMAGE_EXTENSIONS`].
pub fn is_valid_image_filename(filename: &str) -> bool {
    let path = Path::new(filename);
    let stem_matches = path
        .file_stem()
        .and_then(|s| s.to_str())
        .is_some_and(|stem| stem.eq_ignore_ascii_case(IMAGE_BASENAME));
    let ext_matches = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(is_allowed_image_extension);
    stem_matches && ext_matches
}

/// Validates a source image path and returns its normalized lowercase extension.
pub fn validate_image_path(path: &Path) -> Result<String, ExerciseError> {
    if !path.exists() {
        return Err(ExerciseError::InvalidImage(format!(
            "file '{}' does not exist.",
            path.display()
        )));
    }
    if !path.is_file() {
        return Err(ExerciseError::InvalidImage(format!(
            "'{}' is not a file.",
            path.display()
        )));
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .ok_or_else(|| {
            ExerciseError::InvalidImage(format!(
                "'{}' has no file extension (expected jpg, jpeg, png, or gif).",
                path.display()
            ))
        })?;

    if !is_allowed_image_extension(&ext) {
        return Err(ExerciseError::InvalidImage(format!(
            "unsupported extension '.{ext}' (expected jpg, jpeg, png, or gif)."
        )));
    }

    Ok(ext)
}

/// Parses space-separated tags from text, deduplicating case-insensitively
/// while preserving order and switching to lowercase.
pub fn parse_tags(raw: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut result = Vec::new();
    for token in raw.split_whitespace() {
        let key = token.to_lowercase();
        if seen.insert(key) {
            result.push(token.to_lowercase());
        }
    }
    result
}

/// Normalizes a slice of tag strings into space-separated words with
/// case-insensitive deduplication.
pub fn format_tags(tags: &[String]) -> String {
    let combined = tags.join(" ");
    parse_tags(&combined).join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_folder_name_accepts_valid_names() {
        assert_eq!(validate_folder_name("Push-Ups").unwrap(), "Push-Ups");
        assert_eq!(
            validate_folder_name("  Bulgarian Split Squat  ").unwrap(),
            "Bulgarian Split Squat"
        );
    }

    #[test]
    fn validate_folder_name_rejects_invalid_names() {
        assert!(validate_folder_name("").is_err());
        assert!(validate_folder_name("   ").is_err());
        assert!(validate_folder_name(".").is_err());
        assert!(validate_folder_name("..").is_err());
        assert!(validate_folder_name("a/b").is_err());
        assert!(validate_folder_name("a\\b").is_err());
        assert!(validate_folder_name("bad\0name").is_err());
    }

    #[test]
    fn image_extension_check_is_case_insensitive() {
        for ext in ["jpg", "JPG", "Jpeg", "JPEG", "png", "PNG", "gif", "GiF"] {
            assert!(is_allowed_image_extension(ext), "expected {ext} valid");
        }
        for ext in ["bmp", "webp", "svg", "txt", ""] {
            assert!(!is_allowed_image_extension(ext), "expected {ext} invalid");
        }
    }

    #[test]
    fn image_filename_check_is_case_insensitive() {
        assert!(is_valid_image_filename("Image.jpg"));
        assert!(is_valid_image_filename("image.PNG"));
        assert!(is_valid_image_filename("IMAGE.JpEg"));
        assert!(is_valid_image_filename("iMaGe.gif"));
        assert!(!is_valid_image_filename("photo.png"));
        assert!(!is_valid_image_filename("Image.webp"));
        assert!(!is_valid_image_filename("Image"));
    }

    #[test]
    fn parse_and_format_tags_deduplicate_case_insensitively() {
        let tags = parse_tags("  Hands   legs  HANDS  Easy\teasy  weights ");
        assert_eq!(tags, vec!["hands", "legs", "easy", "weights"]);
        assert_eq!(format_tags(&tags), "hands legs easy weights");
    }
}
