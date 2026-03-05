use crate::compiler::AbiParam;
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum MappingFidelity {
    Exact,
    PrecisionLoss,
    SemanticShift,
    Approximation,
    Unmappable,
}

impl std::fmt::Display for MappingFidelity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MappingFidelity::Exact => write!(f, "exact"),
            MappingFidelity::PrecisionLoss => write!(f, "precision-loss"),
            MappingFidelity::SemanticShift => write!(f, "semantic-shift"),
            MappingFidelity::Approximation => write!(f, "approximation"),
            MappingFidelity::Unmappable => write!(f, "unmappable"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TypeMapping {
    pub solidity: String,
    pub soroban: String,
    pub fidelity: MappingFidelity,
    pub note: Option<String>,
    pub import: Option<String>,
}

impl TypeMapping {
    fn exact(sol: &str, sor: &str) -> Self {
        Self {
            solidity: sol.to_string(),
            soroban: sor.to_string(),
            fidelity: MappingFidelity::Exact,
            note: None,
            import: None,
        }
    }

    fn with_note(mut self, note: &str) -> Self {
        self.note = Some(note.to_string());
        self
    }

    fn with_import(mut self, import: &str) -> Self {
        self.import = Some(import.to_string());
        self
    }

    fn precision_loss(sol: &str, sor: &str, note: &str) -> Self {
        Self {
            solidity: sol.to_string(),
            soroban: sor.to_string(),
            fidelity: MappingFidelity::PrecisionLoss,
            note: Some(note.to_string()),
            import: None,
        }
    }

    fn semantic_shift(sol: &str, sor: &str, note: &str) -> Self {
        Self {
            solidity: sol.to_string(),
            soroban: sor.to_string(),
            fidelity: MappingFidelity::SemanticShift,
            note: Some(note.to_string()),
            import: None,
        }
    }

    fn approximation(sol: &str, sor: &str, note: &str) -> Self {
        Self {
            solidity: sol.to_string(),
            soroban: sor.to_string(),
            fidelity: MappingFidelity::Approximation,
            note: Some(note.to_string()),
            import: None,
        }
    }

    fn unmappable(sol: &str, note: &str) -> Self {
        Self {
            solidity: sol.to_string(),
            soroban: "—".to_string(),
            fidelity: MappingFidelity::Unmappable,
            note: Some(note.to_string()),
            import: None,
        }
    }
}

pub struct TypeMapper {
    table: IndexMap<String, TypeMapping>,
}

impl TypeMapper {
    pub fn new() -> Self {
        let mut table: IndexMap<String, TypeMapping> = IndexMap::new();

        let entries: &[(&str, TypeMapping)] = &[
            ("bool", TypeMapping::exact("bool", "bool")),
            (
                "uint256",
                TypeMapping::precision_loss(
                    "uint256",
                    "i128",
                    "Solidity uint256 is 256-bit unsigned; i128 is 128-bit signed. \
                     Use soroban_sdk::U256 for lossless mapping at cost of ergonomics.",
                )
                .with_import("soroban_sdk::U256"),
            ),
            (
                "uint128",
                TypeMapping::precision_loss(
                    "uint128",
                    "i128",
                    "uint128 maps to i128 but loses the unsigned semantic. \
                     Values above i128::MAX will overflow.",
                ),
            ),
            (
                "uint64",
                TypeMapping::exact("uint64", "u64"),
            ),
            (
                "uint32",
                TypeMapping::exact("uint32", "u32"),
            ),
            (
                "uint16",
                TypeMapping::exact("uint16", "u32"),
            ),
            (
                "uint8",
                TypeMapping::exact("uint8", "u32"),
            ),
            (
                "int256",
                TypeMapping::precision_loss(
                    "int256",
                    "i128",
                    "int256 is 256-bit signed; i128 truncates to 128-bit. \
                     Use soroban_sdk::I256 for lossless mapping.",
                )
                .with_import("soroban_sdk::I256"),
            ),
            (
                "int128",
                TypeMapping::exact("int128", "i128"),
            ),
            (
                "int64",
                TypeMapping::exact("int64", "i64"),
            ),
            (
                "int32",
                TypeMapping::exact("int32", "i32"),
            ),
            (
                "int16",
                TypeMapping::exact("int16", "i32"),
            ),
            (
                "int8",
                TypeMapping::exact("int8", "i32"),
            ),
            (
                "address",
                TypeMapping::semantic_shift(
                    "address",
                    "Address",
                    "Solidity address is a 20-byte EVM account. Soroban Address \
                     wraps either an AccountId (Ed25519) or a ContractId, with \
                     runtime auth semantics via require_auth().",
                )
                .with_import("soroban_sdk::Address"),
            ),
            (
                "address payable",
                TypeMapping::semantic_shift(
                    "address payable",
                    "Address",
                    "Payable distinction does not exist in Soroban. \
                     Native asset transfers use the token interface explicitly.",
                )
                .with_import("soroban_sdk::Address"),
            ),
            (
                "bytes32",
                TypeMapping::exact("bytes32", "BytesN<32>")
                    .with_import("soroban_sdk::BytesN"),
            ),
            (
                "bytes16",
                TypeMapping::exact("bytes16", "BytesN<16>")
                    .with_import("soroban_sdk::BytesN"),
            ),
            (
                "bytes4",
                TypeMapping::exact("bytes4", "BytesN<4>")
                    .with_import("soroban_sdk::BytesN"),
            ),
            (
                "bytes",
                TypeMapping::approximation(
                    "bytes",
                    "Bytes",
                    "Dynamic byte arrays map to soroban_sdk::Bytes. \
                     No in-place mutation; operations return new allocations.",
                )
                .with_import("soroban_sdk::Bytes"),
            ),
            (
                "string",
                TypeMapping::semantic_shift(
                    "string",
                    "String",
                    "Soroban String is an env-managed, immutable SCVal string. \
                     No concatenation operators; use Bytes for mutation patterns.",
                )
                .with_import("soroban_sdk::String"),
            ),
            (
                "uint256[]",
                TypeMapping::approximation(
                    "uint256[]",
                    "Vec<i128>",
                    "Dynamic arrays map to soroban_sdk::Vec. \
                     Element type inherits uint256 precision loss.",
                )
                .with_import("soroban_sdk::Vec"),
            ),
            (
                "address[]",
                TypeMapping::approximation(
                    "address[]",
                    "Vec<Address>",
                    "Dynamic arrays of address map to Vec<Address>.",
                )
                .with_import("soroban_sdk::Vec"),
            ),
        ];

        for (key, mapping) in entries {
            table.insert(key.to_string(), mapping.clone());
        }

        Self { table }
    }

    pub fn map_type(&self, solidity_type: &str) -> TypeMapping {
        let normalized = normalize_type(solidity_type);

        if let Some(m) = self.table.get(&normalized) {
            return m.clone();
        }

        if let Some(m) = self.resolve_dynamic(&normalized) {
            return m;
        }

        TypeMapping::unmappable(
            solidity_type,
            "No direct Soroban equivalent found. Manual mapping required.",
        )
    }

    fn resolve_dynamic(&self, ty: &str) -> Option<TypeMapping> {
        if ty.starts_with("mapping(") {
            return Some(self.map_mapping_type(ty));
        }

        if ty.ends_with("[]") {
            let inner = &ty[..ty.len() - 2];
            let inner_mapped = self.map_type(inner);
            return Some(TypeMapping::approximation(
                ty,
                &format!("Vec<{}>", inner_mapped.soroban),
                "Dynamic array. soroban_sdk::Vec is host-managed; \
                 no stack allocation.",
            ).with_import("soroban_sdk::Vec"));
        }

        if let Some(rest) = ty.strip_prefix("bytes") {
            if let Ok(n) = rest.parse::<u32>() {
                if n > 0 && n <= 32 {
                    return Some(
                        TypeMapping::exact(ty, &format!("BytesN<{}>", n))
                            .with_import("soroban_sdk::BytesN"),
                    );
                }
            }
        }

        if let Some(rest) = ty.strip_prefix("uint") {
            if let Ok(bits) = rest.parse::<u32>() {
                return Some(match bits {
                    8 | 16 | 32 => TypeMapping::exact(ty, "u32"),
                    64 => TypeMapping::exact(ty, "u64"),
                    128 => TypeMapping::precision_loss(
                        ty, "i128",
                        "uint128 loses unsigned semantic in i128.",
                    ),
                    _ => TypeMapping::precision_loss(
                        ty,
                        "i128",
                        "Large uint truncated to i128. Use U256 for fidelity.",
                    ).with_import("soroban_sdk::U256"),
                });
            }
        }

        if let Some(rest) = ty.strip_prefix("int") {
            if let Ok(bits) = rest.parse::<u32>() {
                return Some(match bits {
                    8 | 16 | 32 => TypeMapping::exact(ty, "i32"),
                    64 => TypeMapping::exact(ty, "i64"),
                    128 => TypeMapping::exact(ty, "i128"),
                    _ => TypeMapping::precision_loss(
                        ty,
                        "i128",
                        "Large int truncated to i128. Use I256 for fidelity.",
                    ).with_import("soroban_sdk::I256"),
                });
            }
        }

        if ty.starts_with("storage ") {
            let inner = ty.strip_prefix("storage ").unwrap();
            let inner_mapped = self.map_type(inner);
            return Some(TypeMapping::semantic_shift(
                ty,
                &inner_mapped.soroban,
                "Solidity storage references don't exist in Soroban. \
                 Use Env::storage() with explicit keys.",
            ));
        }

        None
    }

    fn map_mapping_type(&self, ty: &str) -> TypeMapping {
        let inner = ty
            .strip_prefix("mapping(")
            .and_then(|s| s.strip_suffix(")"));

        if let Some(inner) = inner {
            if let Some(arrow_pos) = inner.find(" => ") {
                let key_str = &inner[..arrow_pos];
                let val_str = &inner[arrow_pos + 4..];
                let key_mapped = self.map_type(key_str);
                let val_mapped = self.map_type(val_str);
                return TypeMapping::semantic_shift(
                    ty,
                    &format!("Map<{}, {}>", key_mapped.soroban, val_mapped.soroban),
                    "Solidity mapping is a storage-level hash table with no \
                     iteration. Soroban Map is a sorted, iterable, value-type \
                     collection — semantics differ significantly.",
                )
                .with_import("soroban_sdk::Map");
            }
        }

        TypeMapping::unmappable(ty, "Could not parse mapping type structure.")
    }

    pub fn full_table(&self) -> &IndexMap<String, TypeMapping> {
        &self.table
    }

    pub fn map_params(&self, params: &[AbiParam]) -> Vec<MappedParam> {
        params
            .iter()
            .map(|p| MappedParam {
                original: p.clone(),
                mapping: self.map_type(&p.ty),
            })
            .collect()
    }
}

impl Default for TypeMapper {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MappedParam {
    pub original: AbiParam,
    pub mapping: TypeMapping,
}

fn normalize_type(ty: &str) -> String {
    ty.trim()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn print_type_table(mapper: &TypeMapper) {
    let table = mapper.full_table();

    println!("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━");
    println!(" solang-lens — Solidity → Soroban Type Mapping Table");
    println!("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━");
    println!(
        "{:<22} {:<25} {:<18} {}",
        "Solidity", "Soroban", "Fidelity", "Note"
    );
    println!("{}", "─".repeat(80));

    for (_, mapping) in table {
        let note = mapping
            .note
            .as_deref()
            .unwrap_or("")
            .chars()
            .take(45)
            .collect::<String>();
        let note_display = if mapping.note.as_deref().unwrap_or("").len() > 45 {
            format!("{}…", note)
        } else {
            note
        };

        println!(
            "{:<22} {:<25} {:<18} {}",
            mapping.solidity, mapping.soroban, mapping.fidelity, note_display
        );
    }

    println!("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━");
    println!(
        "  {} entries | fidelity: exact · precision-loss · semantic-shift · approximation · unmappable",
        table.len()
    );
}

pub fn print_type_table_to_string(mapper: &TypeMapper, out: &mut String) {
    use std::fmt::Write;
    let table = mapper.full_table();

    writeln!(out, "━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━").unwrap();
    writeln!(out, " solang-lens — Solidity → Soroban Type Mapping Table").unwrap();
    writeln!(out, "━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━").unwrap();
    writeln!(out, "{:<22} {:<25} {:<18} {}", "Solidity", "Soroban", "Fidelity", "Note").unwrap();
    writeln!(out, "{}", "─".repeat(80)).unwrap();

    for (_, mapping) in table {
        let note    = mapping.note.as_deref().unwrap_or("");
        let trimmed = note.chars().take(45).collect::<String>();
        let display = if note.len() > 45 { format!("{}…", trimmed) } else { trimmed };
        writeln!(
            out,
            "{:<22} {:<25} {:<18} {}",
            mapping.solidity, mapping.soroban, mapping.fidelity, display
        )
        .unwrap();
    }

    writeln!(out, "━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━").unwrap();
    writeln!(out, "  {} entries", table.len()).unwrap();
}
