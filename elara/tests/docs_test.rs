use std::fs;
use std::path::{Path, PathBuf};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("repository root")
        .to_path_buf()
}

fn read(relative: &str) -> String {
    fs::read_to_string(repo_root().join(relative))
        .unwrap_or_else(|error| panic!("failed to read {relative}: {error}"))
}

fn heading_levels(content: &str) -> Vec<usize> {
    let mut levels = Vec::new();
    let mut fenced = false;
    for line in content.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") {
            fenced = !fenced;
            continue;
        }
        if fenced || !trimmed.starts_with('#') {
            continue;
        }
        let level = trimmed.chars().take_while(|c| *c == '#').count();
        levels.push(level);
    }
    levels
}

fn fenced_blocks(content: &str) -> Vec<String> {
    let mut blocks = Vec::new();
    let mut current: Option<String> = None;
    for line in content.lines() {
        if line.trim_start().starts_with("```") {
            if let Some(mut block) = current.take() {
                block.push('\n');
                blocks.push(block);
            } else {
                current = Some(String::new());
            }
            continue;
        }
        if let Some(block) = current.as_mut() {
            block.push_str(line);
            block.push('\n');
        }
    }
    blocks
}

#[test]
fn docs_guides_and_pt_translations_exist_and_have_matching_headings() {
    let docs = repo_root().join("docs");
    let entries = fs::read_dir(&docs).expect("read docs directory");
    let mut english = Vec::new();
    for entry in entries {
        let path = entry.expect("docs entry").path();
        let name = path.file_name().unwrap().to_str().unwrap().to_string();
        if name.ends_with(".md") && !name.ends_with("-PT.md") {
            english.push(name);
        }
    }
    english.sort();
    assert!(!english.is_empty(), "no docs guides found");
    for name in english {
        let pt_name = name.trim_end_matches(".md").to_string() + "-PT.md";
        let english_headings = heading_levels(&read(&format!("docs/{name}")));
        let pt_headings = heading_levels(&read(&format!("docs/{pt_name}")));
        assert_eq!(
            english_headings, pt_headings,
            "heading hierarchy mismatch between {name} and {pt_name}"
        );
    }
}

#[test]
fn docs_code_blocks_and_commands_match_between_languages() {
    let docs = repo_root().join("docs");
    let entries = fs::read_dir(&docs).expect("read docs directory");
    let mut english = Vec::new();
    for entry in entries {
        let path = entry.expect("docs entry").path();
        let name = path.file_name().unwrap().to_str().unwrap().to_string();
        if name.ends_with(".md") && !name.ends_with("-PT.md") {
            english.push(name);
        }
    }
    english.sort();
    for name in english {
        let pt_name = name.trim_end_matches(".md").to_string() + "-PT.md";
        assert_eq!(
            fenced_blocks(&read(&format!("docs/{name}"))),
            fenced_blocks(&read(&format!("docs/{pt_name}"))),
            "code block mismatch between {name} and {pt_name}"
        );
    }
}

#[test]
fn language_reference_covers_every_keyword_type_operator_and_stdlib_module_name() {
    let reference = read("docs/language-reference.md");
    for keyword in [
        "and", "as", "break", "const", "continue", "defer", "else", "enum", "export", "false",
        "fn", "for", "if", "import", "in", "let", "loop", "match", "nil", "not", "or", "return",
        "self", "struct", "true", "type", "var", "while", "yield",
    ] {
        assert!(
            reference.contains(&format!("`{keyword}`")) || reference.contains(keyword),
            "missing keyword {keyword}"
        );
    }
    for ty in [
        "any", "nil", "bool", "int", "float", "string", "array", "table", "tuple", "function",
        "fiber", "userdata", "struct", "enum",
    ] {
        assert!(reference.contains(ty), "missing type {ty}");
    }
    for operator in [
        "+", "-", "*", "/", "%", "**", "&", "|", "^", "<<", ">>", "==", "!=", "<", "<=", ">", ">=",
        "and", "or", "not", "??", "?:", "in", "#", "=", "+=", "-=", "*=", "/=", "%=", "**=", "&=",
        "|=", "^=", "<<=", ">>=", "..", "..=", "...", "->",
    ] {
        assert!(reference.contains(operator), "missing operator {operator}");
    }
    for module in [
        "math", "string", "array", "table", "bit", "sys", "fiber", "gc",
    ] {
        assert!(reference.contains(module), "missing stdlib module {module}");
    }
    for flag in [
        "-e",
        "--gas",
        "--mem-limit",
        "--sandbox",
        "--lib",
        "--disasm",
        "--version",
        "-v",
        "--help",
        "-h",
        "--",
        "-o",
        "--strip",
        "--check",
    ] {
        assert!(reference.contains(flag), "missing CLI flag {flag}");
    }
}
