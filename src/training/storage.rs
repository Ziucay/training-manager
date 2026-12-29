use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use super::model::{
    TrainingSession, TrainingSessionError, validate_session, validate_session_name,
};

/// Non-fatal issue encountered when loading an invalid file from `training-sessions`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionLoadWarning {
    pub file_name: String,
    pub message: String,
}

/// Manages JSON training session files inside a user profile's `training-sessions` folder.
///
/// Each training session is stored as `<name>.json`. Uniqueness is enforced
/// case-insensitively across filenames.
#[derive(Debug, Clone)]
pub struct TrainingSessionStore {
    root: PathBuf,
}

impl TrainingSessionStore {
    /// Default directory name inside each user profile folder.
    pub const DEFAULT_DIR_NAME: &'static str = "training-sessions";

    /// Creates a store rooted at `<profile_folder>/training-sessions`.
    pub fn new(profile_folder: impl Into<PathBuf>) -> Self {
        Self {
            root: profile_folder.into().join(Self::DEFAULT_DIR_NAME),
        }
    }

    /// Returns the root folder path (`<profile>/training-sessions`).
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Ensures the `training-sessions` directory exists on disk.
    pub fn ensure_root_exists(&self) -> Result<(), TrainingSessionError> {
        fs::create_dir_all(&self.root).map_err(|source| TrainingSessionError::Io {
            context: format!("Failed to create sessions folder '{}'", self.root.display()),
            source,
        })
    }

    /// Loads all valid training sessions sorted alphabetically (case-insensitive).
    ///
    /// Invalid or non-JSON files are skipped and reported as warnings.
    pub fn load_all(&self) -> (Vec<TrainingSession>, Vec<SessionLoadWarning>) {
        let mut sessions = Vec::new();
        let mut warnings = Vec::new();

        if !self.root.exists() {
            return (sessions, warnings);
        }

        let entries = match fs::read_dir(&self.root) {
            Ok(entries) => entries,
            Err(err) => {
                warnings.push(SessionLoadWarning {
                    file_name: self.root.display().to_string(),
                    message: format!("Failed to read sessions folder: {err}"),
                });
                return (sessions, warnings);
            }
        };

        let mut seen_names = HashSet::new();

        for entry_result in entries {
            let entry = match entry_result {
                Ok(entry) => entry,
                Err(err) => {
                    warnings.push(SessionLoadWarning {
                        file_name: self.root.display().to_string(),
                        message: format!("Failed to read directory entry: {err}"),
                    });
                    continue;
                }
            };

            let path = entry.path();
            if !path.is_file() {
                continue;
            }

            let file_name = entry.file_name().to_string_lossy().to_string();
            let is_json = path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("json"));
            if !is_json {
                warnings.push(SessionLoadWarning {
                    file_name,
                    message: "Skipped non-JSON file.".into(),
                });
                continue;
            }

            match Self::read_session_file(&path) {
                Ok(session) => {
                    let key = session.name.to_lowercase();
                    if !seen_names.insert(key) {
                        warnings.push(SessionLoadWarning {
                            file_name,
                            message: "Duplicate session name (case-insensitive).".into(),
                        });
                        continue;
                    }
                    sessions.push(session);
                }
                Err(err) => warnings.push(SessionLoadWarning {
                    file_name,
                    message: err.to_string(),
                }),
            }
        }

