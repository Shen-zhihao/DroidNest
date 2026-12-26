use std::fmt;
use std::fs;
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StorageError {
    Unavailable,
    InvalidRequest,
    PathTraversal,
    Io(String),
}

impl StorageError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Unavailable => "storage_unavailable",
            Self::InvalidRequest => "invalid_storage_request",
            Self::PathTraversal => "storage_path_traversal",
            Self::Io(_) => "storage_io_error",
        }
    }
}

impl fmt::Display for StorageError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unavailable => write!(formatter, "session storage is not configured"),
            Self::InvalidRequest => write!(formatter, "storage request is invalid"),
            Self::PathTraversal => write!(formatter, "storage path leaves the application root"),
            Self::Io(detail) => write!(formatter, "storage operation failed: {detail}"),
        }
    }
}

impl std::error::Error for StorageError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeServiceState {
    clipboard: Option<String>,
    storage_root: Option<PathBuf>,
}

impl RuntimeServiceState {
    pub fn new(storage_root: Option<PathBuf>) -> Self {
        Self {
            clipboard: None,
            storage_root,
        }
    }

    pub fn read_clipboard(&self) -> Option<String> {
        self.clipboard.clone()
    }

    pub fn write_clipboard(&mut self, text: String) {
        self.clipboard = Some(text);
    }

    pub fn read_storage(&self, relative_path: &str) -> Result<Option<String>, StorageError> {
        let candidate = self.resolve_existing_path(relative_path)?;
        let Some(candidate) = candidate else {
            return Ok(None);
        };
        fs::read_to_string(candidate)
            .map(Some)
            .map_err(|error| StorageError::Io(error.to_string()))
    }

    pub fn write_storage(
        &self,
        relative_path: &str,
        text: Option<&str>,
    ) -> Result<(), StorageError> {
        let text = text.ok_or(StorageError::InvalidRequest)?;
        let candidate = self.resolve_for_write(relative_path)?;
        fs::write(candidate, text).map_err(|error| StorageError::Io(error.to_string()))
    }

    pub fn delete_storage(&self, relative_path: &str) -> Result<(), StorageError> {
        let Some(candidate) = self.resolve_existing_path(relative_path)? else {
            return Ok(());
        };
        fs::remove_file(candidate).map_err(|error| StorageError::Io(error.to_string()))
    }

    fn resolve_existing_path(&self, relative_path: &str) -> Result<Option<PathBuf>, StorageError> {
        let root = self
            .storage_root
            .as_ref()
            .ok_or(StorageError::Unavailable)?;
        let relative_path = safe_relative_path(relative_path)?;
        if !root.exists() {
            return Ok(None);
        }
        let root = fs::canonicalize(root).map_err(|error| StorageError::Io(error.to_string()))?;
        let candidate = root.join(relative_path);
        let metadata = match fs::symlink_metadata(&candidate) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(StorageError::Io(error.to_string())),
        };
        if metadata.file_type().is_symlink() {
            return Err(StorageError::PathTraversal);
        }
        let canonical =
            fs::canonicalize(&candidate).map_err(|error| StorageError::Io(error.to_string()))?;
        if !canonical.starts_with(&root) {
            return Err(StorageError::PathTraversal);
        }
        Ok(Some(canonical))
    }

    fn resolve_for_write(&self, relative_path: &str) -> Result<PathBuf, StorageError> {
        let root = self
            .storage_root
            .as_ref()
            .ok_or(StorageError::Unavailable)?;
        let relative_path = safe_relative_path(relative_path)?;
        fs::create_dir_all(root).map_err(|error| StorageError::Io(error.to_string()))?;
        let root = fs::canonicalize(root).map_err(|error| StorageError::Io(error.to_string()))?;
        let candidate = root.join(relative_path);
        let parent = candidate.parent().ok_or(StorageError::InvalidRequest)?;
        create_parent_directories(&root, parent)?;
        if let Ok(metadata) = fs::symlink_metadata(&candidate) {
            if metadata.file_type().is_symlink() {
                return Err(StorageError::PathTraversal);
            }
            let canonical = fs::canonicalize(&candidate)
                .map_err(|error| StorageError::Io(error.to_string()))?;
            if !canonical.starts_with(&root) {
                return Err(StorageError::PathTraversal);
            }
        }
        Ok(candidate)
    }
}

fn create_parent_directories(root: &Path, parent: &Path) -> Result<(), StorageError> {
    let relative_parent = parent
        .strip_prefix(root)
        .map_err(|_| StorageError::PathTraversal)?;
    let mut current = root.to_path_buf();
    for component in relative_parent.components() {
        let Component::Normal(component) = component else {
            return Err(StorageError::PathTraversal);
        };
        let next = current.join(component);
        match fs::symlink_metadata(&next) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                return Err(StorageError::PathTraversal);
            }
            Ok(metadata) if !metadata.is_dir() => {
                return Err(StorageError::Io(
                    "storage parent is not a directory".to_string(),
                ));
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                fs::create_dir(&next).map_err(|error| StorageError::Io(error.to_string()))?;
            }
            Err(error) => return Err(StorageError::Io(error.to_string())),
        }
        let canonical =
            fs::canonicalize(&next).map_err(|error| StorageError::Io(error.to_string()))?;
        if !canonical.starts_with(root) {
            return Err(StorageError::PathTraversal);
        }
        current = canonical;
    }
    Ok(())
}

fn safe_relative_path(relative_path: &str) -> Result<PathBuf, StorageError> {
    let path = Path::new(relative_path);
    let mut safe_path = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Normal(component) => safe_path.push(component),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(StorageError::PathTraversal);
            }
        }
    }
    if safe_path.as_os_str().is_empty() {
        return Err(StorageError::InvalidRequest);
    }
    Ok(safe_path)
}

#[cfg(test)]
mod tests {
    use super::{RuntimeServiceState, StorageError};

    #[test]
    fn rejects_paths_that_leave_the_storage_root() {
        let directory =
            std::env::temp_dir().join(format!("droidnest-storage-test-{}", std::process::id()));
        let services = RuntimeServiceState::new(Some(directory.clone()));

        assert_eq!(
            services.write_storage("../outside.txt", Some("blocked")),
            Err(StorageError::PathTraversal)
        );
        assert_eq!(
            services.write_storage("/outside.txt", Some("blocked")),
            Err(StorageError::PathTraversal)
        );
        let _ = std::fs::remove_dir_all(directory);
    }
}
