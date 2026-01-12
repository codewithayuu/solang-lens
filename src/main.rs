use anyhow::Result;
use clap::{Parser, Subcommand};

mod compiler;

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
    Types,
    Diff {
        a: std::path::PathBuf,
        b: std::path::PathBuf,
    },
}

fn main() -> Result<()> {
    let cli = Cli::parse();

    match cli.command {
        Commands::Analyze { input, json, output } => {
            compiler::run_analyze(&input, json, output.as_deref())?;
        }
        Commands::Types => {
            println!("Type mapping table — Phase 2");
        }
        Commands::Diff { a, b } => {
            println!("Diff between {:?} and {:?} — Phase 3", a, b);
        }
    }

    Ok(())
}
