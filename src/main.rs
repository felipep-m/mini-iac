mod cli;
mod engine;
mod error;
mod inspector;
mod manifest;

use clap::Parser;
use cli::{Cli, Commands};
use colored::Colorize;
use engine::diff::DiffEngine;
use engine::executor::{ApplyOptions, ExecutionEngine};
use error::IacError;
use inspector::Inspector;
use manifest::Manifest;
use std::io::{self, Write};
use std::process::ExitCode;

fn main() -> ExitCode {
    let cli = Cli::parse();

    match run(cli) {
        Ok(code) => code,
        Err(err) => {
            eprintln!("{} {}", "Error:".red().bold(), err);
            match err {
                IacError::ManifestRead { .. }
                | IacError::ManifestParse(_)
                | IacError::Validation(_) => ExitCode::from(2),
                IacError::Inspection(_) | IacError::Execution(_) => ExitCode::from(1),
            }
        }
    }
}

fn run(cli: Cli) -> Result<ExitCode, IacError> {
    if cli.verbose && !cli.json {
        eprintln!(
            "{} Loading manifest from '{}'",
            "[DEBUG]".dimmed(),
            cli.file.display()
        );
    }

    let manifest = Manifest::from_file(&cli.file)?;

    match cli.command {
        Commands::Validate => {
            if cli.json {
                let output = serde_json::json!({
                    "valid": true,
                    "manifest": manifest.metadata.name,
                    "resources_count": manifest.total_resources(),
                });
                println!("{}", serde_json::to_string_pretty(&output).unwrap());
            } else {
                println!(
                    "{} Manifest '{}' is valid ({} resources declared).",
                    "✔".green().bold(),
                    manifest.metadata.name.bold(),
                    manifest.total_resources()
                );
            }
            Ok(ExitCode::SUCCESS)
        }

        Commands::Plan => {
            let observed = Inspector::inspect(&manifest)?;
            let plan = DiffEngine::compute(&manifest, &observed);

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&plan).unwrap());
            } else {
                DiffEngine::print_human(&plan, cli.verbose);
            }

            Ok(ExitCode::SUCCESS)
        }

        Commands::Apply {
            dry_run,
            auto_approve,
            backup,
        } => {
            let observed = Inspector::inspect(&manifest)?;
            let plan = DiffEngine::compute(&manifest, &observed);

            if !cli.json {
                DiffEngine::print_human(&plan, cli.verbose);
            }

            if !plan.has_drift() {
                if cli.json {
                    let output = serde_json::json!({
                        "status": "no_changes",
                        "dry_run": dry_run,
                        "plan": plan,
                    });
                    println!("{}", serde_json::to_string_pretty(&output).unwrap());
                } else {
                    println!(
                        "{} Infrastructure is up-to-date. Nothing to apply.",
                        "✔".green().bold()
                    );
                }
                return Ok(ExitCode::SUCCESS);
            }

            if !dry_run && !auto_approve {
                if cli.json {
                    return Err(IacError::Execution(
                        "Interactive confirmation required. Use '-y' or '--auto-approve' with '--json'.".to_string(),
                    ));
                }

                print!("\nDo you want to perform these actions? [y/N]: ");
                io::stdout()
                    .flush()
                    .map_err(|e| IacError::Execution(e.to_string()))?;

                let mut input = String::new();
                io::stdin()
                    .read_line(&mut input)
                    .map_err(|e| IacError::Execution(e.to_string()))?;

                let answer = input.trim().to_lowercase();
                if answer != "y" && answer != "yes" {
                    println!("{}", "Apply cancelled.".yellow());
                    return Ok(ExitCode::SUCCESS);
                }
            }

            let opts = ApplyOptions {
                dry_run,
                backup,
                json: cli.json,
            };

            let report = ExecutionEngine::apply(&plan, opts)?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&report).unwrap());
            }

            Ok(ExitCode::SUCCESS)
        }

        Commands::Audit { strict } => {
            let observed = Inspector::inspect(&manifest)?;
            let plan = DiffEngine::compute(&manifest, &observed);

            if cli.json {
                let output = serde_json::json!({
                    "compliant": !plan.has_drift(),
                    "drift_detected": plan.has_drift(),
                    "summary": plan.summary,
                    "changes": plan.changes,
                });
                println!("{}", serde_json::to_string_pretty(&output).unwrap());
            } else {
                DiffEngine::print_human(&plan, cli.verbose);
                if plan.has_drift() {
                    println!("{} Configuration drift detected!", "✖".red().bold());
                } else {
                    println!(
                        "{} System is compliant with manifest '{}'.",
                        "✔".green().bold(),
                        manifest.metadata.name
                    );
                }
            }

            if strict && plan.has_drift() {
                Ok(ExitCode::from(1))
            } else {
                Ok(ExitCode::SUCCESS)
            }
        }
    }
}