        sessions.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        (sessions, warnings)
    }

    /// Creates a new training session JSON file.
    pub fn create(&self, session: &TrainingSession) -> Result<TrainingSession, TrainingSessionError> {
        let valid = validate_session(session)?;
        self.ensure_root_exists()?;

        if let Some(existing_path) = self.find_file_case_insensitive(&valid.name)? {
            let existing_stem = existing_path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or(&valid.name);
            return Err(TrainingSessionError::DuplicateName(existing_stem.to_string()));
        }

        let path = self.root.join(format!("{}.json", valid.name));
        Self::write_session_file(&path, &valid)?;
        Ok(valid)
    }

    /// Updates an existing training session, supporting renames (including case-only renames).
    pub fn update(
        &self,
        original_name: &str,
        session: &TrainingSession,
    ) -> Result<TrainingSession, TrainingSessionError> {
        let valid = validate_session(session)?;
        let current_path = self
            .find_file_case_insensitive(original_name)?
            .ok_or_else(|| TrainingSessionError::NotFound(original_name.to_string()))?;

        let current_stem = current_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(original_name)
            .to_string();

        if current_stem.to_lowercase() != valid.name.to_lowercase() {
            if let Some(conflict) = self.find_file_case_insensitive(&valid.name)? {
                let conflict_stem = conflict
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or(&valid.name);
                return Err(TrainingSessionError::DuplicateName(conflict_stem.to_string()));
            }
        }

        let target_path = self.root.join(format!("{}.json", valid.name));
        Self::write_session_file(&target_path, &valid)?;
        if current_path != target_path {
            let _ = fs::remove_file(&current_path);
        }

        Ok(valid)
    }

    /// Deletes a training session matching `name` case-insensitively.
    pub fn delete(&self, name: &str) -> Result<(), TrainingSessionError> {
        let path = self
            .find_file_case_insensitive(name)?
            .ok_or_else(|| TrainingSessionError::NotFound(name.to_string()))?;
        fs::remove_file(&path).map_err(|source| TrainingSessionError::Io {
            context: format!("Failed to delete session '{}'", path.display()),
            source,
        })
    }

    /// Checks whether a training session with `name` exists (case-insensitive).
    pub fn exists(&self, name: &str) -> Result<bool, TrainingSessionError> {
        let name = validate_session_name(name)?;
        Ok(self.find_file_case_insensitive(&name)?.is_some())
    }

    fn find_file_case_insensitive(&self, name: &str) -> Result<Option<PathBuf>, TrainingSessionError> {
        if !self.root.exists() {
            return Ok(None);
        }
        let target_lower = format!("{}.json", name.trim().to_lowercase());
        let entries = fs::read_dir(&self.root).map_err(|source| TrainingSessionError::Io {
            context: format!("Failed to read sessions folder '{}'", self.root.display()),
            source,
        })?;

        for entry_result in entries {
            let entry = entry_result.map_err(|source| TrainingSessionError::Io {
                context: format!("Failed to read entry in '{}'", self.root.display()),
                source,
            })?;
            let path = entry.path();
            if path.is_file() {
                let entry_name = entry.file_name().to_string_lossy().to_lowercase();
                if entry_name == target_lower {
                    return Ok(Some(path));
                }
            }
        }
        Ok(None)
    }

    fn read_session_file(path: &Path) -> Result<TrainingSession, TrainingSessionError> {
        let raw = fs::read_to_string(path).map_err(|source| TrainingSessionError::Io {
            context: format!("Failed to read session '{}'", path.display()),
            source,
        })?;
        let mut parsed: TrainingSession =
            serde_json::from_str(&raw).map_err(|source| TrainingSessionError::Serialization {
                context: format!("Failed to parse session JSON '{}'", path.display()),
                source,
            })?;
        // Keep session name aligned with file stem when loaded from disk.
        if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
            parsed.name = stem.to_string();
        }
        validate_session(&parsed)
    }

    fn write_session_file(path: &Path, session: &TrainingSession) -> Result<(), TrainingSessionError> {
        let json = serde_json::to_string_pretty(session).map_err(|source| {
            TrainingSessionError::Serialization {
                context: format!("Failed to serialize session '{}'", session.name),
                source,
            }
        })?;
        fs::write(path, json).map_err(|source| TrainingSessionError::Io {
            context: format!("Failed to write session '{}'", path.display()),
            source,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::training::model::{SessionExercise, SessionItem};
    use tempfile::TempDir;

    fn sample_session(name: &str) -> TrainingSession {
        TrainingSession {
            name: name.into(),
            description: "Test session".into(),
            items: vec![
                SessionItem::Loop {
                    order: 0,
                    sets: 3,
                    exercises: vec![
                        SessionExercise {
                            exercise_name: "sit-ups".into(),
                            repetitions: 15,
                            sets: 1,
                            weight_kg: None,
                            duration_secs: None,
                            order: 0,
                        },
                        SessionExercise {
                            exercise_name: "push-ups".into(),
                            repetitions: 10,
                            sets: 1,
                            weight_kg: None,
                            duration_secs: None,
                            order: 1,
                        },
                    ],
                },
                SessionItem::Exercise(SessionExercise {
                    exercise_name: "deadlift".into(),
                    repetitions: 5,
                    sets: 3,
                    weight_kg: Some(50.0),
                    duration_secs: None,
                    order: 1,
                }),
            ],
        }
    }

    #[test]
    fn create_load_update_and_delete_session() {
        let tmp = TempDir::new().unwrap();
        let store = TrainingSessionStore::new(tmp.path());

        let created = store.create(&sample_session("Upper Core")).unwrap();
        assert_eq!(created.name, "Upper Core");
        assert!(store.root().join("Upper Core.json").is_file());

        let (all, warnings) = store.load_all();
        assert!(warnings.is_empty());
        assert_eq!(all.len(), 1);
        assert_eq!(all[0], created);

        // Update with case-only rename.
        let mut edited = created.clone();
        edited.name = "upper core".into();
        edited.description = "Updated description".into();
        let updated = store.update("UPPER CORE", &edited).unwrap();
        assert_eq!(updated.name, "upper core");
        assert_eq!(updated.description, "Updated description");
        assert!(store.root().join("upper core.json").is_file());

        // Rename to a new name.
        edited.name = "Strength Day".into();
        let renamed = store.update("upper core", &edited).unwrap();
        assert_eq!(renamed.name, "Strength Day");
        assert!(!store.root().join("upper core.json").exists());
        assert!(store.root().join("Strength Day.json").is_file());

        // Delete case-insensitively.
        store.delete("strength day").unwrap();
        assert!(!store.exists("Strength Day").unwrap());
    }

    #[test]
    fn rejects_duplicate_names_case_insensitively() {
        let tmp = TempDir::new().unwrap();
        let store = TrainingSessionStore::new(tmp.path());

        store.create(&sample_session("Leg Day")).unwrap();
        let err = store.create(&sample_session("leg day")).unwrap_err();
        assert!(matches!(err, TrainingSessionError::DuplicateName(_)));
    }

    #[test]
    fn load_reports_warnings_for_invalid_and_non_json_files() {
        let tmp = TempDir::new().unwrap();
        let store = TrainingSessionStore::new(tmp.path());
        store.ensure_root_exists().unwrap();
        store.create(&sample_session("Valid")).unwrap();

        fs::write(store.root().join("broken.json"), "{not valid json").unwrap();
        fs::write(store.root().join("notes.txt"), "ignore me").unwrap();

        let (sessions, warnings) = store.load_all();
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].name, "Valid");
        assert_eq!(warnings.len(), 2);
    }
}
