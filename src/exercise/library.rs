use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use super::model::{
    format_tags, is_valid_image_filename, parse_tags, validate_folder_name, validate_image_path,
    Exercise, ExerciseError, ExerciseInput, DESCRIPTION_FILENAME, IMAGE_BASENAME, TAGS_FILENAME,
};

/// Non-fatal issue encountered when loading an invalid folder from the library.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadWarning {
    pub folder_name: String,
    pub message: String,
}

/// Manages exercises stored on disk inside the `exercise-library` folder.
///
/// # Example
///
/// ```no_run
/// use std::path::PathBuf;
/// use training_manager::exercise::{ExerciseInput, ExerciseLibrary};
///
/// let library = ExerciseLibrary::new("exercise-library");
/// let (exercises, warnings) = library.load_all();
/// println!("Loaded {} exercises ({} warnings)", exercises.len(), warnings.len());
/// ```
#[derive(Debug, Clone)]
pub struct ExerciseLibrary {
    root: PathBuf,
}

impl ExerciseLibrary {
    /// Default directory name required by the specification.
    pub const DEFAULT_DIR_NAME: &'static str = "exercise-library";

    /// Creates a new library handle pointing at `root`.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// Returns the root folder path of this exercise library.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Ensures the root `exercise-library` directory exists.
    pub fn ensure_root_exists(&self) -> Result<(), ExerciseError> {
        fs::create_dir_all(&self.root).map_err(|source| ExerciseError::Io {
            context: format!("Failed to create library folder '{}'", self.root.display()),
            source,
        })
    }

    /// Loads all valid exercises sorted alphabetically (case-insensitive).
    ///
    /// Invalid subdirectories are skipped and returned as [`LoadWarning`] entries
    /// so a single malformed folder does not prevent the rest from loading.
    pub fn load_all(&self) -> (Vec<Exercise>, Vec<LoadWarning>) {
        let mut exercises = Vec::new();
        let mut warnings = Vec::new();

        if !self.root.exists() {
            return (exercises, warnings);
        }

        let entries = match fs::read_dir(&self.root) {
            Ok(entries) => entries,
            Err(err) => {
                warnings.push(LoadWarning {
                    folder_name: self.root.display().to_string(),
                    message: format!("Failed to read library folder: {err}"),
                });
                return (exercises, warnings);
            }
        };

        let mut seen_names = HashSet::new();

        for entry_result in entries {
            let entry = match entry_result {
                Ok(entry) => entry,
                Err(err) => {
                    warnings.push(LoadWarning {
                        folder_name: self.root.display().to_string(),
                        message: format!("Failed to read directory entry: {err}"),
                    });
                    continue;
                }
            };

            let path = entry.path();
            if !path.is_dir() {
                continue;
            }

            let folder_name = entry.file_name().to_string_lossy().to_string();
            let lower_key = folder_name.to_lowercase();
            if !seen_names.insert(lower_key) {
                warnings.push(LoadWarning {
                    folder_name: folder_name.clone(),
                    message: "Duplicate exercise folder name (case-insensitive).".into(),
                });
                continue;
            }

            match Self::load_exercise_folder(&path, &folder_name) {
                Ok(exercise) => exercises.push(exercise),
                Err(err) => warnings.push(LoadWarning {
                    folder_name,
                    message: err.to_string(),
                }),
            }
        }

        exercises.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        (exercises, warnings)
    }

    /// Loads a single exercise by name using a case-insensitive folder lookup.
    pub fn get(&self, name: &str) -> Result<Exercise, ExerciseError> {
        let folder_path = self
            .find_folder_case_insensitive(name)?
            .ok_or_else(|| ExerciseError::NotFound(name.to_string()))?;
        let actual_name = folder_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(name)
            .to_string();
        Self::load_exercise_folder(&folder_path, &actual_name)
    }

