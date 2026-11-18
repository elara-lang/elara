use std::path::PathBuf;

use super::ini::{LibraryError, read_ini_lib_paths, system_ini_path};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchPath {
    pub anchor: String,
    pub directories: Vec<String>,
}

pub fn build_cli_search_path(
    anchor: &str,
    lib_flags: &[String],
    env_path: Option<&str>,
    env_sys_ini: Option<&str>,
) -> Result<SearchPath, LibraryError> {
    let anchor = if anchor.is_empty() { "." } else { anchor };
    let mut directories = Vec::new();
    directories.push(anchor.to_string());
    if !directories.iter().any(|directory| directory == ".") {
        directories.push(".".to_string());
    }
    directories.extend(lib_flags.iter().cloned());
    let local_ini = PathBuf::from(anchor).join("elara.ini");
    directories.extend(read_ini_lib_paths(&local_ini)?);
    if let Some(env_path) = env_path {
        for segment in env_path.split(':') {
            if !segment.is_empty() {
                directories.push(segment.to_string());
            }
        }
    }
    if let Some(system_ini) = system_ini_path(env_sys_ini) {
        directories.extend(read_ini_lib_paths(&system_ini)?);
    }
    Ok(SearchPath {
        anchor: anchor.to_string(),
        directories,
    })
}
