//! Local user profile folders and profile selection storage.

use std::error::Error;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

/// A local profile, represented by its folder name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserProfile {
    pub name: String,
    pub folder_path: PathBuf,
}

#[derive(Debug)]
pub enum ProfileError {
    InvalidName(String),
    DuplicateName(String),
    Io {
        context: String,
        source: std::io::Error,
    },
}

impl fmt::Display for ProfileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidName(reason) => write!(f, "Invalid profile name: {reason}"),
            Self::DuplicateName(name) => write!(f, "A profile named '{name}' already exists."),
            Self::Io { context, source } => write!(f, "{context}: {source}"),
        }
    }
}

impl Error for ProfileError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

/// Stores profiles as uniquely named folders under `user-profiles`.
#[derive(Debug, Clone)]
pub struct ProfileStore {
    root: PathBuf,
}

impl ProfileStore {
    pub const DEFAULT_DIR_NAME: &'static str = "user-profiles";

    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }
    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn list(&self) -> Result<Vec<UserProfile>, ProfileError> {
        if !self.root.exists() {
            return Ok(Vec::new());
        }
        let entries = fs::read_dir(&self.root).map_err(|source| ProfileError::Io {
            context: format!("Failed to read profiles folder '{}'", self.root.display()),
            source,
        })?;
        let mut profiles = Vec::new();
        for entry in entries {
            let entry = entry.map_err(|source| ProfileError::Io {
                context: "Failed to read profile entry".into(),
                source,
            })?;
            if entry
                .file_type()
                .map_err(|source| ProfileError::Io {
                    context: "Failed to inspect profile entry".into(),
                    source,
                })?
                .is_dir()
            {
                if let Some(name) = entry.file_name().to_str() {
                    profiles.push(UserProfile {
                        name: name.to_owned(),
                        folder_path: entry.path(),
                    });
                }
            }
        }
        profiles.sort_by_key(|p| p.name.to_lowercase());
        Ok(profiles)
    }

    pub fn create(&self, raw_name: &str) -> Result<UserProfile, ProfileError> {
        let name = validate_profile_name(raw_name)?;
        fs::create_dir_all(&self.root).map_err(|source| ProfileError::Io {
            context: format!("Failed to create profiles folder '{}'", self.root.display()),
            source,
        })?;
        if self
            .list()?
            .iter()
            .any(|p| p.name.eq_ignore_ascii_case(&name))
        {
            return Err(ProfileError::DuplicateName(name));
        }
        let folder_path = self.root.join(&name);
        fs::create_dir(&folder_path).map_err(|source| ProfileError::Io {
            context: format!("Failed to create profile '{}'", folder_path.display()),
            source,
        })?;
        Ok(UserProfile { name, folder_path })
    }

    pub fn find(&self, name: &str) -> Result<Option<UserProfile>, ProfileError> {
        Ok(self
            .list()?
            .into_iter()
            .find(|p| p.name.eq_ignore_ascii_case(name)))
    }
}

fn validate_profile_name(raw: &str) -> Result<String, ProfileError> {
    let name = raw.trim();
    if name.is_empty()
        || name == "."
        || name == ".."
        || name.chars().any(|c| matches!(c, '/' | '\\' | '\0'))
    {
        return Err(ProfileError::InvalidName(
            "use a non-empty name without path separators".into(),
        ));
    }
    Ok(name.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn creates_lists_and_finds_profiles_case_insensitively() {
        let temp = tempdir().unwrap();
        let store = ProfileStore::new(temp.path().join("user-profiles"));
        let profile = store.create(" Alice ").unwrap();
        assert_eq!(profile.name, "Alice");
        assert_eq!(store.find("alice").unwrap(), Some(profile));
        assert!(matches!(
            store.create("ALICE"),
            Err(ProfileError::DuplicateName(_))
        ));
    }

    #[test]
    fn rejects_path_names_and_ignores_files() {
        let temp = tempdir().unwrap();
        let store = ProfileStore::new(temp.path().join("profiles"));
        assert!(store.create("../outside").is_err());
        fs::create_dir_all(store.root()).unwrap();
        fs::write(store.root().join("not-a-profile"), "").unwrap();
        assert!(store.list().unwrap().is_empty());
    }
}