    /// Creates a new exercise folder with `description.txt`, `tags.txt`, and `Image.<ext>`.
    pub fn create(&self, input: &ExerciseInput) -> Result<Exercise, ExerciseError> {
        let name = validate_folder_name(&input.name)?;
        let source_image = input
            .image_source
            .as_deref()
            .ok_or(ExerciseError::MissingImage)?;
        let ext = validate_image_path(source_image)?;

        self.ensure_root_exists()?;

        if let Some(existing) = self.find_folder_case_insensitive(&name)? {
            let existing_name = existing
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(&name);
            return Err(ExerciseError::DuplicateName(existing_name.to_string()));
        }

        let folder_path = self.root.join(&name);
        fs::create_dir(&folder_path).map_err(|source| ExerciseError::Io {
            context: format!("Failed to create exercise folder '{}'", folder_path.display()),
            source,
        })?;

        let result = (|| -> Result<Exercise, ExerciseError> {
            let image_path = folder_path.join(format!("{IMAGE_BASENAME}.{ext}"));
            fs::copy(source_image, &image_path).map_err(|source| ExerciseError::Io {
                context: format!(
                    "Failed to copy image from '{}' to '{}'",
                    source_image.display(),
                    image_path.display()
                ),
                source,
            })?;

            let description_path = folder_path.join(DESCRIPTION_FILENAME);
            fs::write(&description_path, input.description.trim()).map_err(|source| {
                ExerciseError::Io {
                    context: format!(
                        "Failed to write description '{}'",
                        description_path.display()
                    ),
                    source,
                }
            })?;

            let tags_content = format_tags(&input.tags);
            let tags_path = folder_path.join(TAGS_FILENAME);
            fs::write(&tags_path, &tags_content).map_err(|source| ExerciseError::Io {
                context: format!("Failed to write tags '{}'", tags_path.display()),
                source,
            })?;

            Ok(Exercise {
                name,
                folder_path: folder_path.clone(),
                image_path,
                description: input.description.trim().to_string(),
                tags: parse_tags(&tags_content),
            })
        })();

        // Roll back the partially-created folder on error.
        if result.is_err() {
            let _ = fs::remove_dir_all(&folder_path);
        }

        result
    }

    /// Updates an existing exercise, optionally renaming its folder and/or replacing its image.
    ///
    /// Folder name uniqueness is checked case-insensitively while allowing the
    /// exercise to keep or re-case its own name.
    pub fn update(
        &self,
        original_name: &str,
        input: &ExerciseInput,
    ) -> Result<Exercise, ExerciseError> {
        let new_name = validate_folder_name(&input.name)?;
        let current_folder = self
            .find_folder_case_insensitive(original_name)?
            .ok_or_else(|| ExerciseError::NotFound(original_name.to_string()))?;
        let current_actual_name = current_folder
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(original_name)
            .to_string();

        let is_same_case_insensitive = current_actual_name.to_lowercase() == new_name.to_lowercase();
        if !is_same_case_insensitive {
            if let Some(conflict) = self.find_folder_case_insensitive(&new_name)? {
                let conflict_name = conflict
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or(&new_name);
                return Err(ExerciseError::DuplicateName(conflict_name.to_string()));
            }
        }

        // Validate replacement image before mutating anything on disk.
        let validated_new_image = match input.image_source.as_deref() {
            Some(src) => Some((src, validate_image_path(src)?)),
            None => None,
        };

        // Rename folder if the name changed (including case-only rename).
        let target_folder = self.root.join(&new_name);
        if current_actual_name != new_name {
            fs::rename(&current_folder, &target_folder).map_err(|source| ExerciseError::Io {
                context: format!(
                    "Failed to rename '{}' to '{}'",
                    current_folder.display(),
                    target_folder.display()
                ),
                source,
            })?;
        }

        let files = Self::locate_exercise_files(&target_folder, &new_name)?;

        // Update image if a new one was provided.
        let final_image_path = if let Some((src, ext)) = validated_new_image {
            let new_image_path = target_folder.join(format!("{IMAGE_BASENAME}.{ext}"));
            let same_file = paths_refer_to_same_file(src, &files.image_path);
            if !same_file {
                fs::copy(src, &new_image_path).map_err(|source| ExerciseError::Io {
                    context: format!(
                        "Failed to copy image from '{}' to '{}'",
                        src.display(),
                        new_image_path.display()
                    ),
                    source,
                })?;
                if files.image_path != new_image_path {
                    let _ = fs::remove_file(&files.image_path);
                }
            }
            new_image_path
        } else {
            files.image_path
        };

        // Overwrite existing description and tags files (preserving their matched casing).
        let description_trimmed = input.description.trim();
        fs::write(&files.description_path, description_trimmed).map_err(|source| {
            ExerciseError::Io {
                context: format!(
                    "Failed to write description '{}'",
                    files.description_path.display()
                ),
                source,
            }
        })?;

        let tags_content = format_tags(&input.tags);
        fs::write(&files.tags_path, &tags_content).map_err(|source| ExerciseError::Io {
            context: format!("Failed to write tags '{}'", files.tags_path.display()),
            source,
        })?;

        Ok(Exercise {
            name: new_name,
            folder_path: target_folder,
            image_path: final_image_path,
            description: description_trimmed.to_string(),
            tags: parse_tags(&tags_content),
        })
    }

