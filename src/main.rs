use anyhow::Result;
use clap::{Parser, Subcommand};

mod compiler;
mod generator;
mod mapper;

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
    },
}

fn main() -> Result<()> {
    let cli = Cli::parse();

    match cli.command {
        Commands::Analyze { input, json, output } => {
            let compilation = compiler::compile_solidity(&input)?;
            let type_mapper = mapper::TypeMapper::new();
            let gen = generator::SorobanGenerator::new(&type_mapper);

            if json {
                let mut all_generated = Vec::new();
                for contract in &compilation.contracts {
                    all_generated.push(gen.generate_contract(contract));
                }
                let payload = serde_json::json!({
                    "compilation": compilation,
                    "generated": all_generated,
                });
                let rendered = serde_json::to_string_pretty(&payload)?;
                match output.as_deref() {
                    Some(p) => std::fs::write(p, &rendered)?,
                    None => println!("{}", rendered),
                }
            } else {
                compiler::run_analyze(&input, false, None)?;
                println!();
                for contract in &compilation.contracts {
                    let generated = gen.generate_contract(contract);
                    generator::print_generated_contract(&generated);
                }
            }
        }
        Commands::Types { json } => {
            let mapper = mapper::TypeMapper::new();
            if json {
                let table = mapper.full_table();
                println!("{}", serde_json::to_string_pretty(table)?);
            } else {
                mapper::print_type_table(&mapper);
            }
        }
        Commands::Diff { a, b, json } => {
            println!("Diff {:?} ↔ {:?} — Phase 3 (json={})", a, b, json);
        }
    }

    Ok(())
}
