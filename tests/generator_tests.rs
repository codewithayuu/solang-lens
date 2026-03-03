use pretty_assertions::assert_eq;
use solang_lens::{
    compiler::{AbiError, AbiEvent, AbiFunction, AbiParam, ContractAbi},
    generator::SorobanGenerator,
    mapper::TypeMapper,
};

fn make_mapper() -> TypeMapper {
    TypeMapper::new()
}

fn make_function(
    name: &str,
    kind: &str,
    mutability: &str,
    params: Vec<(&str, &str)>,
    returns: Vec<(&str, &str)>,
) -> AbiFunction {
    AbiFunction {
        name: name.to_string(),
        kind: kind.to_string(),
        mutability: mutability.to_string(),
        params: params
            .into_iter()
            .map(|(n, t)| AbiParam { name: n.to_string(), ty: t.to_string() })
            .collect(),
        returns: returns
            .into_iter()
            .map(|(n, t)| AbiParam { name: n.to_string(), ty: t.to_string() })
            .collect(),
    }
}

fn make_contract(name: &str, functions: Vec<AbiFunction>) -> ContractAbi {
    ContractAbi {
        contract_name: name.to_string(),
        functions,
        events: Vec::new(),
        errors: Vec::new(),
    }
}

#[test]
fn generated_contract_has_struct_and_impl() {
    let mapper = make_mapper();
    let gen = SorobanGenerator::new(&mapper);

    let contract = make_contract(
        "Simple",
        vec![make_function(
            "getValue",
            "function",
            "view",
            vec![],
            vec![("_", "uint256")],
        )],
    );

    let generated = gen.generate_contract(&contract);
    assert!(generated.full_source.contains("#[contract]"));
    assert!(generated.full_source.contains("#[contractimpl]"));
    assert!(generated.full_source.contains("pub struct Simple"));
    assert!(generated.full_source.contains("impl Simple"));
}

#[test]
fn view_function_emits_env_param() {
    let mapper = make_mapper();
    let gen = SorobanGenerator::new(&mapper);

    let contract = make_contract(
        "T",
        vec![make_function("read", "function", "view", vec![], vec![("_", "uint256")])],
    );

    let generated = gen.generate_contract(&contract);
    assert!(generated.full_source.contains("env: Env"));
}

#[test]
fn snake_case_conversion() {
    let mapper = make_mapper();
    let gen = SorobanGenerator::new(&mapper);

    let contract = make_contract(
        "MyContract",
        vec![
            make_function("transferFrom", "function", "nonpayable",
                vec![("from", "address"), ("to", "address"), ("amount", "uint256")],
                vec![("_", "bool")],
            ),
        ],
    );

    let generated = gen.generate_contract(&contract);
    assert!(generated.full_source.contains("transfer_from"));
}

#[test]
fn struct_name_is_pascal_case() {
    let mapper = make_mapper();
    let gen = SorobanGenerator::new(&mapper);
    let contract = make_contract("my_token", vec![]);
    let generated = gen.generate_contract(&contract);
    assert_eq!(generated.struct_name, "MyToken");
}

#[test]
fn payable_function_emits_warning() {
    let mapper = make_mapper();
    let gen = SorobanGenerator::new(&mapper);

    let contract = make_contract(
        "T",
        vec![make_function("deposit", "function", "payable", vec![], vec![])],
    );

    let generated = gen.generate_contract(&contract);
    let warnings: usize = generated.functions.iter().map(|f| f.warnings.len()).sum();
    assert!(warnings > 0, "payable function should produce warnings");
    assert!(generated.full_source.contains("WARN"));
}

#[test]
fn precision_loss_in_params_produces_warning() {
    let mapper = make_mapper();
    let gen = SorobanGenerator::new(&mapper);

    let contract = make_contract(
        "T",
        vec![make_function(
            "transfer",
            "function",
            "nonpayable",
            vec![("to", "address"), ("amount", "uint256")],
            vec![("_", "bool")],
        )],
    );

    let generated = gen.generate_contract(&contract);
    let func = &generated.functions[0];
    let has_precision_warn = func.warnings.iter().any(|w| w.contains("precision") || w.contains("precision-loss") || w.contains("WARN"));
    assert!(has_precision_warn || !func.warnings.is_empty(), "uint256 param should produce a warning");
}

