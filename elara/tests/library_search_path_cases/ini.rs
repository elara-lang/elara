use std::path::{Path, PathBuf};
use std::process::Command;

use elara::library::{build_cli_search_path, read_ini_lib_paths};

fn write_file(root: &Path, relative: &str, contents: &str) {
    let path = root.join(relative);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, contents).unwrap();
}

fn path_string(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

pub fn relative_lib_path_resolves_against_the_ini_directory() {
    super::host::run();
    let root = std::env::temp_dir().join(format!("elara_library_ini_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();

    let scripts = root.join("scripts");
    let etc = root.join("etc");
    write_file(
        &root,
        "scripts/elara.ini",
        "  ; local comment\n\t# another comment\n\
         lib_path = ../local_one\n\
         lib_path=../local_two \n\
         lib_path = ../missing_lib\n",
    );
    write_file(
        &root,
        "etc/elara.ini",
        "lib_path = libs\nlib_path = ../system_other\n",
    );
    write_file(&root, "elara.ini", "lib_path = ../cwd_wrong\n");

    let anchor = path_string(&scripts);
    let system_ini = path_string(&etc.join("elara.ini"));
    let lib_flag = path_string(&root.join("flag_lib"));
    let search = build_cli_search_path(
        &anchor,
        std::slice::from_ref(&lib_flag),
        Some(":env_a::env_b:"),
        Some(&system_ini),
    )
    .expect("valid ini files");
    let expected = vec![
        anchor.clone(),
        ".".to_string(),
        lib_flag,
        path_string(&scripts.join("../local_one")),
        path_string(&scripts.join("../local_two")),
        path_string(&scripts.join("../missing_lib")),
        "env_a".to_string(),
        "env_b".to_string(),
        path_string(&etc.join("libs")),
        path_string(&etc.join("../system_other")),
    ];
    assert_eq!(search.anchor, anchor);
    assert_eq!(search.directories, expected);
    assert!(
        !search
            .directories
            .iter()
            .any(|dir| dir.ends_with("cwd_wrong"))
    );

    let no_system =
        build_cli_search_path(&anchor, &[], None, Some("")).expect("system ini skipped");
    assert_eq!(
        no_system.directories,
        vec![
            anchor.clone(),
            ".".to_string(),
            path_string(&scripts.join("../local_one")),
            path_string(&scripts.join("../local_two")),
            path_string(&scripts.join("../missing_lib")),
        ]
    );

    let empty_anchor = root.join("empty");
    std::fs::create_dir_all(&empty_anchor).unwrap();
    let empty_search = build_cli_search_path(&path_string(&empty_anchor), &[], None, Some(""))
        .expect("missing ini is success");
    assert_eq!(
        empty_search.directories,
        vec![path_string(&empty_anchor), ".".to_string()]
    );
    assert!(
        read_ini_lib_paths(&PathBuf::from(&empty_anchor).join("elara.ini"))
            .expect("missing file")
            .is_empty()
    );
    let _ = std::fs::remove_dir_all(&root);
}

pub fn ini_syntax_error_stops_the_cli_before_the_script() {
    let root = std::env::temp_dir().join(format!("elara_library_ini_error_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    write_file(&root, "scripts/main.ela", "@@ invalid script\n");
    let scripts = root.join("scripts");
    let ini_path = scripts.join("elara.ini");
    let script = scripts.join("main.ela");
    for (contents, line, fragment) in [
        ("# comment\nunknown_key = x\n", 2, "unknown directive"),
        ("[section]\n", 1, "expected"),
        ("lib_path = ok\nno_equals\n", 2, "expected"),
        ("lib_path =\n", 1, "cannot be empty"),
    ] {
        std::fs::write(&ini_path, contents).unwrap();
        let error = read_ini_lib_paths(&ini_path).expect_err("syntax error");
        assert_eq!(error.path, path_string(&ini_path));
        assert_eq!(error.line, line, "{contents}");
        assert!(error.message.contains(fragment), "{}", error.message);

        let output = Command::new(env!("CARGO_BIN_EXE_elara"))
            .arg(&script)
            .current_dir(&root)
            .env("ELARA_PATH", "")
            .env("ELARA_SYS_INI", "")
            .output()
            .expect("run elara");
        assert!(!output.status.success(), "{contents}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains(&path_string(&ini_path)), "{stderr}");
        assert!(
            stderr.contains(&format!(":{}:", line)),
            "line {line}: {stderr}"
        );
        assert!(!stderr.contains(&path_string(&script)), "{stderr}");
    }

    std::fs::write(&ini_path, "lib_path = ../ok\n").unwrap();
    let system_ini = root.join("etc/elara.ini");
    write_file(&root, "etc/elara.ini", "unknown = 1\n");
    let output = Command::new(env!("CARGO_BIN_EXE_elara"))
        .arg(&script)
        .current_dir(&root)
        .env("ELARA_PATH", "")
        .env("ELARA_SYS_INI", &system_ini)
        .output()
        .expect("run elara");
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains(&path_string(&system_ini)), "{stderr}");
    assert!(stderr.contains(":1:"), "{stderr}");
    assert!(!stderr.contains(&path_string(&script)), "{stderr}");
    let _ = std::fs::remove_dir_all(&root);
}
