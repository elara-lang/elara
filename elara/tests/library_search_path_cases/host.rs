use core::ffi::CStr;
use core::ptr::{null, null_mut};
use std::ffi::CString;
use std::path::PathBuf;

use elara::ffi::{ElaraState, FfiStatus};
use elara::library::{ModuleCandidateKind, candidate_paths};
use elara::vm::{ELARA_CAP_NATIVE, ELARA_CAP_SYS_ENV};

fn last_error(state: *mut ElaraState) -> String {
    unsafe { CStr::from_ptr(elara::elara_last_error(state)) }
        .to_string_lossy()
        .into_owned()
}

pub fn run() {
    let state = elara::elara_open();
    assert!(!state.is_null());
    let empty = CString::new("").unwrap();
    let one = CString::new("dir/one").unwrap();
    let two = CString::new("../dir/two").unwrap();

    assert_eq!(
        elara::elara_add_module_search_dir(null_mut(), one.as_ptr()),
        FfiStatus::ErrModule
    );
    assert_eq!(
        elara::elara_add_module_search_dir(state, null()),
        FfiStatus::ErrModule
    );
    assert!(last_error(state).contains("Invalid module search directory"));
    assert_eq!(
        elara::elara_add_module_search_dir(state, empty.as_ptr()),
        FfiStatus::ErrModule
    );
    assert!(last_error(state).contains("Invalid module search directory"));
    // SAFETY: `state` is a live state pointer.
    unsafe {
        assert!((*state).module_search_dirs.is_empty());
        assert!((*state).module_anchor.is_none());
    }
    for directory in [&one, &two, &one] {
        assert_eq!(
            elara::elara_add_module_search_dir(state, directory.as_ptr()),
            FfiStatus::Ok
        );
    }
    // SAFETY: `state` is a live state pointer.
    unsafe {
        assert_eq!(
            (*state).module_search_dirs,
            ["dir/one", "../dir/two", "dir/one"]
        );
    }

    elara::elara_set_module_anchor(state, null());
    // SAFETY: `state` is a live state pointer.
    unsafe {
        assert!((*state).module_anchor.is_none());
    }
    elara::elara_set_module_anchor(state, one.as_ptr());
    // SAFETY: `state` is a live state pointer.
    unsafe {
        assert_eq!((*state).module_anchor.as_deref(), Some("dir/one"));
    }
    elara::elara_set_module_anchor(state, empty.as_ptr());
    // SAFETY: `state` is a live state pointer.
    unsafe {
        assert!((*state).module_anchor.is_none());
    }
    elara::elara_set_module_anchor(state, two.as_ptr());
    // SAFETY: `state` is a live state pointer.
    unsafe {
        assert_eq!((*state).module_anchor.as_deref(), Some("../dir/two"));
    }
    elara::elara_set_module_anchor(null_mut(), one.as_ptr());
    elara::elara_close(state);

    let directories = vec!["base".to_string()];
    let filesystem = candidate_paths(&directories, "pkg/mod", ELARA_CAP_SYS_ENV);
    let paths_and_kinds: Vec<(PathBuf, ModuleCandidateKind, bool)> = filesystem
        .into_iter()
        .map(|candidate| (candidate.path, candidate.kind, candidate.is_init))
        .collect();
    assert_eq!(
        paths_and_kinds,
        vec![
            (
                PathBuf::from("base/pkg/mod.elac"),
                ModuleCandidateKind::Bytecode,
                false
            ),
            (
                PathBuf::from("base/pkg/mod.ela"),
                ModuleCandidateKind::Source,
                false
            ),
            (
                PathBuf::from("base/pkg/mod/init.elac"),
                ModuleCandidateKind::Bytecode,
                true
            ),
            (
                PathBuf::from("base/pkg/mod/init.ela"),
                ModuleCandidateKind::Source,
                true
            ),
        ]
    );
    let with_native = candidate_paths(
        &directories,
        "pkg/mod",
        ELARA_CAP_SYS_ENV | ELARA_CAP_NATIVE,
    );
    assert_eq!(
        with_native.last().map(|candidate| candidate.kind),
        Some(ModuleCandidateKind::Native)
    );
    assert_eq!(
        with_native.last().map(|candidate| candidate.path.clone()),
        Some(PathBuf::from("base/pkg/mod.so"))
    );
    assert!(
        candidate_paths(&directories, "pkg/mod", 0).is_empty(),
        "capability-free lookups yield no candidates"
    );
}
