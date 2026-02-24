use anyhow::Result;
use clap::{Parser, Subcommand};

mod compiler;
mod generator;
mod mapper;
mod report;
mod wasm;

#[derive(Parser)]
#[command(name = "solang-lens")]
#[command(version = "0.1.0")]
#[command(about = "Solang ↔ Soroban SDK comparative analysis tool")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    Analyze {
        input: std::path::PathBuf,
        #[arg(long)]
        json: bool,
        #[arg(long)]
        output: Option<std::path::PathBuf>,
    },
    Types {
        #[arg(long)]
        json: bool,
    },
    Diff {
        a: std::path::PathBuf,
        b: std::path::PathBuf,
        #[arg(long)]
        json: bool,
        #[arg(long)]
        output: Option<std::path::PathBuf>,
    },
    Wasm {
        input: std::path::PathBuf,
        #[arg(long)]
        json: bool,
        #[arg(long)]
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

fn main() -> Result<()> {
    let cli = Cli::parse();

    match cli.command {
        Commands::Analyze { input, json, output } => {
            run_analyze(&input, json, output.as_deref())?;
        }
        Commands::Types { json } => {
            let mapper = mapper::TypeMapper::new();
            if json {
                println!("{}", serde_json::to_string_pretty(mapper.full_table())?);
            } else {
                mapper::print_type_table(&mapper);
            }
        }
        Commands::Diff { a, b, json, output } => {
            run_diff(&a, &b, json, output.as_deref())?;
        }
        Commands::Wasm { input, json, output } => {
            run_wasm_only(&input, json, output.as_deref())?;
        }
    }

    Ok(())
}

fn run_wasm_only(
    input: &std::path::Path,
    json: bool,
    output: Option<&std::path::Path>,
) -> Result<()> {
    let compilation = compiler::compile_solidity(input)?;

    if compilation.wasm_blobs.is_empty() {
        eprintln!("No WASM blobs produced for {:?}", input);
        return Ok(());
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
                    out.push_str(&format!("\n[{}] WASM parse error: {}\n", blob.contract_name, e));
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
