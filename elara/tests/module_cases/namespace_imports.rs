use elara::compiler::{CompiledImportBindingKind, MemoryModuleLoader, compile_source_with_loader};
use elara::status::ElaraStatus;

pub fn namespace_imports_infer_aliases_and_reject_invalid_or_duplicate_names() {
    let piece = compile_source_with_loader(
        "export type Piece = struct { id: int }\n",
        &mut MemoryModuleLoader::new(),
    )
    .expect("piece interface compiles");
    let mut loader = MemoryModuleLoader::new();
    loader.insert_source("vec/geom", "export let value = 1\n");
    loader.insert_source("lib/math_ext", "export const LIMIT = 2\n");
    loader.insert_bytecode("a/b", piece.interface.clone());
    loader.insert_source("other/pkg", "export let other = 3\n");
    loader.insert_source("extra/dir/init", "export let leaf = 4\n");
    loader.insert_source("vec/weird-name", "export let weird = 5\n");
    loader.insert_source("other/geom", "export let other_geom = 6\n");

    let source = "\
let first = geom\n\
import \"vec/geom\"\n\
import \"lib/math_ext.ela\"\n\
import \"a/b.elac\"\n\
import \"other/pkg\" as custom\n\
import \"extra/dir/init.ela\"\n\
import \"vec/weird-name\" as okay\n\
";
    let compiled =
        compile_source_with_loader(source, &mut loader).expect("namespace imports compile");
    assert_eq!(compiled.imports.len(), 6);
    for (index, expected_key, expected_specifier, expected_alias, expected_register) in [
        (0, "vec/geom", "vec/geom", "geom", Some(1)),
        (1, "lib/math_ext", "lib/math_ext.ela", "math_ext", Some(2)),
        (2, "a/b", "a/b.elac", "b", Some(3)),
        (3, "other/pkg", "other/pkg", "custom", Some(4)),
        (4, "extra/dir/init", "extra/dir/init.ela", "init", Some(5)),
        (5, "vec/weird-name", "vec/weird-name", "okay", Some(6)),
    ] {
        let import = &compiled.imports[index];
        assert_eq!(import.key, expected_key);
        assert_eq!(import.specifier, expected_specifier);
        assert_eq!(import.bindings.len(), 1);
        let binding = &import.bindings[0];
        assert_eq!(binding.local_name, expected_alias);
        assert_eq!(binding.export_name, None);
        assert_eq!(binding.kind, CompiledImportBindingKind::Namespace);
        assert_eq!(binding.register, expected_register);
    }
    for (name, register) in [
        ("geom", 1),
        ("math_ext", 2),
        ("b", 3),
        ("custom", 4),
        ("init", 5),
        ("okay", 6),
    ] {
        assert_eq!(compiled.binding(name).expect(name).register, Some(register));
    }
    assert_eq!(compiled.binding("first").expect("first").register, Some(7));
    assert_eq!(compiled.register_count, 8);
    assert!(compiled.imports[0].bindings[0].register.is_some());

    for (source, specifier) in [
        ("import \"vec/geom-utils\"\n", "vec/geom-utils"),
        ("import \"vec/1geom\"\n", "vec/1geom"),
        ("import \"vec/if\"\n", "vec/if"),
        ("import \"vec/\"\n", "vec/"),
    ] {
        let error = compile_source_with_loader(source, &mut loader)
            .expect_err("invalid inferred alias must fail");
        assert_eq!(error.status, ElaraStatus::ErrSyntax, "source={source}");
        assert_eq!(
            error.message,
            format!("Cannot infer alias for import '{specifier}'; use 'as'"),
            "source={source}"
        );
    }

    for (source, duplicate) in [
        ("import \"vec/geom\"\nimport \"other/geom\"\n", "geom"),
        (
            "import \"vec/geom\" as ns\nimport \"other/pkg\" as ns\n",
            "ns",
        ),
        (
            "import { value as same } from \"vec/geom\"\nimport { LIMIT as same } from \"lib/math_ext\"\n",
            "same",
        ),
        (
            "import \"vec/geom\" as value\nimport { value } from \"vec/geom\"\n",
            "value",
        ),
        ("import { value, value } from \"vec/geom\"\n", "value"),
        (
            "import { value as same, LIMIT as same } from \"vec/geom\"\n",
            "same",
        ),
    ] {
        let error = compile_source_with_loader(source, &mut loader)
            .expect_err("duplicate import name must fail");
        assert_eq!(error.status, ElaraStatus::ErrSyntax, "source={source}");
        assert_eq!(
            error.message,
            format!("Duplicate import '{duplicate}'"),
            "source={source}"
        );
    }
}
