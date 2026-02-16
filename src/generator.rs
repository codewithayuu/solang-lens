use crate::compiler::{AbiError, AbiEvent, AbiFunction, ContractAbi};
use crate::mapper::{MappingFidelity, TypeMapper};
use indexmap::IndexSet;
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize)]
pub struct GeneratedParam {
    pub name: String,
    pub soroban_type: String,
    pub original_type: String,
    pub fidelity: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct GeneratedFunction {
    pub original_name: String,
    pub soroban_name: String,
    pub kind: String,
    pub params: Vec<GeneratedParam>,
    pub return_type: String,
    pub original_return: String,
    pub is_view: bool,
    pub warnings: Vec<String>,
    pub stub_code: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct GeneratedEvent {
    pub original_name: String,
    pub stub_code: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct GeneratedError {
    pub original_name: String,
    pub stub_code: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct GeneratedContract {
    pub contract_name: String,
    pub struct_name: String,
    pub imports: Vec<String>,
    pub functions: Vec<GeneratedFunction>,
    pub events: Vec<GeneratedEvent>,
    pub errors: Vec<GeneratedError>,
    pub full_source: String,
}

pub struct SorobanGenerator<'a> {
    mapper: &'a TypeMapper,
}

impl<'a> SorobanGenerator<'a> {
    pub fn new(mapper: &'a TypeMapper) -> Self {
        Self { mapper }
    }

    pub fn generate_contract(&self, contract: &ContractAbi) -> GeneratedContract {
        let struct_name = to_pascal_case(&contract.contract_name);
        let mut imports: IndexSet<String> = IndexSet::new();

        imports.insert("soroban_sdk::{contract, contractimpl, Env}".to_string());

        let mut functions = Vec::new();
        let mut events = Vec::new();
        let mut errors = Vec::new();

        for func in &contract.functions {
            if should_skip_function(func) {
                continue;
            }
            let generated = self.generate_function(func, &mut imports);
            functions.push(generated);
        }

        for event in &contract.events {
            let generated = self.generate_event(event, &mut imports);
            events.push(generated);
        }

        for error in &contract.errors {
            let generated = self.generate_error(error, &mut imports);
            errors.push(generated);
        }

        let full_source = self.render_full_source(
            &struct_name,
            &imports,
            &functions,
            &events,
            &errors,
            contract,
        );

        GeneratedContract {
            contract_name: contract.contract_name.clone(),
            struct_name,
            imports: imports.into_iter().collect(),
            functions,
            events,
            errors,
            full_source,
        }
    }

    fn generate_function(
        &self,
        func: &AbiFunction,
        imports: &mut IndexSet<String>,
    ) -> GeneratedFunction {
        let mut warnings = Vec::new();
        let soroban_name = to_snake_case(&func.name);
        let is_view = func.mutability == "view" || func.mutability == "pure";

        let mut params: Vec<GeneratedParam> = Vec::new();

        if !is_view {
            params.push(GeneratedParam {
                name: "env".to_string(),
                soroban_type: "Env".to_string(),
                original_type: "".to_string(),
                fidelity: "exact".to_string(),
            });
        } else {
            params.push(GeneratedParam {
                name: "env".to_string(),
                soroban_type: "Env".to_string(),
                original_type: "".to_string(),
                fidelity: "exact".to_string(),
            });
        }

        for param in &func.params {
            let mapping = self.mapper.map_type(&param.ty);

            if let Some(import) = &mapping.import {
                imports.insert(format!("soroban_sdk::{{{}}}", extract_type_name(import)));
            }

            if mapping.fidelity == MappingFidelity::PrecisionLoss {
                warnings.push(format!(
                    "param `{}`: {} → {} ({})",
                    param.name,
                    param.ty,
                    mapping.soroban,
                    mapping.note.as_deref().unwrap_or("")
                ));
            } else if mapping.fidelity == MappingFidelity::Unmappable {
                warnings.push(format!(
                    "param `{}`: type `{}` has no Soroban equivalent — placeholder used",
                    param.name, param.ty
                ));
            } else if mapping.fidelity == MappingFidelity::SemanticShift {
                warnings.push(format!(
                    "param `{}`: {} → {} has semantic differences",
                    param.name, param.ty, mapping.soroban
                ));
            }

            params.push(GeneratedParam {
                name: sanitize_param_name(&param.name),
                soroban_type: if mapping.fidelity == MappingFidelity::Unmappable {
                    format!("Val /* unmappable: {} */", param.ty)
                } else {
                    mapping.soroban.clone()
                },
                original_type: param.ty.clone(),
                fidelity: mapping.fidelity.to_string(),
            });
        }

        let (return_type, original_return) = if func.returns.is_empty() {
            ("()".to_string(), "void".to_string())
        } else if func.returns.len() == 1 {
            let r = &func.returns[0];
            let mapping = self.mapper.map_type(&r.ty);

            if let Some(import) = &mapping.import {
                imports.insert(format!("soroban_sdk::{{{}}}", extract_type_name(import)));
            }

            if mapping.fidelity == MappingFidelity::PrecisionLoss {
                warnings.push(format!(
                    "return type: {} → {} (precision loss)",
                    r.ty, mapping.soroban
                ));
            }

            (mapping.soroban.clone(), r.ty.clone())
        } else {
            let mapped: Vec<String> = func
                .returns
                .iter()
                .map(|r| {
                    let m = self.mapper.map_type(&r.ty);
                    if let Some(import) = &m.import {
                        imports.insert(format!("soroban_sdk::{{{}}}", extract_type_name(import)));
                    }
                    m.soroban
                })
                .collect();
            let originals: Vec<String> = func.returns.iter().map(|r| r.ty.clone()).collect();
            (
                format!("({})", mapped.join(", ")),
                format!("({})", originals.join(", ")),
            )
        };

        if func.kind.contains("fallback") || func.kind.contains("receive") {
            warnings.push(format!(
                "function kind `{}` has no Soroban equivalent — omitted from impl",
                func.kind
            ));
        }

        if func.mutability == "payable" {
            warnings.push(
                "payable modifier has no Soroban equivalent; \
                 use token interface for asset transfers"
                    .to_string(),
            );
        }

        let stub_code = render_function_stub(
            &soroban_name,
            &params,
            &return_type,
            is_view,
            &warnings,
        );

        GeneratedFunction {
            original_name: func.name.clone(),
            soroban_name,
            kind: func.kind.clone(),
            params,
            return_type,
            original_return,
            is_view,
            warnings,
            stub_code,
        }
    }

    fn generate_event(
        &self,
        event: &AbiEvent,
        imports: &mut IndexSet<String>,
    ) -> GeneratedEvent {
        imports.insert("soroban_sdk::Symbol".to_string());

        let topic_name = to_snake_case(&event.name);
        let fields: Vec<String> = event
            .fields
            .iter()
            .map(|f| {
                let m = self.mapper.map_type(&f.ty);
                if let Some(import) = &m.import {
                    imports.insert(format!("soroban_sdk::{{{}}}", extract_type_name(import)));
                }
                format!("    // {}: {}", f.name, m.soroban)
            })
            .collect();

        let stub = format!(
            "// Event: {name}\n\
             // Emit via env.events().publish():\n\
             //\n\
             // env.events().publish(\n\
             //     (Symbol::new(&env, \"{topic}\"),),\n\
             //     (/* {name} fields: */),\n\
             // );\n\
             //\n\
             // Field mappings:\n\
             {fields}",
            name = event.name,
            topic = topic_name,
            fields = if fields.is_empty() {
                "//   (no fields)".to_string()
            } else {
                fields.join("\n")
            }
        );

        GeneratedEvent {
            original_name: event.name.clone(),
            stub_code: stub,
        }
    }

    fn generate_error(
        &self,
        error: &AbiError,
        imports: &mut IndexSet<String>,
    ) -> GeneratedError {
        imports.insert("soroban_sdk::contracterror".to_string());

        let variant_name = to_pascal_case(&error.name);
        let fields: Vec<String> = error
            .fields
            .iter()
            .map(|f| {
                let m = self.mapper.map_type(&f.ty);
                format!("    // {}: {}", f.name, m.soroban)
            })
            .collect();

        let stub = format!(
            "#[contracterror]\n\
             #[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]\n\
             #[repr(u32)]\n\
             pub enum {name}Error {{\n\
             {variant}    = 1,\n\
             {fields}\n\
             }}\n\
             // Note: Soroban errors are u32 codes; field data from Solidity\n\
             // custom errors must be encoded separately (e.g., via events).",
            name = variant_name,
            variant = format!("    {}", variant_name),
            fields = if fields.is_empty() {
                "    // (no fields — clean mapping)".to_string()
            } else {
                fields.join("\n")
            }
        );

        GeneratedError {
            original_name: error.name.clone(),
            stub_code: stub,
        }
    }

    fn render_full_source(
        &self,
        struct_name: &str,
        imports: &IndexSet<String>,
        functions: &[GeneratedFunction],
        events: &[GeneratedEvent],
        errors: &[GeneratedError],
        _original: &ContractAbi,
    ) -> String {
        let mut out = String::new();

        out.push_str("// Generated by solang-lens — do not use in production\n");
        out.push_str("// This is a structural mapping stub, not a complete implementation.\n\n");

        for import in imports.iter() {
            if import.starts_with("soroban_sdk::Symbol") {
                continue;
            }
            if import.starts_with("soroban_sdk::contracterror") {
                out.push_str("#![allow(unused)]\n");
                out.push_str("use soroban_sdk::contracterror;\n");
                continue;
            }
            out.push_str(&format!("use {};\n", import));
        }

        out.push('\n');

        for error in errors {
            out.push_str(&error.stub_code);
            out.push_str("\n\n");
        }

        for event in events {
            out.push_str(&event.stub_code);
            out.push_str("\n\n");
        }

        out.push_str("#[contract]\n");
        out.push_str(&format!("pub struct {};\n\n", struct_name));
        out.push_str("#[contractimpl]\n");
        out.push_str(&format!("impl {} {{\n", struct_name));

        for func in functions {
            if func.kind.contains("fallback") || func.kind.contains("receive") {
                continue;
            }

            for line in func.stub_code.lines() {
                out.push_str("    ");
                out.push_str(line);
                out.push('\n');
            }
            out.push('\n');
        }

        out.push_str("}\n");
        out
    }
}

fn render_function_stub(
    name: &str,
    params: &[GeneratedParam],
    return_type: &str,
    _is_view: bool,
    warnings: &[String],
) -> String {
    let mut out = String::new();

    for w in warnings {
        out.push_str(&format!("// WARN: {}\n", w));
    }

    let param_str: Vec<String> = params
        .iter()
        .map(|p| {
            if p.name == "env" {
                "env: Env".to_string()
            } else {
                format!("{}: {}", p.name, p.soroban_type)
            }
        })
        .collect();

    let ret = if return_type == "()" {
        String::new()
    } else {
        format!(" -> {}", return_type)
    };

    out.push_str(&format!(
        "pub fn {}({}){}  {{\n",
        name,
        param_str.join(", "),
        ret
    ));
    out.push_str("    todo!()\n");
    out.push_str("}");

    out
}

fn should_skip_function(func: &AbiFunction) -> bool {
    func.kind.contains("fallback")
        || func.kind.contains("receive")
        || func.name.is_empty()
}

fn to_snake_case(name: &str) -> String {
    let mut out = String::new();
    let chars: Vec<char> = name.chars().collect();

    for (i, &ch) in chars.iter().enumerate() {
        if ch.is_uppercase() {
            if i > 0 {
                out.push('_');
            }
            out.push(ch.to_lowercase().next().unwrap());
        } else {
            out.push(ch);
        }
    }

    out
}

fn to_pascal_case(name: &str) -> String {
    let mut out = String::new();
    let mut capitalize = true;

    for ch in name.chars() {
        if ch == '_' || ch == '-' {
            capitalize = true;
        } else if capitalize {
            out.push(ch.to_uppercase().next().unwrap());
            capitalize = false;
        } else {
            out.push(ch);
        }
    }

    out
}

fn sanitize_param_name(name: &str) -> String {
    match name {
        "_" | "" => "value".to_string(),
        "type" | "ref" | "mod" | "use" | "let" | "fn" | "pub" | "impl" | "trait" => {
            format!("{}_", name)
        }
        other => to_snake_case(other),
    }
}

fn extract_type_name(import: &str) -> &str {
    import
        .rsplit("::")
        .next()
        .unwrap_or(import)
}

pub fn print_generated_contract(contract: &GeneratedContract) {
    println!("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━");
    println!(" solang-lens — Soroban Stub: {}", contract.contract_name);
    println!("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━");
    println!();
    println!("{}", contract.full_source);

    let total_warnings: usize = contract.functions.iter().map(|f| f.warnings.len()).sum();
    if total_warnings > 0 {
        println!(
            "// {} warning(s) total across {} function(s)",
            total_warnings,
            contract.functions.len()
        );
    }
}

pub fn format_generated_contract(contract: &GeneratedContract) -> String {
    let mut out = String::new();
    out.push_str("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━\n");
    out.push_str(&format!(
        " solang-lens — Soroban Stub: {}\n",
        contract.contract_name
    ));
    out.push_str("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━\n\n");
    out.push_str(&contract.full_source);

    let total_warnings: usize = contract.functions.iter().map(|f| f.warnings.len()).sum();
    if total_warnings > 0 {
        out.push_str(&format!(
            "\n// {} warning(s) total across {} function(s)\n",
            total_warnings,
            contract.functions.len()
        ));
    }

    out
}
