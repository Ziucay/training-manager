//! Core domain model and filesystem storage for the exercise library.
//!
//! Each exercise resides in its own uniquely-named subdirectory inside the
//! `exercise-library` folder and contains:
//! - `description.txt` (plain text)
//! - `tags.txt` (space-separated words)
//! - `Image.<ext>` where `<ext>` is one of `jpg`, `jpeg`, `png`, or `gif`
//!
//! All filename, extension, tag-uniqueness, and folder-name-uniqueness checks
//! are case-insensitive.

mod library;
mod model;

pub use library::{ExerciseLibrary, LoadWarning};
pub use model::{
    ALLOWED_IMAGE_EXTENSIONS, DESCRIPTION_FILENAME, Exercise, ExerciseError, ExerciseInput,
    IMAGE_BASENAME, TAGS_FILENAME, format_tags, is_allowed_image_extension,
    is_valid_image_filename, parse_tags, validate_folder_name, validate_image_path,
};
