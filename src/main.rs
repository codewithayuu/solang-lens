use anyhow::Result;
use clap::{Parser, Subcommand};
use std::process;

mod compiler;
mod generator;
mod mapper;
mod report;
mod wasm;

#[derive(Parser)]
#[command(name = "solang-lens")]
#[command(version = env!("CARGO_PKG_VERSION"))]
#[command(about = "Solang ↔ Soroban SDK comparative analysis tool")]
#[command(long_about = "\
solang-lens parses Solidity source files using the Solang compiler library,
extracts the contract ABI, generates equivalent Soroban Rust SDK stubs, and
produces a structured divergence report covering type system gaps, ABI surface
differences, calling convention mismatches, and WASM binary characteristics.

Designed to support comparative analysis between Solang and the Soroban SDK
for Hyperledger Solang mentorship research.")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    #[command(about = "Compile a Solidity file and emit the full divergence report")]
    Analyze {
        #[arg(help = "Path to the .sol source file")]
        input: std::path::PathBuf,
        #[arg(long, help = "Emit JSON instead of human-readable text")]
        json: bool,
        #[arg(long, help = "Write output to file instead of stdout")]
        output: Option<std::path::PathBuf>,
    },
    #[command(about = "Print the Solidity → Soroban type mapping table")]
    Types {
        #[arg(long, help = "Emit JSON")]
        json: bool,
    },
    #[command(about = "Compare the ABI surface of two Solidity contracts")]
    Diff {
        #[arg(help = "First .sol file")]
        a: std::path::PathBuf,
        #[arg(help = "Second .sol file")]
        b: std::path::PathBuf,
        #[arg(long, help = "Emit JSON")]
        json: bool,
        #[arg(long, help = "Write output to file")]
        output: Option<std::path::PathBuf>,
    },
    #[command(about = "Analyze only the WASM characteristics of a compiled contract")]
    Wasm {
        #[arg(help = "Path to the .sol source file")]
        input: std::path::PathBuf,
        #[arg(long, help = "Emit JSON")]
        json: bool,
        #[arg(long, help = "Write output to file")]
        output: Option<std::path::PathBuf>,
    },
}

fn run_analyze(
    input: &std::path::Path,
    json: bool,
    output: Option<&std::path::Path>,
) -> Result<()> {
    let compilation = compiler::compile_solidity(input)?;
    let mapper = mapper::TypeMapper::new();
    let generator = generator::SorobanGenerator::new(&mapper);
    let builder = report::ReportBuilder::new(&mapper, &generator);
    let divergence = builder.build(&compilation);

    let rendered = if json {
        let generated: Vec<_> = compilation
            .contracts
            .iter()
            .map(|c| generator.generate_contract(c))
            .collect();

        serde_json::to_string_pretty(&serde_json::json!({
            "compilation": compilation,
            "generated": generated,
            "divergence_report": divergence,
        }))?
    } else {
        let mut out = String::new();
        out.push_str(&compiler::format_abi_text(&compilation));
        out.push('\n');
        for contract in &compilation.contracts {
            let generated = generator.generate_contract(contract);
            out.push_str(&generator::format_generated_contract(&generated));
            out.push('\n');
        }
        out.push_str(&report::render_text_report(&divergence));
        out
    };

    emit_output(&rendered, output)
}

fn run_diff(
    a: &std::path::Path,
    b: &std::path::Path,
    json: bool,
    output: Option<&std::path::Path>,
) -> Result<()> {
    let output_a = compiler::compile_solidity(a)?;
    let output_b = compiler::compile_solidity(b)?;
    let diff = report::build_diff_report(&output_a, &output_b);

    let rendered = if json {
        serde_json::to_string_pretty(&diff)?
    } else {
        report::render_text_diff(&diff)
    };

    emit_output(&rendered, output)
}

fn main() {
    if let Err(e) = run() {
        eprintln!("error: {:#}", e);
        process::exit(1);
    }
}

fn run() -> Result<()> {
    let cli = Cli::parse();

    match cli.command {
        Commands::Analyze { input, json, output } => {
            run_analyze(&input, json, output.as_deref())
        }
        Commands::Types { json } => {
            let mapper = mapper::TypeMapper::new();
            let rendered = if json {
                serde_json::to_string_pretty(mapper.full_table())?
            } else {
                let mut out = String::new();
                mapper::print_type_table_to_string(&mapper, &mut out);
                out
            };
            emit_output(&rendered, None)
        }
        Commands::Diff { a, b, json, output } => {
            run_diff(&a, &b, json, output.as_deref())
        }
        Commands::Wasm { input, json, output } => {
            run_wasm_only(&input, json, output.as_deref())
        }
    }
}

fn run_wasm_only(
    input: &std::path::Path,
    json: bool,
    output: Option<&std::path::Path>,
) -> Result<()> {
    let compilation = compiler::compile_solidity(input)?;

    if compilation.wasm_blobs.iter().all(|b| b.bytes.is_empty()) {
        anyhow::bail!("no WASM output produced for {:?}", input);
    }

    let rendered = if json {
        let analyses: Vec<serde_json::Value> = compilation
            .wasm_blobs
            .iter()
            .filter(|b| !b.bytes.is_empty())
            .filter_map(|b| {
                wasm::analyze_wasm(&b.bytes).ok().map(|chars| {
                    let comparison = wasm::compare_wasm(&chars);
                    serde_json::json!({
                        "contract": b.contract_name,
                        "analysis": comparison,
                    })
                })
            })
            .collect();
        serde_json::to_string_pretty(&analyses)?
    } else {
        let mut out = String::new();
        out.push_str("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━\n");
        out.push_str(" solang-lens — WASM Analysis\n");
        out.push_str(&format!(" Source: {}\n", compilation.source_file));
        out.push_str("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━\n");

        for blob in &compilation.wasm_blobs {
            if blob.bytes.is_empty() {
                out.push_str(&format!("\n[{}] — no WASM output\n", blob.contract_name));
                continue;
            }
            match wasm::analyze_wasm(&blob.bytes) {
                Ok(chars) => {
                    let comparison = wasm::compare_wasm(&chars);
                    out.push_str(&format!("\n╔══ {} ══\n", blob.contract_name));
                    out.push_str(&wasm::render_wasm_text(&comparison));
                    out.push_str("╚══\n");
                }
                Err(e) => {
                    out.push_str(&format!(
                        "\n[{}] WASM parse error: {:#}\n",
                        blob.contract_name, e
                    ));
                }
            }
        }
        out
    };

    emit_output(&rendered, output)
}

fn emit_output(rendered: &str, output: Option<&std::path::Path>) -> Result<()> {
    match output {
        Some(p) => {
            std::fs::write(p, rendered)?;
            eprintln!("Written to {}", p.display());
        }
        None => print!("{}", rendered),
    }
    Ok(())
}