#[test]
fn fallback_function_skipped() {
    let mapper = make_mapper();
    let gen = SorobanGenerator::new(&mapper);

    let contract = make_contract(
        "T",
        vec![
            make_function("normal", "function", "view", vec![], vec![]),
            make_function("", "fallback", "nonpayable", vec![], vec![]),
        ],
    );

    let generated = gen.generate_contract(&contract);
    let has_fallback = generated.full_source.contains("fn fallback")
        || generated.full_source.contains("fn ()");
    assert!(!has_fallback, "fallback should be skipped in generated output");
}

#[test]
fn events_generate_comment_stubs() {
    let mapper = make_mapper();
    let gen = SorobanGenerator::new(&mapper);

    let mut contract = make_contract("T", vec![]);
    contract.events = vec![AbiEvent {
        name: "Transfer".to_string(),
        fields: vec![
            AbiParam { name: "from".to_string(), ty: "address".to_string() },
            AbiParam { name: "to".to_string(), ty: "address".to_string() },
            AbiParam { name: "amount".to_string(), ty: "uint256".to_string() },
        ],
    }];

    let generated = gen.generate_contract(&contract);
    assert!(generated.full_source.contains("Transfer"));
    assert!(generated.full_source.contains("env.events()"));
}

#[test]
fn errors_generate_contracterror_enum() {
    let mapper = make_mapper();
    let gen = SorobanGenerator::new(&mapper);

    let mut contract = make_contract("T", vec![]);
    contract.errors = vec![AbiError {
        name: "InsufficientBalance".to_string(),
        fields: vec![
            AbiParam { name: "account".to_string(), ty: "address".to_string() },
            AbiParam { name: "required".to_string(), ty: "uint256".to_string() },
        ],
    }];

    let generated = gen.generate_contract(&contract);
    assert!(generated.full_source.contains("#[contracterror]"));
    assert!(generated.full_source.contains("InsufficientBalance"));
    assert!(generated.full_source.contains("repr(u32)"));
}

#[test]
fn multi_return_produces_tuple() {
    let mapper = make_mapper();
    let gen = SorobanGenerator::new(&mapper);

    let contract = make_contract(
        "T",
        vec![make_function(
            "getAll",
            "function",
            "view",
            vec![],
            vec![("a", "uint256"), ("b", "address"), ("c", "bool")],
        )],
    );

    let generated = gen.generate_contract(&contract);
    let func = &generated.functions[0];
    assert!(
        func.return_type.starts_with('(') && func.return_type.ends_with(')'),
        "multi-return should produce a tuple type, got: {}",
        func.return_type
    );
}

#[test]
fn void_return_maps_to_unit() {
    let mapper = make_mapper();
    let gen = SorobanGenerator::new(&mapper);

    let contract = make_contract(
        "T",
        vec![make_function("doThing", "function", "nonpayable", vec![], vec![])],
    );

    let generated = gen.generate_contract(&contract);
    let func = &generated.functions[0];
    assert_eq!(func.return_type, "()");
}

#[test]
fn imports_deduplicated() {
    let mapper = make_mapper();
    let gen = SorobanGenerator::new(&mapper);

    let contract = make_contract(
        "T",
        vec![
            make_function("f1", "function", "nonpayable",
                vec![("a", "address"), ("b", "address")], vec![]),
            make_function("f2", "function", "nonpayable",
                vec![("c", "address")], vec![("_", "address")]),
        ],
    );

    let generated = gen.generate_contract(&contract);
    let address_import_count = generated
        .imports
        .iter()
        .filter(|i| i.contains("Address"))
        .count();
    assert_eq!(address_import_count, 1, "Address import should appear exactly once");
}

#[test]
fn reserved_keyword_param_sanitized() {
    let mapper = make_mapper();
    let gen = SorobanGenerator::new(&mapper);

    let contract = make_contract(
        "T",
        vec![make_function(
            "setType",
            "function",
            "nonpayable",
            vec![("type", "uint256")],
            vec![],
        )],
    );

    let generated = gen.generate_contract(&contract);
    assert!(
        !generated.full_source.contains(": type"),
        "reserved keyword `type` must be sanitized in param position"
    );
}
