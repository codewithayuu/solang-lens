use solang_lens::{
    compiler::{AbiFunction, AbiParam, CompilationOutput, ContractAbi},
    generator::SorobanGenerator,
    mapper::TypeMapper,
    report::{build_diff_report, ReportBuilder},
};

fn empty_output(name: &str) -> CompilationOutput {
    CompilationOutput {
        source_file: format!("{}.sol", name),
        contracts:   Vec::new(),
        diagnostics: Vec::new(),
        wasm_blobs:  Vec::new(),
    }
}

fn output_with_contracts(name: &str, contracts: Vec<ContractAbi>) -> CompilationOutput {
    CompilationOutput {
        source_file: format!("{}.sol", name),
        contracts,
        diagnostics: Vec::new(),
        wasm_blobs:  Vec::new(),
    }
}

fn simple_contract(contract_name: &str, fn_names: &[&str]) -> ContractAbi {
    ContractAbi {
        contract_name: contract_name.to_string(),
        functions: fn_names
            .iter()
            .map(|n| AbiFunction {
                name:       n.to_string(),
                kind:       "function".to_string(),
                mutability: "nonpayable".to_string(),
                params:     vec![],
                returns:    vec![],
            })
            .collect(),
        events: Vec::new(),
        errors: Vec::new(),
    }
}

fn simple_contract_with_types(contract_name: &str, params: Vec<(&str, &str)>) -> ContractAbi {
    ContractAbi {
        contract_name: contract_name.to_string(),
        functions: vec![AbiFunction {
            name:       "func".to_string(),
            kind:       "function".to_string(),
            mutability: "nonpayable".to_string(),
            params:     params
                .into_iter()
                .map(|(n, t)| AbiParam { name: n.to_string(), ty: t.to_string() })
                .collect(),
            returns:    vec![],
        }],
        events: Vec::new(),
        errors: Vec::new(),
    }
}

fn make_builder<'a>(mapper: &'a TypeMapper, gen: &'a SorobanGenerator<'a>) -> ReportBuilder<'a> {
    ReportBuilder::new(mapper, gen)
}

#[test]
fn empty_compilation_produces_empty_report() {
    let mapper  = TypeMapper::new();
    let gen     = SorobanGenerator::new(&mapper);
    let builder = make_builder(&mapper, &gen);
    let output  = empty_output("empty");
    let report  = builder.build(&output);

    assert_eq!(report.contracts.len(), 0);
    assert!(!report.global_notes.is_empty(), "global notes should always be present");
}

#[test]
fn type_gaps_detected_for_uint256() {
    let mapper   = TypeMapper::new();
    let gen      = SorobanGenerator::new(&mapper);
    let builder  = make_builder(&mapper, &gen);
    let contract = simple_contract_with_types("T", vec![("amount", "uint256")]);
    let output   = output_with_contracts("t", vec![contract]);
    let report   = builder.build(&output);

    let gaps = &report.contracts[0].type_gaps;
    assert!(!gaps.is_empty(), "uint256 param should produce type gaps");

    let uint256_gap = gaps.iter().find(|g| g.solidity_type == "uint256");
    assert!(uint256_gap.is_some(), "uint256 gap should be present");
    assert!(
        uint256_gap.unwrap().functions_affected.contains(&"func".to_string()),
        "gap should reference the affected function"
    );
}

#[test]
fn no_type_gaps_for_exact_types() {
    let mapper   = TypeMapper::new();
    let gen      = SorobanGenerator::new(&mapper);
    let builder  = make_builder(&mapper, &gen);
    let contract = simple_contract_with_types(
        "T",
        vec![("flag", "bool"), ("count", "uint64")],
    );
    let output  = output_with_contracts("t", vec![contract]);
    let report  = builder.build(&output);

    let gaps = &report.contracts[0].type_gaps;
    assert!(
        gaps.is_empty(),
        "bool and uint64 should produce no type gaps, got: {:?}",
        gaps.iter().map(|g| &g.solidity_type).collect::<Vec<_>>()
    );
}

#[test]
fn fallback_function_produces_abi_delta() {
    let mapper  = TypeMapper::new();
    let gen     = SorobanGenerator::new(&mapper);
    let builder = make_builder(&mapper, &gen);

    let mut contract = simple_contract("T", &[]);
    contract.functions.push(AbiFunction {
        name:       String::new(),
        kind:       "fallback".to_string(),
        mutability: "nonpayable".to_string(),
        params:     vec![],
        returns:    vec![],
    });

    let output = output_with_contracts("t", vec![contract]);
    let report = builder.build(&output);
    let deltas = &report.contracts[0].abi_deltas;

    let missing = deltas
        .iter()
        .any(|d| matches!(d.kind, solang_lens::report::AbiDeltaKind::MissingInSoroban));
    assert!(missing, "fallback should produce a MissingInSoroban delta");
}

#[test]
fn constructor_produces_semantic_change_delta() {
    let mapper  = TypeMapper::new();
    let gen     = SorobanGenerator::new(&mapper);
    let builder = make_builder(&mapper, &gen);

    let mut contract = simple_contract("T", &[]);
    contract.functions.push(AbiFunction {
        name:       "constructor".to_string(),
        kind:       "constructor".to_string(),
        mutability: "nonpayable".to_string(),
        params:     vec![],
        returns:    vec![],
    });

    let output = output_with_contracts("t", vec![contract]);
    let report = builder.build(&output);
    let deltas = &report.contracts[0].abi_deltas;

    let semantic = deltas
        .iter()
        .any(|d| matches!(d.kind, solang_lens::report::AbiDeltaKind::SemanticChange));
    assert!(semantic, "constructor should produce a SemanticChange delta");
}

