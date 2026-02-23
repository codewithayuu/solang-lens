use crate::compiler::{AbiFunction, CompilationOutput, ContractAbi, WasmBlob};
use crate::generator::{GeneratedContract, GeneratedFunction, SorobanGenerator};
use crate::mapper::{MappingFidelity, TypeMapper};
use crate::wasm::{analyze_wasm, compare_wasm, render_wasm_text, WasmComparison};
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use std::fmt::Write as FmtWrite;

#[derive(Debug, Serialize, Deserialize)]
pub struct TypeGap {
    pub solidity_type: String,
    pub soroban_type: String,
    pub fidelity: String,
    pub functions_affected: Vec<String>,
    pub note: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct AbiDelta {
    pub kind: AbiDeltaKind,
    pub name: String,
    pub signature: String,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum AbiDeltaKind {
    MissingInSoroban,
    SignatureChanged,
    SemanticChange,
}

impl std::fmt::Display for AbiDeltaKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AbiDeltaKind::MissingInSoroban => write!(f, "missing-in-soroban"),
            AbiDeltaKind::SignatureChanged => write!(f, "signature-changed"),
            AbiDeltaKind::SemanticChange => write!(f, "semantic-change"),
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct CallingConventionNote {
    pub category: String,
    pub solidity_construct: String,
    pub soroban_equivalent: Option<String>,
    pub explanation: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ContractReport {
    pub contract_name: String,
    pub type_gaps: Vec<TypeGap>,
    pub abi_deltas: Vec<AbiDelta>,
    pub calling_convention_notes: Vec<CallingConventionNote>,
    pub wasm_analysis: Option<WasmComparison>,
    pub summary: ReportSummary,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ReportSummary {
    pub total_functions: usize,
    pub cleanly_mappable: usize,
    pub precision_loss_count: usize,
    pub semantic_shift_count: usize,
    pub unmappable_count: usize,
    pub missing_in_soroban: usize,
    pub mapping_score: f32,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct DivergenceReport {
    pub source_file: String,
    pub contracts: Vec<ContractReport>,
    pub global_notes: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct DiffReport {
    pub file_a: String,
    pub file_b: String,
    pub contracts_only_in_a: Vec<String>,
    pub contracts_only_in_b: Vec<String>,
    pub shared_contracts: Vec<SharedContractDiff>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct SharedContractDiff {
    pub contract_name: String,
    pub functions_only_in_a: Vec<String>,
    pub functions_only_in_b: Vec<String>,
    pub signature_changes: Vec<SignatureChange>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct SignatureChange {
    pub function_name: String,
    pub in_a: String,
    pub in_b: String,
}

pub struct ReportBuilder<'a> {
    mapper: &'a TypeMapper,
    generator: &'a SorobanGenerator<'a>,
}

impl<'a> ReportBuilder<'a> {
    pub fn new(mapper: &'a TypeMapper, generator: &'a SorobanGenerator<'a>) -> Self {
        Self { mapper, generator }
    }

    pub fn build(&self, compilation: &CompilationOutput) -> DivergenceReport {
        let contracts = compilation
            .contracts
            .iter()
            .map(|c| {
                let generated = self.generator.generate_contract(c);
                let blob = compilation
                    .wasm_blobs
                    .iter()
                    .find(|b| b.contract_name == c.contract_name);
                self.build_contract_report(c, &generated, blob)
            })
            .collect();

        DivergenceReport {
            source_file: compilation.source_file.clone(),
            contracts,
            global_notes: global_notes(),
        }
    }

    fn build_contract_report(
        &self,
        contract: &ContractAbi,
        generated: &GeneratedContract,
        blob: Option<&WasmBlob>,
    ) -> ContractReport {
        let type_gaps = self.collect_type_gaps(contract, generated);
        let abi_deltas = self.collect_abi_deltas(contract, generated);
        let calling_convention_notes = self.collect_calling_conventions(contract);
        let summary = self.compute_summary(contract, generated, &type_gaps, &abi_deltas);

        let wasm_analysis = blob.and_then(|b| {
            if b.bytes.is_empty() {
                None
            } else {
                analyze_wasm(&b.bytes)
                    .ok()
                    .map(|chars| compare_wasm(&chars))
            }
        });

        ContractReport {
            contract_name: contract.contract_name.clone(),
            type_gaps,
            abi_deltas,
            calling_convention_notes,
            wasm_analysis,
            summary,
        }
    }

    fn collect_type_gaps(
        &self,
        contract: &ContractAbi,
        generated: &GeneratedContract,
    ) -> Vec<TypeGap> {
        let mut gap_map: IndexMap<String, TypeGap> = IndexMap::new();

        let all_params = contract.functions.iter().flat_map(|f| {
            let fn_name = f.name.clone();
            f.params
                .iter()
                .chain(f.returns.iter())
                .map(move |p| (fn_name.clone(), p.ty.clone()))
        });

        for (fn_name, sol_type) in all_params {
            let mapping = self.mapper.map_type(&sol_type);

            if mapping.fidelity == MappingFidelity::Exact {
                continue;
            }

            let entry = gap_map
                .entry(sol_type.clone())
                .or_insert_with(|| TypeGap {
                    solidity_type: sol_type.clone(),
                    soroban_type: mapping.soroban.clone(),
                    fidelity: mapping.fidelity.to_string(),
                    functions_affected: Vec::new(),
                    note: mapping.note.clone().unwrap_or_default(),
                });

            if !entry.functions_affected.contains(&fn_name) {
                entry.functions_affected.push(fn_name);
            }
        }

        for gf in &generated.functions {
            for warn in &gf.warnings {
                if warn.contains("unmappable") {
                    let key = format!("unmappable::{}", gf.original_name);
                    gap_map.entry(key.clone()).or_insert_with(|| TypeGap {
                        solidity_type: gf.original_name.clone(),
                        soroban_type: "—".to_string(),
                        fidelity: "unmappable".to_string(),
                        functions_affected: vec![gf.original_name.clone()],
                        note: warn.clone(),
                    });
                }
            }
        }

        gap_map.into_values().collect()
    }

    fn collect_abi_deltas(
        &self,
        contract: &ContractAbi,
        generated: &GeneratedContract,
    ) -> Vec<AbiDelta> {
        let mut deltas = Vec::new();

        for func in &contract.functions {
            if func.kind.contains("fallback") || func.kind.contains("receive") {
                deltas.push(AbiDelta {
                    kind: AbiDeltaKind::MissingInSoroban,
                    name: func.name.clone(),
                    signature: format_solidity_sig(func),
                    note: format!(
                        "`{}` functions have no Soroban equivalent and are dropped",
                        func.kind
                    ),
                });
                continue;
            }

            if func.kind.contains("constructor") {
                deltas.push(AbiDelta {
                    kind: AbiDeltaKind::SemanticChange,
                    name: "constructor".to_string(),
                    signature: format_solidity_sig(func),
                    note: "Solidity constructor maps to an `__init` function in Soroban \
                           invoked once via `invoke_contract`. No automatic deployment hook."
                        .to_string(),
                });
                continue;
            }

            if func.mutability == "payable" {
                deltas.push(AbiDelta {
                    kind: AbiDeltaKind::SemanticChange,
                    name: func.name.clone(),
                    signature: format_solidity_sig(func),
                    note: "payable mutability has no Soroban equivalent; \
                           ETH transfer semantics must be replaced with token interface calls."
                        .to_string(),
                });
            }

            let gen_func = generated
                .functions
                .iter()
                .find(|gf| gf.original_name == func.name);

            if let Some(gf) = gen_func {
                if signature_diverges(func, gf) {
                    deltas.push(AbiDelta {
                        kind: AbiDeltaKind::SignatureChanged,
                        name: func.name.clone(),
                        signature: format_solidity_sig(func),
                        note: format!(
                            "Solidity: {} | Soroban: {}",
                            format_solidity_sig(func),
                            format_soroban_sig(gf)
                        ),
                    });
                }
            }
        }

        deltas
    }

    fn collect_calling_conventions(&self, contract: &ContractAbi) -> Vec<CallingConventionNote> {
        let mut notes = Vec::new();
        let mut seen: IndexMap<String, bool> = IndexMap::new();

        for func in &contract.functions {
            if func.kind.contains("constructor") && !seen.contains_key("constructor") {
                seen.insert("constructor".to_string(), true);
                notes.push(CallingConventionNote {
                    category: "lifecycle".to_string(),
                    solidity_construct: "constructor".to_string(),
                    soroban_equivalent: Some("pub fn init(env: Env, ...)".to_string()),
                    explanation: "Solidity constructors run at deploy time. In Soroban, \
                                  initialization is a regular contract function conventionally \
                                  named `init` or `initialize`, called once after deployment."
                        .to_string(),
                });
            }

            if func.mutability == "payable" && !seen.contains_key("payable") {
                seen.insert("payable".to_string(), true);
                notes.push(CallingConventionNote {
                    category: "asset-transfer".to_string(),
                    solidity_construct: "payable modifier".to_string(),
                    soroban_equivalent: Some(
                        "token::Client::new(&env, &token_id).transfer(...)".to_string(),
                    ),
                    explanation: "Solidity uses implicit ETH transfer via `msg.value`. \
                                  Soroban has no native currency — asset transfers go through \
                                  the token contract interface explicitly."
                        .to_string(),
                });
            }

            if func.kind.contains("fallback") && !seen.contains_key("fallback") {
                seen.insert("fallback".to_string(), true);
                notes.push(CallingConventionNote {
                    category: "dispatch".to_string(),
                    solidity_construct: "fallback()".to_string(),
                    soroban_equivalent: None,
                    explanation: "Solidity fallback is triggered on unknown selectors. \
                                  Soroban dispatch is static — all entry points are explicit \
                                  exports. There is no catch-all mechanism."
                        .to_string(),
                });
            }

            if func.kind.contains("receive") && !seen.contains_key("receive") {
                seen.insert("receive".to_string(), true);
                notes.push(CallingConventionNote {
                    category: "dispatch".to_string(),
                    solidity_construct: "receive()".to_string(),
                    soroban_equivalent: None,
                    explanation: "receive() handles plain ETH transfers. \
                                  Soroban has no equivalent — token receipt is handled \
                                  via explicit token contract callbacks."
                        .to_string(),
                });
            }
        }

        if !contract.events.is_empty() && !seen.contains_key("events") {
            seen.insert("events".to_string(), true);
            notes.push(CallingConventionNote {
                category: "observability".to_string(),
                solidity_construct: "emit EventName(...)".to_string(),
                soroban_equivalent: Some(
                    "env.events().publish((Symbol::new(&env, \"topic\"),), data)".to_string(),
                ),
                explanation: "Solidity events are indexed log entries with named fields. \
                              Soroban events are topic+data pairs encoded as SCVals. \
                              No named field access — consumers reconstruct from position."
                    .to_string(),
            });
        }

        if contract
            .functions
            .iter()
            .any(|f| f.params.iter().any(|p| p.ty.contains("mapping")))
            && !seen.contains_key("storage-mapping")
        {
            seen.insert("storage-mapping".to_string(), true);
            notes.push(CallingConventionNote {
                category: "storage".to_string(),
                solidity_construct: "mapping(K => V) public stateVar".to_string(),
                soroban_equivalent: Some(
                    "env.storage().persistent().get::<K, V>(&key)".to_string(),
                ),
                explanation: "Solidity mappings are implicit storage slots keyed by hash. \
                              Soroban uses explicit key-value storage with typed gets/sets. \
                              There is no automatic getter generation — all access is manual."
                    .to_string(),
            });
        }

        notes.push(CallingConventionNote {
            category: "auth".to_string(),
            solidity_construct: "msg.sender".to_string(),
            soroban_equivalent: Some("env.invoker() / Address::require_auth()".to_string()),
            explanation: "Solidity's msg.sender is implicit per-call. Soroban requires \
                          explicit auth via require_auth() called on the Address itself, \
                          enabling cross-contract auth delegation without reentrancy risk."
                .to_string(),
        });

        notes
    }

    fn compute_summary(
        &self,
        contract: &ContractAbi,
        generated: &GeneratedContract,
        type_gaps: &[TypeGap],
        abi_deltas: &[AbiDelta],
    ) -> ReportSummary {
        let total = contract.functions.len();
        let mut precision_loss = 0usize;
        let mut semantic_shift = 0usize;
        let mut unmappable = 0usize;

        for gap in type_gaps {
            match gap.fidelity.as_str() {
                "precision-loss" => precision_loss += gap.functions_affected.len(),
                "semantic-shift" | "approximation" => {
                    semantic_shift += gap.functions_affected.len()
                }
                "unmappable" => unmappable += gap.functions_affected.len(),
                _ => {}
            }
        }

        let missing = abi_deltas
            .iter()
            .filter(|d| d.kind == AbiDeltaKind::MissingInSoroban)
            .count();

        let affected = (precision_loss + semantic_shift + unmappable + missing).min(total);
        let cleanly_mappable = total.saturating_sub(affected);

        let score = if total == 0 {
            100.0
        } else {
            (cleanly_mappable as f32 / total as f32) * 100.0
        };

        ReportSummary {
            total_functions: total,
            cleanly_mappable,
            precision_loss_count: precision_loss,
            semantic_shift_count: semantic_shift,
            unmappable_count: unmappable,
            missing_in_soroban: missing,
            mapping_score: (score * 10.0).round() / 10.0,
        }
    }
}

pub fn build_diff_report(
    output_a: &CompilationOutput,
    output_b: &CompilationOutput,
) -> DiffReport {
    let contracts_a: IndexMap<String, &ContractAbi> = output_a
        .contracts
        .iter()
        .map(|c| (c.contract_name.clone(), c))
        .collect();

    let contracts_b: IndexMap<String, &ContractAbi> = output_b
        .contracts
        .iter()
        .map(|c| (c.contract_name.clone(), c))
        .collect();

    let only_in_a: Vec<String> = contracts_a
        .keys()
        .filter(|k| !contracts_b.contains_key(*k))
        .cloned()
        .collect();

    let only_in_b: Vec<String> = contracts_b
        .keys()
        .filter(|k| !contracts_a.contains_key(*k))
        .cloned()
        .collect();

    let shared: Vec<SharedContractDiff> = contracts_a
        .iter()
        .filter_map(|(name, ca)| {
            contracts_b.get(name).map(|cb| diff_contracts(name, ca, cb))
        })
        .collect();

    DiffReport {
        file_a: output_a.source_file.clone(),
        file_b: output_b.source_file.clone(),
        contracts_only_in_a: only_in_a,
        contracts_only_in_b: only_in_b,
        shared_contracts: shared,
    }
}

fn diff_contracts(name: &str, a: &ContractAbi, b: &ContractAbi) -> SharedContractDiff {
    let fns_a: IndexMap<String, &AbiFunction> =
        a.functions.iter().map(|f| (f.name.clone(), f)).collect();
    let fns_b: IndexMap<String, &AbiFunction> =
        b.functions.iter().map(|f| (f.name.clone(), f)).collect();

    let only_in_a: Vec<String> = fns_a
        .keys()
        .filter(|k| !fns_b.contains_key(*k))
        .cloned()
        .collect();

    let only_in_b: Vec<String> = fns_b
        .keys()
        .filter(|k| !fns_a.contains_key(*k))
        .cloned()
        .collect();

    let signature_changes: Vec<SignatureChange> = fns_a
        .iter()
        .filter_map(|(fname, fa)| {
            fns_b.get(fname).and_then(|fb| {
                let sig_a = format_solidity_sig(fa);
                let sig_b = format_solidity_sig(fb);
                if sig_a != sig_b {
                    Some(SignatureChange {
                        function_name: fname.clone(),
                        in_a: sig_a,
                        in_b: sig_b,
                    })
                } else {
                    None
                }
            })
        })
        .collect();

    SharedContractDiff {
        contract_name: name.to_string(),
        functions_only_in_a: only_in_a,
        functions_only_in_b: only_in_b,
        signature_changes,
    }
}

fn format_solidity_sig(func: &AbiFunction) -> String {
    let params: Vec<String> = func
        .params
        .iter()
        .map(|p| format!("{} {}", p.ty, p.name))
        .collect();
    let returns: Vec<String> = func.returns.iter().map(|r| r.ty.clone()).collect();

    if returns.is_empty() {
        format!("{}({})", func.name, params.join(", "))
    } else {
        format!(
            "{}({}) returns ({})",
            func.name,
            params.join(", "),
            returns.join(", ")
        )
    }
}

fn format_soroban_sig(func: &GeneratedFunction) -> String {
    let params: Vec<String> = func
        .params
        .iter()
        .map(|p| format!("{}: {}", p.name, p.soroban_type))
        .collect();

    if func.return_type == "()" {
        format!("{}({})", func.soroban_name, params.join(", "))
    } else {
        format!(
            "{}({}) -> {}",
            func.soroban_name,
            params.join(", "),
            func.return_type
        )
    }
}

fn signature_diverges(sol: &AbiFunction, sor: &GeneratedFunction) -> bool {
    let sol_param_count = sol.params.len();
    let sor_param_count = sor.params.len().saturating_sub(1);
    if sol_param_count != sor_param_count {
        return true;
    }

    sol.params.iter().zip(sor.params.iter().skip(1)).any(|(sp, gp)| {
        let mapping = crate::mapper::TypeMapper::new().map_type(&sp.ty);
        mapping.fidelity != MappingFidelity::Exact
    })
}

fn global_notes() -> Vec<String> {
    vec![
        "Soroban contracts compile to WASM32 with a restricted host interface — \
         no floating point, no system calls, no dynamic linking."
            .to_string(),
        "Solidity's ABI encoding (abi.encode / abi.encodePacked) has no direct \
         Soroban equivalent; cross-contract data passes as SCVal types."
            .to_string(),
        "Reentrancy guards (ReentrancyGuard, checks-effects-interactions) are \
         unnecessary in Soroban — the host enforces linear execution per invocation."
            .to_string(),
        "Gas metering is replaced by Soroban's resource fee model: \
         instructions, read/write bytes, and events are metered separately."
            .to_string(),
    ]
}

pub fn render_text_report(report: &DivergenceReport) -> String {
    let mut out = String::new();

    writeln!(out, "━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━").unwrap();
    writeln!(out, " solang-lens — Divergence Report").unwrap();
    writeln!(out, " Source: {}", report.source_file).unwrap();
    writeln!(out, "━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━").unwrap();

    for contract in &report.contracts {
        render_contract_report(&mut out, contract);
    }

    writeln!(out, "\n┌─ Global Notes ─────────────────────────────────────────────────────────────┐").unwrap();
    for note in &report.global_notes {
        writeln!(out, "│ • {}", wrap_text(note, 74)).unwrap();
    }
    writeln!(out, "└────────────────────────────────────────────────────────────────────────────┘").unwrap();

    out
}

fn render_contract_report(out: &mut String, report: &ContractReport) {
    writeln!(
        out,
        "\n╔══ Contract: {} ══════════════════════════════════════════════════════════",
        report.contract_name
    )
    .unwrap();

    writeln!(out, "║").unwrap();
    writeln!(out, "║  ┌─ Summary ──────────────────────────────────────────────────────────────┐").unwrap();
    writeln!(
        out,
        "║  │  Total functions      : {}",
        report.summary.total_functions
    )
    .unwrap();
    writeln!(
        out,
        "║  │  Cleanly mappable     : {}",
        report.summary.cleanly_mappable
    )
    .unwrap();
    writeln!(
        out,
        "║  │  Precision loss       : {}",
        report.summary.precision_loss_count
    )
    .unwrap();
    writeln!(
        out,
        "║  │  Semantic shift       : {}",
        report.summary.semantic_shift_count
    )
    .unwrap();
    writeln!(
        out,
        "║  │  Unmappable           : {}",
        report.summary.unmappable_count
    )
    .unwrap();
    writeln!(
        out,
        "║  │  Missing in Soroban   : {}",
        report.summary.missing_in_soroban
    )
    .unwrap();
    writeln!(
        out,
        "║  │  Mapping score        : {:.1}%",
        report.summary.mapping_score
    )
    .unwrap();
    writeln!(out, "║  └────────────────────────────────────────────────────────────────────────┘").unwrap();

    if !report.type_gaps.is_empty() {
        writeln!(out, "║").unwrap();
        writeln!(out, "║  ┌─ Type System Gaps ────────────────────────────────────────────────────┐").unwrap();
        for gap in &report.type_gaps {
            writeln!(
                out,
                "║  │  {:<22} → {:<22} [{}]",
                gap.solidity_type, gap.soroban_type, gap.fidelity
            )
            .unwrap();
            writeln!(
                out,
                "║  │    affects : {}",
                gap.functions_affected.join(", ")
            )
            .unwrap();
            writeln!(
                out,
                "║  │    note    : {}",
                truncate(&gap.note, 66)
            )
            .unwrap();
            writeln!(out, "║  │").unwrap();
        }
        writeln!(out, "║  └────────────────────────────────────────────────────────────────────────┘").unwrap();
    }

    if !report.abi_deltas.is_empty() {
        writeln!(out, "║").unwrap();
        writeln!(out, "║  ┌─ ABI Surface Delta ───────────────────────────────────────────────────┐").unwrap();
        for delta in &report.abi_deltas {
            writeln!(
                out,
                "║  │  [{kind}] {name}",
                kind = delta.kind,
                name = delta.name
            )
            .unwrap();
            writeln!(out, "║  │    sig  : {}", truncate(&delta.signature, 68)).unwrap();
            writeln!(out, "║  │    note : {}", truncate(&delta.note, 68)).unwrap();
            writeln!(out, "║  │").unwrap();
        }
        writeln!(out, "║  └────────────────────────────────────────────────────────────────────────┘").unwrap();
    }

    if !report.calling_convention_notes.is_empty() {
        writeln!(out, "║").unwrap();
        writeln!(out, "║  ┌─ Calling Convention Notes ────────────────────────────────────────────┐").unwrap();
        for note in &report.calling_convention_notes {
            writeln!(
                out,
                "║  │  [{category}] {construct}",
                category = note.category,
                construct = note.solidity_construct
            )
            .unwrap();
            match &note.soroban_equivalent {
                Some(eq) => writeln!(out, "║  │    soroban : {}", truncate(eq, 65)).unwrap(),
                None => writeln!(out, "║  │    soroban : — (no equivalent)").unwrap(),
            }
            writeln!(
                out,
                "║  │    note    : {}",
                truncate(&note.explanation, 66)
            )
            .unwrap();
            writeln!(out, "║  │").unwrap();
        }
        writeln!(out, "║  └────────────────────────────────────────────────────────────────────────┘").unwrap();
    }

    if let Some(wasm) = &report.wasm_analysis {
        out.push_str(&render_wasm_text(wasm));
    } else {
        writeln!(out, "║").unwrap();
        writeln!(out, "║  ┌─ WASM Characteristics ────────────────────────────────────────────────┐").unwrap();
        writeln!(out, "║  │  WASM emission unavailable for this contract.").unwrap();
        writeln!(out, "║  └────────────────────────────────────────────────────────────────────────┘").unwrap();
    }

    writeln!(out, "╚══").unwrap();
}

pub fn render_text_diff(diff: &DiffReport) -> String {
    let mut out = String::new();

    writeln!(out, "━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━").unwrap();
    writeln!(out, " solang-lens — Contract Diff").unwrap();
    writeln!(out, " A: {}", diff.file_a).unwrap();
    writeln!(out, " B: {}", diff.file_b).unwrap();
    writeln!(out, "━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━").unwrap();

    if !diff.contracts_only_in_a.is_empty() {
        writeln!(out, "\n  Only in A:").unwrap();
        for c in &diff.contracts_only_in_a {
            writeln!(out, "    ✗ {}", c).unwrap();
        }
    }

    if !diff.contracts_only_in_b.is_empty() {
        writeln!(out, "\n  Only in B:").unwrap();
        for c in &diff.contracts_only_in_b {
            writeln!(out, "    ✗ {}", c).unwrap();
        }
    }

    for shared in &diff.shared_contracts {
        writeln!(
            out,
            "\n  ┌─ {} ──────────────────────────────────────────────────────────────────",
            shared.contract_name
        )
        .unwrap();

        if shared.functions_only_in_a.is_empty()
            && shared.functions_only_in_b.is_empty()
            && shared.signature_changes.is_empty()
        {
            writeln!(out, "  │  ✓ Identical ABI surface").unwrap();
        }

        for f in &shared.functions_only_in_a {
            writeln!(out, "  │  ─ only in A : {}", f).unwrap();
        }
        for f in &shared.functions_only_in_b {
            writeln!(out, "  │  + only in B : {}", f).unwrap();
        }
        for sc in &shared.signature_changes {
            writeln!(out, "  │  ~ changed   : {}", sc.function_name).unwrap();
            writeln!(out, "  │      A: {}", sc.in_a).unwrap();
            writeln!(out, "  │      B: {}", sc.in_b).unwrap();
        }

        writeln!(out, "  └────────────────────────────────────────────────────────────────────────").unwrap();
    }

    out
}

fn truncate(s: &str, max: usize) -> String {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= max {
        s.to_string()
    } else {
        format!("{}…", chars[..max - 1].iter().collect::<String>())
    }
}

fn wrap_text(s: &str, width: usize) -> String {
    if s.len() <= width {
        return s.to_string();
    }

    let mut lines = Vec::new();
    let mut current = String::new();
    for word in s.split_whitespace() {
        if current.len() + word.len() + 1 > width {
            lines.push(current.trim().to_string());
            current = word.to_string();
        } else {
            if !current.is_empty() {
                current.push(' ');
            }
            current.push_str(word);
        }
    }
    if !current.is_empty() {
        lines.push(current.trim().to_string());
    }

    lines.join("\n│   ")
}
