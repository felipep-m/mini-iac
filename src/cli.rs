use clap::{Parser, Subcommand};
use std::path::PathBuf;

#[derive(Parser, Debug)]
#[command(
    name = "mini-iac",
    version,
    about = "Declarative Environment Provisioning and Configuration Drift Auditor",
    long_about = "A lightweight Infrastructure-as-Code CLI for Linux systems. Inspects system state, computes execution plans, detects configuration drift, and applies idempotent changes."
)]
pub struct Cli {
    /// Path to the declarative YAML manifest
    #[arg(
        short = 'f',
        long = "file",
        global = true,
        default_value = "manifest.yaml",
        value_name = "PATH"
    )]
    pub file: PathBuf,

    /// Output results in machine-readable JSON format (useful for CI/CD pipelines)
    #[arg(long, global = true, default_value_t = false)]
    pub json: bool,

    /// Enable verbose debug output
    #[arg(short, long, global = true, default_value_t = false)]
    pub verbose: bool,

    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Subcommand, Debug)]
pub enum Commands {
    /// Validate manifest syntax, schema types, and referenced source files
    Validate,

    /// Compare desired state against current system state and display the execution plan
    Plan,

    /// Apply changes required to converge the system to the desired state
    Apply {
        /// Simulate execution without making any changes to the filesystem or system
        #[arg(long, default_value_t = false)]
        dry_run: bool,

        /// Skip interactive confirmation prompt before applying changes
        #[arg(short = 'y', long = "auto-approve", default_value_t = false)]
        auto_approve: bool,

        /// Create a .bak backup before overwriting existing files
        #[arg(long, default_value_t = true)]
        backup: bool,
    },

    /// Audit the system for configuration drift (exits with code 0 if compliant, 1 if drifted)
    Audit {
        /// Fail audit if any managed resource has drifted from desired state
        #[arg(long, default_value_t = true)]
        strict: bool,
    },
}