#[test]
fn summary_score_is_100_for_exact_contract() {
    let mapper   = TypeMapper::new();
    let gen      = SorobanGenerator::new(&mapper);
    let builder  = make_builder(&mapper, &gen);
    let contract = simple_contract_with_types("T", vec![("flag", "bool")]);
    let output   = output_with_contracts("t", vec![contract]);
    let report   = builder.build(&output);
    let summary  = &report.contracts[0].summary;

    assert!(
        summary.mapping_score >= 90.0,
        "all-exact contract should score >= 90, got {}",
        summary.mapping_score
    );
}

#[test]
fn summary_counts_precision_loss() {
    let mapper   = TypeMapper::new();
    let gen      = SorobanGenerator::new(&mapper);
    let builder  = make_builder(&mapper, &gen);
    let contract = simple_contract_with_types(
        "T",
        vec![("amount", "uint256"), ("other", "int256")],
    );
    let output  = output_with_contracts("t", vec![contract]);
    let report  = builder.build(&output);
    let summary = &report.contracts[0].summary;

    assert!(
        summary.precision_loss_count > 0,
        "uint256/int256 params should increment precision_loss_count"
    );
}

#[test]
fn calling_convention_auth_note_always_present() {
    let mapper   = TypeMapper::new();
    let gen      = SorobanGenerator::new(&mapper);
    let builder  = make_builder(&mapper, &gen);
    let contract = simple_contract("T", &["doSomething"]);
    let output   = output_with_contracts("t", vec![contract]);
    let report   = builder.build(&output);
    let notes    = &report.contracts[0].calling_convention_notes;

    let has_auth = notes
        .iter()
        .any(|n| n.solidity_construct.contains("msg.sender"));
    assert!(has_auth, "msg.sender calling convention note should always be emitted");
}

#[test]
fn diff_identical_outputs_no_delta() {
    let contract = simple_contract("Token", &["transfer", "balanceOf"]);
    let output_a = output_with_contracts("a", vec![contract.clone()]);
    let output_b = output_with_contracts("b", vec![contract]);
    let diff     = build_diff_report(&output_a, &output_b);

    assert!(diff.contracts_only_in_a.is_empty());
    assert!(diff.contracts_only_in_b.is_empty());
    assert_eq!(diff.shared_contracts.len(), 1);
    assert!(diff.shared_contracts[0].functions_only_in_a.is_empty());
    assert!(diff.shared_contracts[0].functions_only_in_b.is_empty());
    assert!(diff.shared_contracts[0].signature_changes.is_empty());
}

#[test]
fn diff_detects_missing_contract() {
    let ca = simple_contract("TokenA", &["mint"]);
    let cb = simple_contract("TokenB", &["burn"]);

    let output_a = output_with_contracts("a", vec![ca]);
    let output_b = output_with_contracts("b", vec![cb]);
    let diff     = build_diff_report(&output_a, &output_b);

    assert!(diff.contracts_only_in_a.contains(&"TokenA".to_string()));
    assert!(diff.contracts_only_in_b.contains(&"TokenB".to_string()));
}

#[test]
fn diff_detects_added_function() {
    let ca = simple_contract("Token", &["transfer"]);
    let mut cb = simple_contract("Token", &["transfer"]);
    cb.functions.push(AbiFunction {
        name:       "approve".to_string(),
        kind:       "function".to_string(),
        mutability: "nonpayable".to_string(),
        params:     vec![],
        returns:    vec![],
    });

    let output_a = output_with_contracts("a", vec![ca]);
    let output_b = output_with_contracts("b", vec![cb]);
    let diff     = build_diff_report(&output_a, &output_b);

    let shared = &diff.shared_contracts[0];
    assert!(
        shared.functions_only_in_b.contains(&"approve".to_string()),
        "approve should appear in functions_only_in_b"
    );
}

#[test]
fn render_text_report_contains_all_sections() {
    let mapper   = TypeMapper::new();
    let gen      = SorobanGenerator::new(&mapper);
    let builder  = make_builder(&mapper, &gen);
    let contract = simple_contract_with_types(
        "Token",
        vec![("to", "address"), ("amount", "uint256")],
    );
    let output  = output_with_contracts("token", vec![contract]);
    let report  = builder.build(&output);
    let text    = solang_lens::report::render_text_report(&report);

    assert!(text.contains("Summary"));
    assert!(text.contains("Type System Gaps"));
    assert!(text.contains("Global Notes"));
    assert!(text.contains("Token"));
}

#[test]
fn render_text_diff_shows_markers() {
    let ca = simple_contract("Token", &["transfer", "approve"]);
    let cb = simple_contract("Token", &["transfer", "burn"]);

    let output_a = output_with_contracts("a", vec![ca]);
    let output_b = output_with_contracts("b", vec![cb]);
    let diff     = build_diff_report(&output_a, &output_b);
    let text     = solang_lens::report::render_text_diff(&diff);

    assert!(text.contains("only in A") || text.contains("─ only in A"));
    assert!(text.contains("only in B") || text.contains("+ only in B"));
}
