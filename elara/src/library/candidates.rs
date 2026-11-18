use std::path::{Path, PathBuf};

use crate::vm::{ELARA_CAP_NATIVE, ELARA_CAP_SYS_ENV};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModuleCandidateKind {
    Bytecode,
    Source,
    Native,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModuleCandidate {
    pub path: PathBuf,
    pub kind: ModuleCandidateKind,
    pub is_init: bool,
    pub search_root: String,
}

fn with_suffix(base: &Path, suffix: &str) -> PathBuf {
    let mut path = base.as_os_str().to_os_string();
    path.push(suffix);
    PathBuf::from(path)
}

#[must_use]
pub fn candidate_paths(
    directories: &[String],
    key: &str,
    capabilities: u32,
) -> Vec<ModuleCandidate> {
    let mut candidates = Vec::new();
    for directory in directories {
        let base = PathBuf::from(directory).join(key);
        if capabilities & ELARA_CAP_SYS_ENV != 0 {
            candidates.push(ModuleCandidate {
                path: with_suffix(&base, ".elac"),
                kind: ModuleCandidateKind::Bytecode,
                is_init: false,
                search_root: directory.clone(),
            });
            candidates.push(ModuleCandidate {
                path: with_suffix(&base, ".ela"),
                kind: ModuleCandidateKind::Source,
                is_init: false,
                search_root: directory.clone(),
            });
            candidates.push(ModuleCandidate {
                path: base.join("init.elac"),
                kind: ModuleCandidateKind::Bytecode,
                is_init: true,
                search_root: directory.clone(),
            });
            candidates.push(ModuleCandidate {
                path: base.join("init.ela"),
                kind: ModuleCandidateKind::Source,
                is_init: true,
                search_root: directory.clone(),
            });
        }
        if capabilities & ELARA_CAP_NATIVE != 0 {
            candidates.push(ModuleCandidate {
                path: with_suffix(&base, ".so"),
                kind: ModuleCandidateKind::Native,
                is_init: false,
                search_root: directory.clone(),
            });
        }
    }
    candidates
}
