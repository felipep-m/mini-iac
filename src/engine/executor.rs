use crate::engine::{ActionKind, ExecutionPlan, ResourceChange, ResourceTarget};
use crate::error::IacError;
use colored::Colorize;
use serde::Serialize;
use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::Path;
use std::process::Command;

#[derive(Debug, Clone, Copy)]
pub struct ApplyOptions {
    pub dry_run: bool,
    pub backup: bool,
    pub json: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ApplyReport {
    pub manifest_name: String,
    pub dry_run: bool,
    pub applied_count: usize,
    pub skipped_count: usize,
    pub results: Vec<StepResult>,
}

#[derive(Debug, Clone, Serialize)]
pub struct StepResult {
    pub resource_id: String,
    pub action: ActionKind,
    pub status: String, // "applied", "dry_run", "unchanged", "skipped_no_systemd"
    pub detail: Option<String>,
}

pub struct ExecutionEngine;

impl ExecutionEngine {
    /// Executa o plano de reconciliação de forma idempotente
    pub fn apply(plan: &ExecutionPlan, opts: ApplyOptions) -> Result<ApplyReport, IacError> {
        let mut results = Vec::with_capacity(plan.changes.len());
        let mut applied_count = 0;
        let mut skipped_count = 0;

        for change in &plan.changes {
            if change.action == ActionKind::NoOp {
                skipped_count += 1;
                results.push(StepResult {
                    resource_id: change.resource_id.clone(),
                    action: change.action,
                    status: "unchanged".to_string(),
                    detail: None,
                });
                continue;
            }

            if opts.dry_run {
                if !opts.json {
                    println!(
                        "  {} {} {}",
                        "[DRY-RUN]".cyan().bold(),
                        change.resource_id.bold(),
                        "would be converged".dimmed()
                    );
                }
                applied_count += 1;
                results.push(StepResult {
                    resource_id: change.resource_id.clone(),
                    action: change.action,
                    status: "dry_run".to_string(),
                    detail: Some("Simulated execution (--dry-run)".to_string()),
                });
                continue;
            }

            let step = Self::apply_change(change, opts.backup)?;
            if step.status == "applied" {
                applied_count += 1;
                if !opts.json {
                    println!(
                        "  {} {} {}",
                        "✔".green().bold(),
                        change.resource_id.bold(),
                        step.detail.as_deref().unwrap_or("converged").dimmed()
                    );
                }
            } else {
                skipped_count += 1;
                if !opts.json {
                    println!(
                        "  {} {} {}",
                        "!".yellow().bold(),
                        change.resource_id.bold(),
                        step.detail.as_deref().unwrap_or("skipped").yellow()
                    );
                }
            }
            results.push(step);
        }

        Ok(ApplyReport {
            manifest_name: plan.manifest_name.clone(),
            dry_run: opts.dry_run,
            applied_count,
            skipped_count,
            results,
        })
    }

    fn apply_change(change: &ResourceChange, backup: bool) -> Result<StepResult, IacError> {
        match &change.target {
            ResourceTarget::Package { name } => Self::apply_package(change, name),
            ResourceTarget::File { path, source, mode } => {
                Self::apply_file(change, path, source, mode, backup)
            }
            ResourceTarget::Symlink { path, target } => Self::apply_symlink(change, path, target),
            ResourceTarget::Service {
                name,
                desired_active,
                desired_enabled,
            } => Self::apply_service(change, name, *desired_active, *desired_enabled),
        }
    }

    fn apply_package(change: &ResourceChange, name: &str) -> Result<StepResult, IacError> {
        let (bin, args): (&str, Vec<&str>) = if command_exists("apt-get") {
            match change.action {
                ActionKind::Create | ActionKind::Update => (
                    "apt-get",
                    vec!["install", "-y", "--no-install-recommends", name],
                ),
                ActionKind::Delete => ("apt-get", vec!["remove", "-y", name]),
                ActionKind::NoOp => unreachable!(),
            }
        } else if command_exists("pacman") {
            match change.action {
                ActionKind::Create | ActionKind::Update => {
                    ("pacman", vec!["-S", "--noconfirm", "--needed", name])
                }
                ActionKind::Delete => ("pacman", vec!["-R", "--noconfirm", name]),
                ActionKind::NoOp => unreachable!(),
            }
        } else {
            return Err(IacError::Execution(format!(
                "No supported package manager (apt-get/pacman) found to manage package '{}'",
                name
            )));
        };

        // Atualiza cache do apt se necessário antes da primeira instalação
        if bin == "apt-get" && matches!(change.action, ActionKind::Create | ActionKind::Update) {
            let _ = Command::new("apt-get")
                .args(["update", "-qq"])
                .env("DEBIAN_FRONTEND", "noninteractive")
                .status();
        }

        let output = Command::new(bin)
            .args(&args)
            .env("DEBIAN_FRONTEND", "noninteractive")
            .output()
            .map_err(|e| {
                IacError::Execution(format!("Failed to execute {} for '{}': {}", bin, name, e))
            })?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(IacError::Execution(format!(
                "Package operation failed for '{}': {}",
                name,
                stderr.trim()
            )));
        }

        Ok(StepResult {
            resource_id: change.resource_id.clone(),
            action: change.action,
            status: "applied".to_string(),
            detail: Some(format!("via {}", bin)),
        })
    }