    /// Deletes an exercise folder matching `name` case-insensitively.
    pub fn delete(&self, name: &str) -> Result<(), ExerciseError> {
        let folder = self
            .find_folder_case_insensitive(name)?
            .ok_or_else(|| ExerciseError::NotFound(name.to_string()))?;
        fs::remove_dir_all(&folder).map_err(|source| ExerciseError::Io {
            context: format!("Failed to delete exercise folder '{}'", folder.display()),
            source,
        })
    }

    /// Checks whether an exercise folder with `name` exists (case-insensitive).
    pub fn exists(&self, name: &str) -> Result<bool, ExerciseError> {
        Ok(self.find_folder_case_insensitive(name)?.is_some())
    }

    fn find_folder_case_insensitive(&self, name: &str) -> Result<Option<PathBuf>, ExerciseError> {
        if !self.root.exists() {
            return Ok(None);
        }
        let target_lower = name.trim().to_lowercase();
        let entries = fs::read_dir(&self.root).map_err(|source| ExerciseError::Io {
            context: format!("Failed to read library folder '{}'", self.root.display()),
            source,
        })?;

        for entry_result in entries {
            let entry = entry_result.map_err(|source| ExerciseError::Io {
                context: format!("Failed to read entry in '{}'", self.root.display()),
                source,
            })?;
            let path = entry.path();
            if path.is_dir() {
                let entry_name = entry.file_name().to_string_lossy().to_lowercase();
                if entry_name == target_lower {
                    return Ok(Some(path));
                }
            }
        }
        Ok(None)
    }

    fn load_exercise_folder(folder_path: &Path, name: &str) -> Result<Exercise, ExerciseError> {
        let files = Self::locate_exercise_files(folder_path, name)?;
        let description = fs::read_to_string(&files.description_path)
            .map_err(|source| ExerciseError::Io {
                context: format!(
                    "Failed to read description '{}'",
                    files.description_path.display()
                ),
                source,
            })?
            .trim()
            .to_string();

        let tags_raw = fs::read_to_string(&files.tags_path).map_err(|source| ExerciseError::Io {
            context: format!("Failed to read tags '{}'", files.tags_path.display()),
            source,
        })?;

        Ok(Exercise {
            name: name.to_string(),
            folder_path: folder_path.to_path_buf(),
            image_path: files.image_path,
            description,
            tags: parse_tags(&tags_raw),
        })
    }

