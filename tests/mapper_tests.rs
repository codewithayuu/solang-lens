use pretty_assertions::assert_eq;
use solang_lens::mapper::{MappingFidelity, TypeMapper};

fn mapper() -> TypeMapper {
    TypeMapper::new()
}

#[test]
fn exact_primitives_round_trip() {
    let m = mapper();
    let cases = [
        ("bool",   "bool"),
        ("uint64", "u64"),
        ("uint32", "u32"),
        ("uint16", "u32"),
        ("uint8",  "u32"),
        ("int128", "i128"),
        ("int64",  "i64"),
        ("int32",  "i32"),
        ("int16",  "i32"),
        ("int8",   "i32"),
    ];
    for (sol, expected_sor) in cases {
        let result = m.map_type(sol);
        assert_eq!(
            result.fidelity,
            MappingFidelity::Exact,
            "{} should be exact",
            sol
        );
        assert_eq!(result.soroban, expected_sor, "soroban type mismatch for {}", sol);
    }
}

#[test]
fn precision_loss_large_uints() {
    let m = mapper();
    for ty in ["uint256", "uint128", "int256"] {
        let result = m.map_type(ty);
        assert_eq!(
            result.fidelity,
            MappingFidelity::PrecisionLoss,
            "{} should be precision-loss",
            ty
        );
        assert!(
            result.note.is_some(),
            "{} precision-loss should have a note",
            ty
        );
    }
}

#[test]
fn address_is_semantic_shift() {
    let m = mapper();
    let result = m.map_type("address");
    assert_eq!(result.fidelity, MappingFidelity::SemanticShift);
    assert_eq!(result.soroban, "Address");
    assert!(result.import.is_some());
}

#[test]
fn address_payable_is_semantic_shift() {
    let m = mapper();
    let result = m.map_type("address payable");
    assert_eq!(result.fidelity, MappingFidelity::SemanticShift);
    assert_eq!(result.soroban, "Address");
}

#[test]
fn bytes_fixed_resolves_dynamically() {
    let m = mapper();
    for n in [1u32, 4, 8, 16, 20, 32] {
        let ty = format!("bytes{}", n);
        let result = m.map_type(&ty);
        assert_eq!(
            result.soroban,
            format!("BytesN<{}>", n),
            "bytes{} should map to BytesN<{}>",
            n,
            n
        );
        assert_eq!(result.fidelity, MappingFidelity::Exact);
    }
}

#[test]
fn dynamic_bytes_is_approximation() {
    let m = mapper();
    let result = m.map_type("bytes");
    assert_eq!(result.fidelity, MappingFidelity::Approximation);
    assert_eq!(result.soroban, "Bytes");
}

#[test]
fn string_is_semantic_shift() {
    let m = mapper();
    let result = m.map_type("string");
    assert_eq!(result.fidelity, MappingFidelity::SemanticShift);
    assert_eq!(result.soroban, "String");
}

#[test]
fn mapping_type_parsed_correctly() {
    let m = mapper();
    let result = m.map_type("mapping(address => uint256)");
    assert_eq!(result.fidelity, MappingFidelity::SemanticShift);
    assert_eq!(result.soroban, "Map<Address, i128>");
    assert!(result.import.is_some());
}

#[test]
fn nested_mapping_type() {
    let m = mapper();
    let result = m.map_type("mapping(address => mapping(bytes32 => uint256))");
    assert_eq!(result.fidelity, MappingFidelity::SemanticShift);
    assert!(result.soroban.contains("Map"));
}

#[test]
fn dynamic_array_resolved() {
    let m = mapper();
    let result = m.map_type("address[]");
    assert_eq!(result.fidelity, MappingFidelity::Approximation);
    assert_eq!(result.soroban, "Vec<Address>");
}

#[test]
fn uint_dynamic_range_coverage() {
    let m = mapper();
    let large_cases = [
        ("uint192", MappingFidelity::PrecisionLoss),
        ("uint224", MappingFidelity::PrecisionLoss),
        ("int192",  MappingFidelity::PrecisionLoss),
    ];
    for (ty, expected) in large_cases {
        let result = m.map_type(ty);
        assert_eq!(result.fidelity, expected, "{} fidelity mismatch", ty);
    }
}

#[test]
fn unknown_type_is_unmappable() {
    let m = mapper();
    let result = m.map_type("SomeCustomStruct");
    assert_eq!(result.fidelity, MappingFidelity::Unmappable);
    assert_eq!(result.soroban, "—");
}

#[test]
fn storage_ref_strips_prefix() {
    let m = mapper();
    let result = m.map_type("storage address");
    assert_eq!(result.fidelity, MappingFidelity::SemanticShift);
    assert!(result.soroban.contains("Address"));
}

#[test]
fn table_has_minimum_entry_count() {
    let m = mapper();
    assert!(
        m.full_table().len() >= 20,
        "type table should have at least 20 entries, got {}",
        m.full_table().len()
    );
}

#[test]
fn all_table_entries_have_soroban_type() {
    let m = mapper();
    for (key, mapping) in m.full_table() {
        assert!(
            !mapping.soroban.is_empty(),
            "entry `{}` has empty soroban type",
            key
        );
    }
}

#[test]
fn precision_loss_entries_have_notes() {
    let m = mapper();
    for (key, mapping) in m.full_table() {
        if mapping.fidelity == MappingFidelity::PrecisionLoss {
            assert!(
                mapping.note.is_some(),
                "precision-loss entry `{}` is missing a note",
                key
            );
        }
    }
}

#[test]
fn map_params_preserves_order() {
    use solang_lens::compiler::AbiParam;
    let m = mapper();
    let params = vec![
        AbiParam { name: "a".to_string(), ty: "address".to_string() },
        AbiParam { name: "b".to_string(), ty: "uint256".to_string() },
        AbiParam { name: "c".to_string(), ty: "bool".to_string() },
    ];
    let mapped = m.map_params(&params);
    assert_eq!(mapped.len(), 3);
    assert_eq!(mapped[0].original.name, "a");
    assert_eq!(mapped[1].original.name, "b");
    assert_eq!(mapped[2].original.name, "c");
    assert_eq!(mapped[2].mapping.soroban, "bool");
}
