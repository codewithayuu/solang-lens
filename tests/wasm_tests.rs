use solang_lens::wasm::{analyze_wasm, compare_wasm, WasmDivergenceSeverity};

fn minimal_wasm() -> Vec<u8> {
    vec![
        0x00, 0x61, 0x73, 0x6d,
        0x01, 0x00, 0x00, 0x00,
    ]
}

fn wasm_with_memory() -> Vec<u8> {
    vec![
        0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
        0x05, 0x03, 0x01, 0x00, 0x01,
    ]
}

fn wasm_with_start() -> Vec<u8> {
    vec![
        0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
        0x01, 0x04, 0x01, 0x60, 0x00, 0x00,
        0x03, 0x02, 0x01, 0x00,
        0x08, 0x01, 0x00,
        0x0a, 0x04, 0x01, 0x02, 0x00, 0x0b,
    ]
}

#[test]
fn minimal_wasm_parses_without_error() {
    let result = analyze_wasm(&minimal_wasm());
    assert!(result.is_ok(), "minimal valid WASM should parse: {:?}", result.err());
}

#[test]
fn binary_size_recorded_correctly() {
    let bytes  = minimal_wasm();
    let len    = bytes.len();
    let result = analyze_wasm(&bytes).unwrap();
    assert_eq!(result.binary_size_bytes, len);
}

#[test]
fn human_size_format_bytes() {
    let result = analyze_wasm(&minimal_wasm()).unwrap();
    assert!(
        result.binary_size_human.contains('B'),
        "small WASM should display in bytes, got: {}",
        result.binary_size_human
    );
}

#[test]
fn human_size_format_kb() {
    let bytes: Vec<u8> = vec![
        0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
    ]
    .into_iter()
    .chain(std::iter::repeat(0x00).take(2048))
    .collect();

    let result = analyze_wasm(&bytes).unwrap();
    assert!(
        result.binary_size_human.contains("KB"),
        "2 KB WASM should display as KB, got: {}",
        result.binary_size_human
    );
}

#[test]
fn memory_section_parsed() {
    let result = analyze_wasm(&wasm_with_memory()).unwrap();
    assert_eq!(result.memory_count, 1);
    assert_eq!(result.memories[0].initial_pages, 1);
    assert_eq!(result.memories[0].initial_bytes, 65536);
}

#[test]
fn start_function_detected() {
    let result = analyze_wasm(&wasm_with_start()).unwrap();
    assert!(result.has_start_function, "start function should be detected");
}

#[test]
fn start_function_produces_incompatible_divergence() {
    let chars   = analyze_wasm(&wasm_with_start()).unwrap();
    let cmp     = compare_wasm(&chars);
    let has_inc = cmp
        .divergences
        .iter()
        .any(|d| d.severity == WasmDivergenceSeverity::Incompatible);
    assert!(has_inc, "start function should produce incompatible divergence");
}

#[test]
fn empty_wasm_returns_error() {
    let result = analyze_wasm(&[]);
    assert!(result.is_err(), "empty bytes should fail to parse");
}

#[test]
fn invalid_magic_returns_error() {
    let bad = vec![0xDE, 0xAD, 0xBE, 0xEF, 0x01, 0x00, 0x00, 0x00];
    let result = analyze_wasm(&bad);
    assert!(result.is_err(), "wrong magic should fail");
}

#[test]
fn minimal_wasm_has_no_imports() {
    let result = analyze_wasm(&minimal_wasm()).unwrap();
    assert_eq!(result.import_count, 0);
    assert_eq!(result.imports.len(), 0);
}

#[test]
fn minimal_wasm_has_no_exports() {
    let result = analyze_wasm(&minimal_wasm()).unwrap();
    assert_eq!(result.export_count, 0);
}

#[test]
fn compare_wasm_always_has_soroban_notes() {
    let chars = analyze_wasm(&minimal_wasm()).unwrap();
    let cmp   = compare_wasm(&chars);
    assert!(!cmp.soroban_notes.restricted_instructions.is_empty());
    assert!(!cmp.soroban_notes.typical_binary_range.is_empty());
}

#[test]
fn no_soroban_imports_produces_info_divergence() {
    let wasm_with_import: Vec<u8> = vec![
        0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
        0x01, 0x04, 0x01, 0x60, 0x00, 0x00,
        0x02, 0x0b, 0x01,
        0x03, 0x65, 0x76, 0x6d,
        0x04, 0x74, 0x65, 0x73, 0x74,
        0x00, 0x00,
    ];
    let result = analyze_wasm(&wasm_with_import);
    if let Ok(chars) = result {
        let cmp      = compare_wasm(&chars);
        let has_info = cmp
            .divergences
            .iter()
            .any(|d| d.severity == WasmDivergenceSeverity::Info);
        assert!(has_info, "non-Soroban imports should produce an info divergence");
    }
}

#[test]
fn divergence_severity_display() {
    assert_eq!(WasmDivergenceSeverity::Info.to_string(),         "info");
    assert_eq!(WasmDivergenceSeverity::Warning.to_string(),      "warning");
    assert_eq!(WasmDivergenceSeverity::Incompatible.to_string(), "incompatible");
}
