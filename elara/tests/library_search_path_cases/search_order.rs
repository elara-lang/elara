use std::path::Path;
use std::process::Command;

fn write_file(root: &Path, relative: &str, contents: &str) {
    let path = root.join(relative);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, contents).unwrap();
}

fn valid_module(root: &Path, relative: &str) {
    write_file(root, relative, "export const W = 1\n");
}

fn shadowed(root: &Path, relative: &str) {
    write_file(root, relative, "@@ invalid source\n");
}

pub fn run() {
    let root =
        std::env::temp_dir().join(format!("elara_library_search_order_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();

    valid_module(&root, "scripts/m_script.ela");
    shadowed(&root, "m_script.ela");
    shadowed(&root, "libflag/m_script.ela");
    shadowed(&root, "local_ini_lib/m_script.ela");
    shadowed(&root, "env1/m_script.ela");
    shadowed(&root, "env2/m_script.ela");
    shadowed(&root, "etc/libs/m_script.ela");

    valid_module(&root, "libflag/m_lib.ela");
    shadowed(&root, "local_ini_lib/m_lib.ela");
    shadowed(&root, "env1/m_lib.ela");
    shadowed(&root, "env2/m_lib.ela");
    shadowed(&root, "etc/libs/m_lib.ela");

    valid_module(&root, "local_ini_lib/m_local.ela");
    shadowed(&root, "env1/m_local.ela");
    shadowed(&root, "env2/m_local.ela");
    shadowed(&root, "etc/libs/m_local.ela");

    valid_module(&root, "env1/m_env.ela");
    shadowed(&root, "env2/m_env.ela");
    shadowed(&root, "etc/libs/m_env.ela");

    valid_module(&root, "env2/m_env2.ela");
    shadowed(&root, "etc/libs/m_env2.ela");

    valid_module(&root, "etc/libs/m_sys.ela");
    valid_module(&root, "dotmod.ela");

    write_file(
        &root,
        "scripts/elara.ini",
        "# local library configuration\nlib_path = ../local_ini_lib\n",
    );
    write_file(
        &root,
        "etc/elara.ini",
        "; system library configuration\nlib_path = libs\n",
    );
    write_file(
        &root,
        "scripts/main.ela",
        "import \"m_script\" as a\n\
         import \"m_lib\" as b\n\
         import \"m_local\" as c\n\
         import \"m_env\" as d\n\
         import \"m_env2\" as e\n\
         import \"m_sys\" as f\n\
         import \"dotmod\" as g\n",
    );

    let script = root.join("scripts/main.ela");
    let lib_flag = root.join("libflag");
    let env1 = root.join("env1");
    let env2 = root.join("env2");
    let system_ini = root.join("etc/elara.ini");
    let output = Command::new(env!("CARGO_BIN_EXE_elara"))
        .arg("--lib")
        .arg(&lib_flag)
        .arg(&script)
        .current_dir(&root)
        .env(
            "ELARA_PATH",
            format!("{}:{}::", env1.display(), env2.display()),
        )
        .env("ELARA_SYS_INI", &system_ini)
        .output()
        .expect("run elara");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "stdout: {stdout}\nstderr: {stderr}"
    );
    assert!(stdout.is_empty(), "stdout: {stdout}");
    let _ = std::fs::remove_dir_all(&root);
}