    fn apply_file(
        change: &ResourceChange,
        path: &Path,
        source: &Path,
        mode: &str,
        backup: bool,
    ) -> Result<StepResult, IacError> {
        if change.action == ActionKind::Delete {
            if path.exists() {
                fs::remove_file(path).map_err(|e| {
                    IacError::Execution(format!("Failed to remove '{}': {}", path.display(), e))
                })?;
            }
            return Ok(StepResult {
                resource_id: change.resource_id.clone(),
                action: change.action,
                status: "applied".to_string(),
                detail: Some("removed".to_string()),
            });
        }

        // Garante que o diretório pai exista
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| {
                IacError::Execution(format!(
                    "Failed to create parent directories for '{}': {}",
                    path.display(),
                    e
                ))
            })?;
        }

        // Cria backup .bak se o destino já existir e backup=true
        let mut backed_up = false;
        if backup && path.exists() {
            let backup_path = format!("{}.bak", path.display());
            fs::copy(path, &backup_path).map_err(|e| {
                IacError::Execution(format!(
                    "Failed to create backup '{}' before overwriting '{}': {}",
                    backup_path,
                    path.display(),
                    e
                ))
            })?;
            backed_up = true;
        }

        // Se existir um diretório ou symlink no caminho, remove antes de copiar o arquivo regular
        if let Ok(meta) = fs::symlink_metadata(path) {
            if meta.file_type().is_symlink() {
                fs::remove_file(path).map_err(|e| {
                    IacError::Execution(format!(
                        "Failed to remove conflicting symlink '{}': {}",
                        path.display(),
                        e
                    ))
                })?;
            }
        }

        fs::copy(source, path).map_err(|e| {
            IacError::Execution(format!(
                "Failed to copy '{}' to '{}': {}",
                source.display(),
                path.display(),
                e
            ))
        })?;

        let parsed_mode = u32::from_str_radix(mode, 8)
            .map_err(|e| IacError::Execution(format!("Invalid octal mode '{}': {}", mode, e)))?;

        fs::set_permissions(path, fs::Permissions::from_mode(parsed_mode)).map_err(|e| {
            IacError::Execution(format!(
                "Failed to set permissions '{}' on '{}': {}",
                mode,
                path.display(),
                e
            ))
        })?;

        let detail = if backed_up {
            format!(
                "updated (mode {}, backup saved to {}.bak)",
                mode,
                path.display()
            )
        } else {
            format!("written (mode {})", mode)
        };

        Ok(StepResult {
            resource_id: change.resource_id.clone(),
            action: change.action,
            status: "applied".to_string(),
            detail: Some(detail),
        })
    }

    fn apply_symlink(
        change: &ResourceChange,
        path: &Path,
        target: &Path,
    ) -> Result<StepResult, IacError> {
        if let Ok(meta) = fs::symlink_metadata(path) {
            if meta.file_type().is_dir() && !meta.file_type().is_symlink() {
                return Err(IacError::Execution(format!(
                    "Refusing to replace existing directory '{}' with symlink",
                    path.display()
                )));
            }
            fs::remove_file(path).map_err(|e| {
                IacError::Execution(format!(
                    "Failed to remove existing entry at '{}': {}",
                    path.display(),
                    e
                ))
            })?;
        }

        if change.action == ActionKind::Delete {
            return Ok(StepResult {
                resource_id: change.resource_id.clone(),
                action: change.action,
                status: "applied".to_string(),
                detail: Some("removed".to_string()),
            });
        }

        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| {
                IacError::Execution(format!(
                    "Failed to create parent directories for symlink '{}': {}",
                    path.display(),
                    e
                ))
            })?;
        }

        symlink(target, path).map_err(|e| {
            IacError::Execution(format!(
                "Failed to create symlink '{}' -> '{}': {}",
                path.display(),
                target.display(),
                e
            ))
        })?;

        Ok(StepResult {
            resource_id: change.resource_id.clone(),
            action: change.action,
            status: "applied".to_string(),
            detail: Some(format!("linked -> {}", target.display())),
        })
    }

    fn apply_service(
        change: &ResourceChange,
        name: &str,
        desired_active: bool,
        desired_enabled: Option<bool>,
    ) -> Result<StepResult, IacError> {
        if !Path::new("/run/systemd/system").exists() {
            return Ok(StepResult {
                resource_id: change.resource_id.clone(),
                action: change.action,
                status: "skipped_no_systemd".to_string(),
                detail: Some("skipped (systemd not running as PID 1)".to_string()),
            });
        }

        let state_cmd = if desired_active { "start" } else { "stop" };
        run_systemctl(&[state_cmd, name])?;

        if let Some(enable) = desired_enabled {
            let enable_cmd = if enable { "enable" } else { "disable" };
            run_systemctl(&[enable_cmd, name])?;
        }

        Ok(StepResult {
            resource_id: change.resource_id.clone(),
            action: change.action,
            status: "applied".to_string(),
            detail: Some(format!("systemd {} completed", state_cmd)),
        })
    }
}

fn run_systemctl(args: &[&str]) -> Result<(), IacError> {
    let output = Command::new("systemctl")
        .args(args)
        .output()
        .map_err(|e| IacError::Execution(format!("Failed to invoke systemctl: {}", e)))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(IacError::Execution(format!(
            "systemctl {:?} failed: {}",
            args,
            stderr.trim()
        )));
    }
    Ok(())
}

fn command_exists(bin: &str) -> bool {
    std::env::var("PATH")
        .ok()
        .map(|paths| std::env::split_paths(&paths).any(|dir| dir.join(bin).is_file()))
        .unwrap_or(false)
}