    fn locate_exercise_files(
        folder_path: &Path,
        folder_name: &str,
    ) -> Result<ExerciseFiles, ExerciseError> {
        let entries = fs::read_dir(folder_path).map_err(|source| ExerciseError::Io {
            context: format!("Failed to read exercise folder '{}'", folder_path.display()),
            source,
        })?;

        let mut description_path: Option<PathBuf> = None;
        let mut tags_path: Option<PathBuf> = None;
        let mut image_paths: Vec<PathBuf> = Vec::new();

        for entry_result in entries {
            let entry = entry_result.map_err(|source| ExerciseError::Io {
                context: format!("Failed to read entry in '{}'", folder_path.display()),
                source,
            })?;
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let file_name = entry.file_name().to_string_lossy().to_string();
            if file_name.eq_ignore_ascii_case(DESCRIPTION_FILENAME) {
                description_path = Some(path);
            } else if file_name.eq_ignore_ascii_case(TAGS_FILENAME) {
                tags_path = Some(path);
            } else if is_valid_image_filename(&file_name) {
                image_paths.push(path);
            }
        }

        let description_path = description_path.ok_or_else(|| ExerciseError::InvalidFolder {
            folder: folder_name.to_string(),
            reason: format!("missing '{DESCRIPTION_FILENAME}'."),
        })?;
        let tags_path = tags_path.ok_or_else(|| ExerciseError::InvalidFolder {
            folder: folder_name.to_string(),
            reason: format!("missing '{TAGS_FILENAME}'."),
        })?;

        if image_paths.is_empty() {
            return Err(ExerciseError::InvalidFolder {
                folder: folder_name.to_string(),
                reason: "missing image file ('Image.jpg', 'Image.jpeg', 'Image.png', or 'Image.gif').".into(),
            });
        }
        if image_paths.len() > 1 {
            return Err(ExerciseError::InvalidFolder {
                folder: folder_name.to_string(),
                reason: "multiple matching 'Image.*' files found.".into(),
            });
        }

        Ok(ExerciseFiles {
            description_path,
            tags_path,
            image_path: image_paths.remove(0),
        })
    }
}

struct ExerciseFiles {
    description_path: PathBuf,
    tags_path: PathBuf,
    image_path: PathBuf,
}

