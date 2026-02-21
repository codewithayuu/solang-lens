use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use wasmparser::{
    BinaryReader, ExternalKind, Parser, Payload, TypeRef, ValType,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WasmImport {
    pub module: String,
    pub name: String,
    pub kind: String,
    pub descriptor: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WasmExport {
    pub name: String,
    pub kind: String,
    pub index: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WasmFunction {
    pub index: u32,
    pub type_index: u32,
    pub size_bytes: u32,
    pub local_count: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WasmGlobal {
    pub index: u32,
    pub ty: String,
    pub mutable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WasmMemory {
    pub index: u32,
    pub initial_pages: u64,
    pub maximum_pages: Option<u64>,
    pub initial_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WasmDataSegment {
    pub index: usize,
    pub size_bytes: usize,
    pub kind: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WasmCustomSection {
    pub name: String,
    pub size_bytes: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SectionSizes {
    pub type_section:     Option<usize>,
    pub import_section:   Option<usize>,
    pub function_section: Option<usize>,
    pub table_section:    Option<usize>,
    pub memory_section:   Option<usize>,
    pub global_section:   Option<usize>,
    pub export_section:   Option<usize>,
    pub code_section:     Option<usize>,
    pub data_section:     Option<usize>,
    pub custom_sections:  Vec<WasmCustomSection>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WasmCharacteristics {
    pub binary_size_bytes:      usize,
    pub binary_size_human:      String,
    pub function_count:         usize,
    pub import_count:           usize,
    pub export_count:           usize,
    pub global_count:           usize,
    pub memory_count:           usize,
    pub table_count:            usize,
    pub type_count:             usize,
    pub data_segment_count:     usize,
    pub imports:                Vec<WasmImport>,
    pub exports:                Vec<WasmExport>,
    pub globals:                Vec<WasmGlobal>,
    pub memories:               Vec<WasmMemory>,
    pub data_segments:          Vec<WasmDataSegment>,
    pub functions:              Vec<WasmFunction>,
    pub section_sizes:          SectionSizes,
    pub soroban_host_imports:   Vec<String>,
    pub has_start_function:     bool,
    pub estimated_stack_depth:  Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WasmComparison {
    pub solidity_wasm:   WasmCharacteristics,
    pub soroban_notes:   SorobanWasmNotes,
    pub divergences:     Vec<WasmDivergence>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SorobanWasmNotes {
    pub typical_binary_range:     String,
    pub typical_import_count:     String,
    pub typical_export_pattern:   String,
    pub metering_model:           String,
    pub restricted_instructions:  Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WasmDivergence {
    pub category:   String,
    pub finding:    String,
    pub severity:   WasmDivergenceSeverity,
    pub detail:     String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum WasmDivergenceSeverity {
    Info,
    Warning,
    Incompatible,
}

impl std::fmt::Display for WasmDivergenceSeverity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Info         => write!(f, "info"),
            Self::Warning      => write!(f, "warning"),
            Self::Incompatible => write!(f, "incompatible"),
        }
    }
}

pub fn analyze_wasm(bytes: &[u8]) -> Result<WasmCharacteristics> {
    let binary_size_bytes = bytes.len();
    let binary_size_human = human_size(binary_size_bytes);

    let mut imports             = Vec::new();
    let mut exports             = Vec::new();
    let mut globals             = Vec::new();
    let mut memories            = Vec::new();
    let mut data_segments       = Vec::new();
    let mut functions: Vec<WasmFunction> = Vec::new();
    let mut section_sizes       = SectionSizes {
        type_section:     None,
        import_section:   None,
        function_section: None,
        table_section:    None,
        memory_section:   None,
        global_section:   None,
        export_section:   None,
        code_section:     None,
        data_section:     None,
        custom_sections:  Vec::new(),
    };

    let mut type_count          = 0usize;
    let mut table_count         = 0usize;
    let mut has_start_function  = false;
    let mut function_type_map: Vec<u32> = Vec::new();
    let mut func_index_base     = 0u32;

    let parser = Parser::new(0);

    for payload in parser.parse_all(bytes) {
        let payload = payload.context("wasmparser payload error")?;

        match payload {
            Payload::TypeSection(reader) => {
                type_count = reader.count() as usize;
                section_sizes.type_section = Some(reader.range().len());
            }

            Payload::ImportSection(reader) => {
                section_sizes.import_section = Some(reader.range().len());
                for import in reader.into_iter() {
                    let import = import.context("import parse error")?;
                    let (kind, descriptor) = describe_type_ref(&import.ty);
                    if kind == "function" {
                        func_index_base += 1;
                    }
                    imports.push(WasmImport {
                        module:     import.module.to_string(),
                        name:       import.name.to_string(),
                        kind,
                        descriptor,
                    });
                }
            }

            Payload::FunctionSection(reader) => {
                section_sizes.function_section = Some(reader.range().len());
                for type_idx in reader.into_iter() {
                    function_type_map.push(type_idx.context("function section error")?);
                }
            }

            Payload::TableSection(reader) => {
                section_sizes.table_section = Some(reader.range().len());
                table_count = reader.count() as usize;
            }

            Payload::MemorySection(reader) => {
                section_sizes.memory_section = Some(reader.range().len());
                for (idx, mem) in reader.into_iter().enumerate() {
                    let mem = mem.context("memory parse error")?;
                    let initial_pages = mem.initial;
                    let maximum_pages = mem.maximum;
                    memories.push(WasmMemory {
                        index: idx as u32,
                        initial_pages,
                        maximum_pages,
                        initial_bytes: initial_pages * 65536,
                    });
                }
            }

            Payload::GlobalSection(reader) => {
                section_sizes.global_section = Some(reader.range().len());
                for (idx, global) in reader.into_iter().enumerate() {
                    let global = global.context("global parse error")?;
                    globals.push(WasmGlobal {
                        index:   idx as u32,
                        ty:      val_type_str(global.ty.content_type),
                        mutable: global.ty.mutable,
                    });
                }
            }

            Payload::ExportSection(reader) => {
                section_sizes.export_section = Some(reader.range().len());
                for export in reader.into_iter() {
                    let export = export.context("export parse error")?;
                    exports.push(WasmExport {
                        name:  export.name.to_string(),
                        kind:  external_kind_str(export.kind),
                        index: export.index,
                    });
                }
            }

            Payload::StartSection { func, .. } => {
                has_start_function = true;
                let _ = func;
            }

            Payload::CodeSectionStart { size, .. } => {
                section_sizes.code_section = Some(size as usize);
            }

            Payload::CodeSectionEntry(body) => {
                let func_offset = body.range().len() as u32;
                let locals_reader = body.get_locals_reader().context("locals reader")?;
                let local_count: u32 = locals_reader
                    .into_iter()
                    .filter_map(|l| l.ok())
                    .map(|(count, _)| count)
                    .sum();

                let abs_index = func_index_base + functions.len() as u32;
                let type_index = function_type_map
                    .get(functions.len())
                    .copied()
                    .unwrap_or(0);

                functions.push(WasmFunction {
                    index:      abs_index,
                    type_index,
                    size_bytes: func_offset,
                    local_count,
                });
            }

            Payload::DataSection(reader) => {
                section_sizes.data_section = Some(reader.range().len());
                for (idx, segment) in reader.into_iter().enumerate() {
                    let segment = segment.context("data segment error")?;
                    let kind = match &segment.kind {
                        wasmparser::DataKind::Active { .. } => "active",
                        wasmparser::DataKind::Passive        => "passive",
                    };
                    data_segments.push(WasmDataSegment {
                        index:      idx,
                        size_bytes: segment.data.len(),
                        kind:       kind.to_string(),
                    });
                }
            }

            Payload::CustomSection(reader) => {
                section_sizes.custom_sections.push(WasmCustomSection {
                    name:       reader.name().to_string(),
                    size_bytes: reader.data().len(),
                });
            }

            _ => {}
        }
    }

    let soroban_host_imports = imports
        .iter()
        .filter(|i| i.module == "e" || i.module.starts_with("soroban"))
        .map(|i| format!("{}::{}", i.module, i.name))
        .collect();

    let estimated_stack_depth = estimate_max_stack(&functions);

    Ok(WasmCharacteristics {
        binary_size_bytes,
        binary_size_human,
        function_count:     functions.len(),
        import_count:       imports.len(),
        export_count:       exports.len(),
        global_count:       globals.len(),
        memory_count:       memories.len(),
        table_count,
        type_count,
        data_segment_count: data_segments.len(),
        imports,
        exports,
        globals,
        memories,
        data_segments,
        functions,
        section_sizes,
        soroban_host_imports,
        has_start_function,
        estimated_stack_depth,
    })
}

pub fn compare_wasm(characteristics: &WasmCharacteristics) -> WasmComparison {
    let soroban_notes = SorobanWasmNotes {
        typical_binary_range:   "10–200 KB (stripped, no debug info)".to_string(),
        typical_import_count:   "5–30 host function imports from the `e` module".to_string(),
        typical_export_pattern: "contract entry points + `_` memory export".to_string(),
        metering_model:         "CPU instructions + read/write bytes + event bytes, \
                                  billed per-invocation as Soroban resource fees"
                                    .to_string(),
        restricted_instructions: vec![
            "f32/f64 arithmetic (no floating point)".to_string(),
            "system calls (no OS interface)".to_string(),
            "SIMD instructions (not supported)".to_string(),
            "threads / atomics (disabled)".to_string(),
            "dynamic linking (single module only)".to_string(),
        ],
    };

    let divergences = collect_divergences(characteristics);

    WasmComparison {
        solidity_wasm: characteristics.clone(),
        soroban_notes,
        divergences,
    }
}

fn collect_divergences(c: &WasmCharacteristics) -> Vec<WasmDivergence> {
    let mut out = Vec::new();

    if c.has_start_function {
        out.push(WasmDivergence {
            category: "lifecycle".to_string(),
            finding:  "WASM start function present".to_string(),
            severity: WasmDivergenceSeverity::Incompatible,
            detail:   "Soroban host does not execute the WASM start function. \
                        Initialization logic must move to an explicit `init` entry point."
                .to_string(),
        });
    }

    let evm_imports: Vec<&WasmImport> = c
        .imports
        .iter()
        .filter(|i| {
            i.module == "ethereum"
                || i.module == "evm"
                || i.module.contains("solang")
        })
        .collect();

    if !evm_imports.is_empty() {
        out.push(WasmDivergence {
            category: "imports".to_string(),
            finding:  format!(
                "{} EVM-specific host import(s) detected",
                evm_imports.len()
            ),
            severity: WasmDivergenceSeverity::Incompatible,
            detail: format!(
                "Imports [{}] target the EVM host interface and will not resolve \
                  in the Soroban host environment.",
                evm_imports
                    .iter()
                    .map(|i| format!("{}::{}", i.module, i.name))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        });
    }

    let missing_memory_export = !c.exports.iter().any(|e| e.name == "memory");
    if missing_memory_export && !c.memories.is_empty() {
        out.push(WasmDivergence {
            category: "exports".to_string(),
            finding:  "memory not exported".to_string(),
            severity: WasmDivergenceSeverity::Warning,
            detail:   "Soroban requires linear memory to be exported as `memory`. \
                        Solang targeting EVM may not emit this export."
                .to_string(),
        });
    }

    if c.binary_size_bytes > 512 * 1024 {
        out.push(WasmDivergence {
            category: "size".to_string(),
            finding:  format!("binary size {} exceeds 512 KB", c.binary_size_human),
            severity: WasmDivergenceSeverity::Warning,
            detail:   "Soroban enforces a WASM binary size limit (currently 64 KB for \
                        Soroban Classic, larger for Stellar mainnet configs). Large binaries \
                        incur high upload fees and may be rejected."
                .to_string(),
        });
    }

    if c.table_count > 0 {
        out.push(WasmDivergence {
            category: "tables".to_string(),
            finding:  format!("{} WASM table(s) found", c.table_count),
            severity: WasmDivergenceSeverity::Warning,
            detail:   "Soroban supports function tables but indirect calls via \
                        call_indirect are restricted. Dynamic dispatch patterns \
                        from Solidity virtual functions may not translate."
                .to_string(),
        });
    }

    let global_mutable_count = c.globals.iter().filter(|g| g.mutable).count();
    if global_mutable_count > 0 {
        out.push(WasmDivergence {
            category: "globals".to_string(),
            finding:  format!("{} mutable global(s)", global_mutable_count),
            severity: WasmDivergenceSeverity::Info,
            detail:   "Mutable globals are used by Solang for EVM scratch space / \
                        stack pointer emulation. In Soroban, contract state lives \
                        in host storage — mutable globals reset each invocation."
                .to_string(),
        });
    }

    for seg in &c.data_segments {
        if seg.kind == "passive" {
            out.push(WasmDivergence {
                category: "data".to_string(),
                finding:  format!("passive data segment {} ({} bytes)", seg.index, seg.size_bytes),
                severity: WasmDivergenceSeverity::Warning,
                detail:   "Passive data segments (used with memory.init / data.drop) \
                            require bulk-memory WASM proposal support. Soroban's \
                            host may not enable all proposals."
                    .to_string(),
            });
        }
    }

    let large_funcs: Vec<&WasmFunction> = c
        .functions
        .iter()
        .filter(|f| f.size_bytes > 4096)
        .collect();

    if !large_funcs.is_empty() {
        out.push(WasmDivergence {
            category: "code-size".to_string(),
            finding:  format!("{} function(s) exceed 4 KB each", large_funcs.len()),
            severity: WasmDivergenceSeverity::Info,
            detail:   format!(
                "Function indices [{}] are large. Soroban meters CPU instructions \
                  per-function; large functions accumulate high resource fees.",
                large_funcs
                    .iter()
                    .map(|f| f.index.to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        });
    }

    if c.soroban_host_imports.is_empty() && !c.imports.is_empty() {
        out.push(WasmDivergence {
            category: "imports".to_string(),
            finding:  "no Soroban host imports detected".to_string(),
            severity: WasmDivergenceSeverity::Info,
            detail:   "This binary imports from non-Soroban modules only. \
                        A native Soroban contract would import from the `e` module \
                        (Soroban host environment)."
                .to_string(),
        });
    }

    out
}

fn describe_type_ref(ty: &TypeRef) -> (String, String) {
    match ty {
        TypeRef::Func(idx)   => ("function".to_string(), format!("type[{}]", idx)),
        TypeRef::Table(t)    => ("table".to_string(), format!("{:?}", t.element_type)),
        TypeRef::Memory(m)   => (
            "memory".to_string(),
            format!("{}..{}", m.initial, m.maximum.map_or("∞".to_string(), |m| m.to_string())),
        ),
        TypeRef::Global(g)   => (
            "global".to_string(),
            format!(
                "{} {}",
                if g.mutable { "mut" } else { "const" },
                val_type_str(g.content_type)
            ),
        ),
        TypeRef::Tag(t)      => ("tag".to_string(), format!("type[{}]", t.func_type_idx)),
    }
}

fn val_type_str(ty: ValType) -> String {
    match ty {
        ValType::I32 => "i32".to_string(),
        ValType::I64 => "i64".to_string(),
        ValType::F32 => "f32".to_string(),
        ValType::F64 => "f64".to_string(),
        ValType::V128 => "v128".to_string(),
        ValType::Ref(r) => format!("ref({:?})", r),
    }
}

fn external_kind_str(kind: ExternalKind) -> String {
    match kind {
        ExternalKind::Func   => "function".to_string(),
        ExternalKind::Table  => "table".to_string(),
        ExternalKind::Memory => "memory".to_string(),
        ExternalKind::Global => "global".to_string(),
        ExternalKind::Tag    => "tag".to_string(),
    }
}

fn estimate_max_stack(functions: &[WasmFunction]) -> Option<u32> {
    if functions.is_empty() {
        return None;
    }
    Some(functions.iter().map(|f| f.local_count).max().unwrap_or(0))
}

fn human_size(bytes: usize) -> String {
    const KB: usize = 1024;
    const MB: usize = 1024 * KB;
    if bytes >= MB {
        format!("{:.2} MB", bytes as f64 / MB as f64)
    } else if bytes >= KB {
        format!("{:.2} KB", bytes as f64 / KB as f64)
    } else {
        format!("{} B", bytes)
    }
}

pub fn render_wasm_text(comparison: &WasmComparison) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    let c = &comparison.solidity_wasm;

    writeln!(out, "║").unwrap();
    writeln!(out, "║  ┌─ WASM Characteristics ────────────────────────────────────────────────┐").unwrap();
    writeln!(out, "║  │  Binary size          : {} ({} bytes)", c.binary_size_human, c.binary_size_bytes).unwrap();
    writeln!(out, "║  │  Functions            : {}", c.function_count).unwrap();
    writeln!(out, "║  │  Imports              : {}", c.import_count).unwrap();
    writeln!(out, "║  │  Exports              : {}", c.export_count).unwrap();
    writeln!(out, "║  │  Globals              : {} ({} mutable)",
        c.global_count,
        c.globals.iter().filter(|g| g.mutable).count()
    ).unwrap();
    writeln!(out, "║  │  Memories             : {}", c.memory_count).unwrap();
    writeln!(out, "║  │  Tables               : {}", c.table_count).unwrap();
    writeln!(out, "║  │  Types                : {}", c.type_count).unwrap();
    writeln!(out, "║  │  Data segments        : {}", c.data_segment_count).unwrap();
    writeln!(out, "║  │  Start function       : {}", if c.has_start_function { "yes" } else { "no" }).unwrap();
    writeln!(out, "║  │  Soroban host imports : {}", c.soroban_host_imports.len()).unwrap();

    writeln!(out, "║  │").unwrap();
    writeln!(out, "║  │  Section breakdown:").unwrap();
    render_section_size(&mut out, "type",     c.section_sizes.type_section);
    render_section_size(&mut out, "import",   c.section_sizes.import_section);
    render_section_size(&mut out, "function", c.section_sizes.function_section);
    render_section_size(&mut out, "table",    c.section_sizes.table_section);
    render_section_size(&mut out, "memory",   c.section_sizes.memory_section);
    render_section_size(&mut out, "global",   c.section_sizes.global_section);
    render_section_size(&mut out, "export",   c.section_sizes.export_section);
    render_section_size(&mut out, "code",     c.section_sizes.code_section);
    render_section_size(&mut out, "data",     c.section_sizes.data_section);

    for custom in &c.section_sizes.custom_sections {
        writeln!(
            out,
            "║  │    custom[{:<12}] : {}",
            custom.name,
            human_size(custom.size_bytes)
        )
        .unwrap();
    }

    if !c.imports.is_empty() {
        writeln!(out, "║  │").unwrap();
        writeln!(out, "║  │  Imports:").unwrap();
        for imp in c.imports.iter().take(12) {
            writeln!(
                out,
                "║  │    {:<12} :: {:<28} [{}]",
                imp.module, imp.name, imp.kind
            )
            .unwrap();
        }
        if c.imports.len() > 12 {
            writeln!(out, "║  │    … {} more", c.imports.len() - 12).unwrap();
        }
    }

    if !c.exports.is_empty() {
        writeln!(out, "║  │").unwrap();
        writeln!(out, "║  │  Exports:").unwrap();
        for exp in c.exports.iter().take(12) {
            writeln!(
                out,
                "║  │    {:<30} [{}] index={}",
                exp.name, exp.kind, exp.index
            )
            .unwrap();
        }
        if c.exports.len() > 12 {
            writeln!(out, "║  │    … {} more", c.exports.len() - 12).unwrap();
        }
    }

    writeln!(out, "║  │").unwrap();
    writeln!(out, "║  │  Soroban reference:").unwrap();
    writeln!(out, "║  │    typical binary  : {}", comparison.soroban_notes.typical_binary_range).unwrap();
    writeln!(out, "║  │    typical imports : {}", comparison.soroban_notes.typical_import_count).unwrap();
    writeln!(out, "║  │    export pattern  : {}", comparison.soroban_notes.typical_export_pattern).unwrap();
    writeln!(out, "║  │    metering model  : {}", comparison.soroban_notes.metering_model).unwrap();

    writeln!(out, "║  │").unwrap();
    writeln!(out, "║  │  Restricted instructions in Soroban:").unwrap();
    for instr in &comparison.soroban_notes.restricted_instructions {
        writeln!(out, "║  │    • {}", instr).unwrap();
    }
    writeln!(out, "║  └────────────────────────────────────────────────────────────────────────┘").unwrap();

    if !comparison.divergences.is_empty() {
        writeln!(out, "║").unwrap();
        writeln!(out, "║  ┌─ WASM Divergences ─────────────────────────────────────────────────────┐").unwrap();
        for div in &comparison.divergences {
            let marker = match div.severity {
                WasmDivergenceSeverity::Incompatible => "✗",
                WasmDivergenceSeverity::Warning      => "⚠",
                WasmDivergenceSeverity::Info         => "·",
            };
            writeln!(
                out,
                "║  │  {} [{:<12}] {}",
                marker, div.category, div.finding
            )
            .unwrap();
            writeln!(out, "║  │    {}", truncate_str(&div.detail, 70)).unwrap();
            writeln!(out, "║  │").unwrap();
        }
        writeln!(out, "║  └────────────────────────────────────────────────────────────────────────┘").unwrap();
    }

    out
}

fn render_section_size(out: &mut String, name: &str, size: Option<usize>) {
    use std::fmt::Write;
    match size {
        Some(s) => writeln!(out, "║  │    {:<18} : {}", name, human_size(s)).unwrap(),
        None    => writeln!(out, "║  │    {:<18} : —", name).unwrap(),
    }
}

fn truncate_str(s: &str, max: usize) -> String {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= max {
        s.to_string()
    } else {
        format!("{}…", chars[..max - 1].iter().collect::<String>())
    }
}
