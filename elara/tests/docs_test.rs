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

fn headings(content: &str) -> Vec<(usize, String)> {
    let mut result = Vec::new();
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
        let text = trimmed.trim_start_matches('#').trim().to_string();
        result.push((level, text));
    }
    result
}

#[test]
fn readme_and_readme_pt_have_identical_heading_hierarchy_and_section_order() {
    let en = read("README.md");
    let pt = read("README-PT.md");
    let en_headings = headings(&en);
    let pt_headings = headings(&pt);
    assert_eq!(
        en_headings
            .iter()
            .map(|(level, _)| *level)
            .collect::<Vec<_>>(),
        pt_headings
            .iter()
            .map(|(level, _)| *level)
            .collect::<Vec<_>>()
    );
    let en_sections: Vec<&str> = en_headings
        .iter()
        .filter(|(level, _)| *level == 2)
        .map(|(_, text)| text.as_str())
        .collect();
    let pt_sections: Vec<&str> = pt_headings
        .iter()
        .filter(|(level, _)| *level == 2)
        .map(|(_, text)| text.as_str())
        .collect();
    assert_eq!(
        en_sections,
        vec![
            "Highlights",
            "Overview",
            "Prerequisites",
            "Installation",
            "Quick Start",
            "Usage",
            "Configuration",
            "Project Layout",
            "Development",
            "License",
        ]
    );
    assert_eq!(
        pt_sections,
        vec![
            "Destaques",
            "Visão Geral",
            "Pré-requisitos",
            "Instalação",
            "Início Rápido",
            "Uso",
            "Configuração",
            "Estrutura do Projeto",
            "Desenvolvimento",
            "Licença",
        ]
    );
}

#[test]
fn docs_never_mention_specs_or_spec_numbers() {
    let root = repo_root();
    let mut files = vec![root.join("README.md"), root.join("README-PT.md")];
    for entry in fs::read_dir(root.join("docs")).expect("read docs") {
        let path = entry.expect("entry").path();
        if path.extension().is_some_and(|ext| ext == "md") {
            files.push(path);
        }
    }
    for path in files {
        let content = fs::read_to_string(&path).expect("read doc");
        let lower = content.to_lowercase();
        assert!(
            !lower.contains("specs/"),
            "{} mentions specs/",
            path.display()
        );
        assert!(
            !lower.contains(" spec "),
            "{} mentions spec",
            path.display()
        );
        for token in [
            "000", "001", "002", "003", "004", "005", "006", "007", "008", "009", "010", "011",
            "012", "013", "014", "015", "016", "017", "018", "019", "020", "021", "022", "023",
            "024", "025", "026", "027", "028", "029", "030", "031", "032", "033", "034", "035",
            "036", "037", "038",
        ] {
            assert!(
                !content
                    .split(|c: char| !c.is_ascii_alphanumeric())
                    .any(|word| word == token),
                "{} mentions spec number {token}",
                path.display()
            );
        }
    }
}

#[test]
fn readme_lists_only_enabled_make_targets_and_current_paths() {
    let readme = read("README.md");
    for target in [
        "build",
        "build-linux",
        "test",
        "quality",
        "install",
        "uninstall",
        "install-system",
        "uninstall-system",
    ] {
        assert!(
            readme.contains(&format!("make {target}")),
            "README missing target {target}"
        );
    }
    for disabled in [
        "make install-libs",
        "make package",
        "make build-windows",
        "make deb",
    ] {
        assert!(
            !readme.contains(disabled),
            "README lists disabled target {disabled}"
        );
    }
    assert!(
        !readme
            .lines()
            .any(|line| line.trim() == "make ins" || line.trim().starts_with("make ins ")),
        "README lists disabled target make ins"
    );
    for path in [
        "elara/",
        "demos/",
        "docs/",
        ".make/",
        "target/",
        ".cargo/config.toml",
    ] {
        assert!(readme.contains(path), "README missing path {path}");
    }
    assert!(!readme.contains("bin/"), "README mentions stale bin/ path");
    assert!(!readme.contains("specs/"), "README mentions specs/");
}
