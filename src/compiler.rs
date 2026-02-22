use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::Path;

use solang::file_resolver::FileResolver;
use solang::parse_and_resolve;
use solang::sema::ast::{Contract, Function, Namespace, Parameter, Type};
use solang::Target;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AbiParam {
    pub name: String,
    pub ty: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AbiFunction {
    pub name: String,
    pub kind: String,
    pub params: Vec<AbiParam>,
    pub returns: Vec<AbiParam>,
    pub mutability: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AbiEvent {
    pub name: String,
    pub fields: Vec<AbiParam>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AbiError {
    pub name: String,
    pub fields: Vec<AbiParam>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContractAbi {
    pub contract_name: String,
    pub functions: Vec<AbiFunction>,
    pub events: Vec<AbiEvent>,
    pub errors: Vec<AbiError>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompilationOutput {
    pub source_file: String,
    pub contracts: Vec<ContractAbi>,
    pub diagnostics: Vec<String>,
    pub wasm_blobs: Vec<WasmBlob>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WasmBlob {
    pub contract_name: String,
    #[serde(skip)]
    pub bytes: Vec<u8>,
    pub byte_count: usize,
}

fn solang_type_to_string(ty: &Type, ns: &Namespace) -> String {
    match ty {
        Type::Bool => "bool".to_string(),
        Type::Int(bits) => format!("int{}", bits),
        Type::Uint(bits) => format!("uint{}", bits),
        Type::Bytes(size) => format!("bytes{}", size),
        Type::DynamicBytes => "bytes".to_string(),
        Type::String => "string".to_string(),
        Type::Address(payable) => {
            if *payable {
                "address payable".to_string()
            } else {
                "address".to_string()
            }
        }
        Type::Array(inner, dims) => {
            let base = solang_type_to_string(inner, ns);
            let dim_str: String = dims
                .iter()
                .map(|d| match d {
                    solang::sema::ast::ArrayLength::Fixed(n) => format!("[{}]", n),
                    _ => "[]".to_string(),
                })
                .collect();
            format!("{}{}", base, dim_str)
        }
        Type::Mapping(mapping) => {
            let k = solang_type_to_string(&mapping.key, ns);
            let v = solang_type_to_string(&mapping.value, ns);
            format!("mapping({} => {})", k, v)
        }
        Type::Struct(struct_ref) => {
            let s = struct_ref.definition(ns);
            s.id.name.clone()
        }
        Type::Enum(idx) => ns.enums[*idx].id.name.clone(),
        Type::Contract(idx) => ns.contracts[*idx].id.name.clone(),
        Type::Ref(inner) => solang_type_to_string(inner, ns),
        Type::StorageRef(_, inner) => format!("storage {}", solang_type_to_string(inner, ns)),
        Type::Void => "void".to_string(),
        Type::Unreachable => "unreachable".to_string(),
        _ => "unknown".to_string(),
    }
}

fn extract_param(param: &Parameter<Type>, ns: &Namespace) -> AbiParam {
    AbiParam {
        name: param.id.as_ref().map(|id| id.name.clone()).unwrap_or_else(|| "_".to_string()),
        ty: solang_type_to_string(&param.ty, ns),
    }
}

fn extract_function(func: &Function, ns: &Namespace) -> AbiFunction {
    let kind = format!("{:?}", func.ty).to_lowercase();

    let mutability = match func.mutability {
        solang::sema::ast::Mutability::Pure(_) => "pure",
        solang::sema::ast::Mutability::View(_) => "view",
        solang::sema::ast::Mutability::Payable(_) => "payable",
        _ => "nonpayable",
    }
    .to_string();

    AbiFunction {
        name: func.id.name.clone(),
        kind,
        params: func.params.iter().map(|p| extract_param(p, ns)).collect(),
        returns: func.returns.iter().map(|r| extract_param(r, ns)).collect(),
        mutability,
    }
}

fn extract_contract_abi(contract: &Contract, ns: &Namespace) -> ContractAbi {
    let mut functions = Vec::new();
    let mut events = Vec::new();
    let errors = Vec::new();

    for func_idx in &contract.functions {
        let func = &ns.functions[*func_idx];
        if !func.is_accessor {
            functions.push(extract_function(func, ns));
        }
    }

    for event_ref in &contract.emits_events {
        let event = &ns.events[*event_ref];
        let fields = event
            .fields
            .iter()
            .map(|f| AbiParam {
                name: f.id.as_ref().map(|id| id.name.clone()).unwrap_or_else(|| "_".to_string()),
                ty: solang_type_to_string(&f.ty, ns),
            })
            .collect();
        events.push(AbiEvent {
            name: event.id.name.clone(),
            fields,
        });
    }

    // Note: Error handling may need to be updated based on current Solang API
    // for error_idx in &contract.errors {
    //     let error = &ns.errors[*error_idx];
    //     let fields = error
    //         .fields
    //         .iter()
    //         .map(|f| AbiParam {
    //             name: f.name.clone(),
    //             ty: solang_type_to_string(&f.ty, ns),
    //         })
    //         .collect();
    //     errors.push(AbiError {
    //         name: error.name.clone(),
    //         fields,
    //     });
    // }

    ContractAbi {
        contract_name: contract.id.name.clone(),
        functions,
        events,
        errors,
    }
}

pub fn compile_solidity(path: &Path) -> Result<CompilationOutput> {
    let source = std::fs::read_to_string(path)
        .with_context(|| format!("Failed to read {:?}", path))?;
    let filename = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("input.sol")
        .to_string();

    let mut resolver = FileResolver::default();
    resolver.set_file_contents(&filename, source);

    let mut ns = parse_and_resolve(
        std::ffi::OsStr::new(&filename),
        &mut resolver,
        Target::EVM,
    );

    let diagnostics: Vec<String> = ns
        .diagnostics
        .iter()
        .map(|d| format!("[{:?}] {}", d.level, d.message))
        .collect();

    let contracts: Vec<ContractAbi> = ns
        .contracts
        .iter()
        .map(|c| extract_contract_abi(c, &ns))
        .collect();

    let wasm_blobs: Vec<WasmBlob> = ns
        .contracts
        .iter()
        .map(|c| WasmBlob {
            contract_name: c.id.name.clone(),
            bytes: Vec::new(),
            byte_count: 0,
        })
        .collect();

    Ok(CompilationOutput {
        source_file: filename,
        contracts,
        diagnostics,
        wasm_blobs,
    })
}

fn print_abi_human(output: &CompilationOutput) {
    println!("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━");
    println!(" solang-lens — ABI extraction");
    println!(" Source: {}", output.source_file);
    println!("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━");

    if !output.diagnostics.is_empty() {
        println!("\n[Diagnostics]");
        for d in &output.diagnostics {
            println!("  {}", d);
        }
    }

    for contract in &output.contracts {
        println!("\n╔══ Contract: {} ══", contract.contract_name);

        println!("║\n║  Functions ({}):", contract.functions.len());
        for f in &contract.functions {
            let params: Vec<String> = f
                .params
                .iter()
                .map(|p| format!("{} {}", p.ty, p.name))
                .collect();
            let returns: Vec<String> = f
                .returns
                .iter()
                .map(|r| {
                    if r.name == "_" {
                        r.ty.clone()
                    } else {
                        format!("{} {}", r.ty, r.name)
                    }
                })
                .collect();

            let returns_str = if returns.is_empty() {
                "void".to_string()
            } else {
                format!("({})", returns.join(", "))
            };

            println!(
                "║    [{kind}] [{mut}] {name}({params}) -> {ret}",
                kind = f.kind,
                mut = f.mutability,
                name = f.name,
                params = params.join(", "),
                ret = returns_str
            );
        }

        if !contract.events.is_empty() {
            println!("║\n║  Events ({}):", contract.events.len());
            for e in &contract.events {
                let fields: Vec<String> = e
                    .fields
                    .iter()
                    .map(|f| format!("{} {}", f.ty, f.name))
                    .collect();
                println!("║    {} ({})", e.name, fields.join(", "));
            }
        }

        if !contract.errors.is_empty() {
            println!("║\n║  Errors ({}):", contract.errors.len());
            for e in &contract.errors {
                let fields: Vec<String> = e
                    .fields
                    .iter()
                    .map(|f| format!("{} {}", f.ty, f.name))
                    .collect();
                println!("║    {} ({})", e.name, fields.join(", "));
            }
        }

        println!("╚══");
    }
}

pub fn run_analyze(
    input: &Path,
    json: bool,
    output: Option<&Path>,
) -> Result<()> {
    let compilation = compile_solidity(input)?;

    let rendered = if json {
        serde_json::to_string_pretty(&compilation)?
    } else {
        print_abi_human(&compilation);
        return Ok(());
    };

    match output {
        Some(out_path) => {
            std::fs::write(out_path, &rendered)
                .with_context(|| format!("Failed to write {:?}", out_path))?;
            println!("Report written to {:?}", out_path);
        }
        None => println!("{}", rendered),
    }

    Ok(())
}

pub fn format_abi_text(output: &CompilationOutput) -> String {
    let mut out = String::new();
    use std::fmt::Write;

    writeln!(out, "━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━").unwrap();
    writeln!(out, " solang-lens — ABI extraction").unwrap();
    writeln!(out, " Source: {}", output.source_file).unwrap();
    writeln!(out, "━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━").unwrap();

    if !output.diagnostics.is_empty() {
        writeln!(out, "\n[Diagnostics]").unwrap();
        for d in &output.diagnostics {
            writeln!(out, "  {}", d).unwrap();
        }
    }

    for contract in &output.contracts {
        writeln!(out, "\n╔══ Contract: {} ══", contract.contract_name).unwrap();
        writeln!(out, "║\n║  Functions ({}):", contract.functions.len()).unwrap();

        for f in &contract.functions {
            let params: Vec<String> = f
                .params
                .iter()
                .map(|p| format!("{} {}", p.ty, p.name))
                .collect();
            let returns: Vec<String> = f
                .returns
                .iter()
                .map(|r| {
                    if r.name == "_" { r.ty.clone() } else { format!("{} {}", r.ty, r.name) }
                })
                .collect();
            let returns_str = if returns.is_empty() {
                "void".to_string()
            } else {
                format!("({})", returns.join(", "))
            };
            writeln!(
                out,
                "║    [{kind}] [{mut}] {name}({params}) -> {ret}",
                kind = f.kind,
                mut = f.mutability,
                name = f.name,
                params = params.join(", "),
                ret = returns_str
            )
            .unwrap();
        }

        if !contract.events.is_empty() {
            writeln!(out, "║\n║  Events ({}):", contract.events.len()).unwrap();
            for e in &contract.events {
                let fields: Vec<String> = e
                    .fields
                    .iter()
                    .map(|f| format!("{} {}", f.ty, f.name))
                    .collect();
                writeln!(out, "║    {} ({})", e.name, fields.join(", ")).unwrap();
            }
        }

        if !contract.errors.is_empty() {
            writeln!(out, "║\n║  Errors ({}):", contract.errors.len()).unwrap();
            for e in &contract.errors {
                let fields: Vec<String> = e
                    .fields
                    .iter()
                    .map(|f| format!("{} {}", f.ty, f.name))
                    .collect();
                writeln!(out, "║    {} ({})", e.name, fields.join(", ")).unwrap();
            }
        }

        writeln!(out, "╚══").unwrap();
    }

    out
}

