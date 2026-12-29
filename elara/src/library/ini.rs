use core::fmt;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryError {
    pub path: String,
    pub line: usize,
    pub message: String,
}

impl fmt::Display for LibraryError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.line > 0 {
            write!(formatter, "{}:{}: {}", self.path, self.line, self.message)
        } else {
            write!(formatter, "{}: {}", self.path, self.message)
        }
    }
}

impl std::error::Error for LibraryError {}

#[must_use]
pub fn system_ini_path(env_sys_ini: Option<&str>) -> Option<PathBuf> {
    match env_sys_ini {
        Some("") => None,
        Some(path) => Some(PathBuf::from(path)),
        None => Some(PathBuf::from("/etc/elara/elara.ini")),
    }
}

pub fn read_ini_lib_paths(path: &Path) -> Result<Vec<String>, LibraryError> {
    let source = match std::fs::read_to_string(path) {
        Ok(source) => source,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => {
            return Err(LibraryError {
                path: path.display().to_string(),
                line: 1,
                message: format!("cannot read elara.ini: {error}"),
            });
        }
    };
    let ini_dir = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut paths = Vec::new();
    for (index, raw) in source.lines().enumerate() {
        let line = index + 1;
        let trimmed = raw.trim_start();
        if trimmed.trim().is_empty() || trimmed.starts_with(';') || trimmed.starts_with('#') {
            continue;
        }
        let Some((key, value)) = raw.split_once('=') else {
            return Err(LibraryError {
                path: path.display().to_string(),
                line,
                message: "expected 'lib_path = <dir>'".to_string(),
            });
        };
        let key = key.trim();
        if key != "lib_path" {
            return Err(LibraryError {
                path: path.display().to_string(),
                line,
                message: format!("unknown directive '{key}'"),
            });
        }
        let value = value.trim();
        if value.is_empty() {
            return Err(LibraryError {
                path: path.display().to_string(),
                line,
                message: "lib_path value cannot be empty".to_string(),
            });
        }
        let resolved = if Path::new(value).is_absolute() {
            PathBuf::from(value)
        } else {
            ini_dir.join(value)
        };
        paths.push(resolved.to_string_lossy().into_owned());
    }
    Ok(paths)
}
