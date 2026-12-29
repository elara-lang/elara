use std::path::Path;

use elara::compiler::bytecode::{
    BytecodeInterface, BytecodeLineRun, BytecodeProto, BytecodeTypeTable, encode_container,
    encode_module_payload,
};
use elara::compiler::{Instruction, OP_LOADI, OP_RETURN, OP_YIELD, PROTO_FLAG_MODULE};

use super::{run, run_elarac, status_code};

fn write_file(root: &Path, relative: &str, contents: &str) {
    let path = root.join(relative);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, contents).unwrap();
}

pub fn elarac_compiles_source_to_elac_and_elara_executes_it_identically() {
    let root = std::env::temp_dir().join(format!("elara_cli_bytecode_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    write_file(&root, "helper.ela", "export const H = 1\n");
    write_file(
        &root,
        "main.ela",
        "import \"helper\" as h\nexport const X = 1\n",
    );

    let output = run_elarac(&["main.ela"], &root);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stdout.is_empty());
    assert!(output.stderr.is_empty());
    let bytecode_path = root.join("main.elac");
    assert!(bytecode_path.is_file());

    let source_run = run(&["main.ela"], &root);
    let bytecode_run = run(&["main.elac"], &root);
    assert_eq!(source_run.status.code(), bytecode_run.status.code());
    assert!(source_run.status.success());
    assert_eq!(source_run.stdout, bytecode_run.stdout);
    assert_eq!(source_run.stderr, bytecode_run.stderr);

    let custom_path = root.join("custom.elac");
    let output = run_elarac(&["-o", custom_path.to_str().unwrap(), "main.ela"], &root);
    assert!(output.status.success());
    assert!(custom_path.is_file());
    assert!(run(&["custom.elac"], &root).status.success());

    write_file(&root, "libdir/mod.ela", "export const M = 1\n");
    write_file(
        &root,
        "main_lib.ela",
        "import \"mod\" as m\nexport const Y = 2\n",
    );
    let libdir = root.join("libdir");
    let output = run_elarac(&["--lib", libdir.to_str().unwrap(), "main_lib.ela"], &root);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let output = run(&["--lib", libdir.to_str().unwrap(), "main_lib.elac"], &root);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let output = run(&["main_lib.elac"], &root);
    assert_eq!(status_code(&output), Some(1));
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("Module not found: 'mod'"),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let _ = std::fs::remove_dir_all(&root);
}

fn yield_bytecode() -> Vec<u8> {
    let proto = BytecodeProto {
        source_name: "yield.ela".to_string(),
        name: "module".to_string(),
        num_params: 0,
        is_vararg: 0,
        max_stack_size: 4,
        flags: PROTO_FLAG_MODULE,
        code: vec![
            Instruction::make_asbx(OP_LOADI, 0, 123).0,
            Instruction::make_abc(OP_YIELD, 0, 1, 0).0,
            Instruction::make_abc(OP_RETURN, 0, 1, 0).0,
        ],
        constants: Vec::new(),
        upvalues: Vec::new(),
        line_runs: vec![BytecodeLineRun { line: 1, count: 3 }],
        children: Vec::new(),
    };
    let payload = encode_module_payload(
        &BytecodeTypeTable::default(),
        &BytecodeInterface::default(),
        &proto,
        false,
    )
    .expect("module payload");
    encode_container(&payload, 0)
}

pub fn elara_script_execution_reports_root_yield() {
    let root = std::env::temp_dir().join(format!("elara_cli_yield_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("yield.elac"), yield_bytecode()).unwrap();
    let output = run(&["yield.elac"], &root);
    assert_eq!(status_code(&output), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(stderr, "script yielded at top level\n");
    let _ = std::fs::remove_dir_all(&root);
}

pub fn source_execution_runs_top_level_statements_and_print() {
    let root = std::env::temp_dir().join(format!("elara_cli_print_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(
        root.join("main.ela"),
        "let label = \"sum\"\nvar total = 0\nfor value in [1, 2, 3] {\n    total += value\n}\nprint(\"{label}={total}\")\n",
    )
    .unwrap();
    let output = run(&["main.ela"], &root);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "sum=6\n");
    assert!(output.stderr.is_empty());
    let _ = std::fs::remove_dir_all(&root);
}