fn paths_refer_to_same_file(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(ca), Ok(cb)) => ca == cb,
        _ => a == b,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn write_dummy_image(dir: &Path, filename: &str) -> PathBuf {
        let path = dir.join(filename);
        // Minimal valid bytes for filesystem tests (image decoding is tested separately).
        fs::write(&path, b"fake-image-bytes").unwrap();
        path
    }

    #[test]
    fn create_load_update_and_delete_exercise() {
        let tmp = TempDir::new().unwrap();
        let lib_dir = tmp.path().join("exercise-library");
        let assets = tmp.path().join("assets");
        fs::create_dir_all(&assets).unwrap();

        let src_img = write_dummy_image(&assets, "pushups.PNG");
        let library = ExerciseLibrary::new(&lib_dir);

        let created = library
            .create(&ExerciseInput {
                name: "Push-Ups".into(),
                description: "Keep your core tight.".into(),
                tags: vec!["hands".into(), "chest".into(), "HANDS".into()],
                image_source: Some(src_img),
            })
            .unwrap();

        assert_eq!(created.name, "Push-Ups");
        assert_eq!(created.tags, vec!["hands", "chest"]);
        assert_eq!(
            created.image_path.file_name().unwrap().to_str().unwrap(),
            "Image.png"
        );
        assert!(lib_dir.join("Push-Ups/description.txt").is_file());
        assert!(lib_dir.join("Push-Ups/tags.txt").is_file());

        let (all, warnings) = library.load_all();
        assert!(warnings.is_empty());
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].description, "Keep your core tight.");

        // Update with case-only rename and new tags, keeping existing image.
        let updated = library
            .update(
                "push-ups",
                &ExerciseInput {
                    name: "Push-ups".into(),
                    description: "Updated form cue.".into(),
                    tags: vec!["upper".into(), "bodyweight".into()],
                    image_source: None,
                },
            )
            .unwrap();

        assert_eq!(updated.name, "Push-ups");
        assert_eq!(updated.description, "Updated form cue.");
        assert_eq!(updated.tags, vec!["upper", "bodyweight"]);
        assert!(updated.image_path.is_file());

        // Replace image with a different format.
        let new_img = write_dummy_image(&assets, "alt.jpg");
        let replaced = library
            .update(
                "Push-ups",
                &ExerciseInput {
                    name: "Standard Push-ups".into(),
                    description: "Updated form cue.".into(),
                    tags: vec!["upper".into()],
                    image_source: Some(new_img),
                },
            )
            .unwrap();

        assert_eq!(replaced.name, "Standard Push-ups");
        assert_eq!(
            replaced.image_path.file_name().unwrap().to_str().unwrap(),
            "Image.jpg"
        );
        assert!(!lib_dir.join("Standard Push-ups/Image.png").exists());

        // Delete case-insensitively.
        library.delete("standard push-ups").unwrap();
        assert!(!library.exists("Standard Push-ups").unwrap());
    }

    #[test]
    fn duplicate_name_is_rejected_case_insensitively() {
        let tmp = TempDir::new().unwrap();
        let lib_dir = tmp.path().join("exercise-library");
        let assets = tmp.path().join("assets");
        fs::create_dir_all(&assets).unwrap();
        let img = write_dummy_image(&assets, "squat.jpeg");

        let library = ExerciseLibrary::new(&lib_dir);
        library
            .create(&ExerciseInput {
                name: "Squats".into(),
                description: "Feet shoulder-width apart.".into(),
                tags: vec!["legs".into()],
                image_source: Some(img.clone()),
            })
            .unwrap();

        let err = library
            .create(&ExerciseInput {
                name: "squats".into(),
                description: "Duplicate.".into(),
                tags: vec!["legs".into()],
                image_source: Some(img),
            })
            .unwrap_err();

        assert!(matches!(err, ExerciseError::DuplicateName(_)));
    }

    #[test]
    fn load_accepts_case_insensitive_filenames_and_reports_invalid_folders() {
        let tmp = TempDir::new().unwrap();
        let lib_dir = tmp.path().join("exercise-library");
        let valid_dir = lib_dir.join("Plank");
        let invalid_dir = lib_dir.join("Broken");
        fs::create_dir_all(&valid_dir).unwrap();
        fs::create_dir_all(&invalid_dir).unwrap();

        fs::write(valid_dir.join("DESCRIPTION.TXT"), "Hold steady.").unwrap();
        fs::write(valid_dir.join("Tags.TXT"), "core easy").unwrap();
        fs::write(valid_dir.join("image.GIF"), b"gif-bytes").unwrap();

        fs::write(invalid_dir.join("description.txt"), "Missing image and tags").unwrap();

        let library = ExerciseLibrary::new(&lib_dir);
        let (exercises, warnings) = library.load_all();

        assert_eq!(exercises.len(), 1);
        assert_eq!(exercises[0].name, "Plank");
        assert_eq!(exercises[0].tags, vec!["core", "easy"]);

        assert_eq!(warnings.len(), 1);
        assert_eq!(warnings[0].folder_name, "Broken");
    }

    #[test]
    fn rejects_unsupported_image_extension() {
        let tmp = TempDir::new().unwrap();
        let lib_dir = tmp.path().join("exercise-library");
        let bad_img = write_dummy_image(tmp.path(), "pic.bmp");

        let library = ExerciseLibrary::new(&lib_dir);
        let err = library
            .create(&ExerciseInput {
                name: "Deadlift".into(),
                description: "Hinge at the hips.".into(),
                tags: vec!["back".into()],
                image_source: Some(bad_img),
            })
            .unwrap_err();

        assert!(matches!(err, ExerciseError::InvalidImage(_)));
    }
}
