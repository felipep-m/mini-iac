use crate::engine::{ActionKind, ExecutionPlan, PlanSummary, ResourceChange, ResourceTarget};
use crate::inspector::ObservedState;
use crate::manifest::{Manifest, ResourceState, ServiceState};
use colored::Colorize;

pub struct DiffEngine;

impl DiffEngine {
    /// Compara Desired State (Manifest) vs Current State (ObservedState)
    pub fn compute(manifest: &Manifest, observed: &ObservedState) -> ExecutionPlan {
        let mut changes = Vec::new();
        let mut summary = PlanSummary::default();

        // 1. Reconciliar Pacotes
        for (desired, actual) in manifest
            .resources
            .packages
            .iter()
            .zip(observed.packages.iter())
        {
            let name = desired.name().to_string();
            let resource_id = format!("package.{}", name);

            let (action, reasons) = match (desired.desired_state(), actual.installed) {
                (ResourceState::Present, false) => (
                    ActionKind::Create,
                    vec![format!(
                        "package not installed (provider: {})",
                        actual.provider
                    )],
                ),
                (ResourceState::Absent, true) => (
                    ActionKind::Delete,
                    vec![format!(
                        "package installed but desired state is 'absent' (provider: {})",
                        actual.provider
                    )],
                ),
                _ => (ActionKind::NoOp, vec![]),
            };

            Self::record_summary(&mut summary, action);
            changes.push(ResourceChange {
                action,
                resource_id,
                reasons,
                target: ResourceTarget::Package { name },
            });
        }

        // 2. Reconciliar Arquivos (Existência, tipo, SHA-256 e modo octal)
        for (desired, actual) in manifest.resources.files.iter().zip(observed.files.iter()) {
            let resource_id = format!("file.{}", desired.path.display());

            let (action, reasons) = match desired.state {
                ResourceState::Absent => {
                    if actual.exists {
                        (
                            ActionKind::Delete,
                            vec!["file exists but desired state is 'absent'".to_string()],
                        )
                    } else {
                        (ActionKind::NoOp, vec![])
                    }
                }
                ResourceState::Present => {
                    if !actual.exists {
                        (
                            ActionKind::Create,
                            vec![format!(
                                "file missing (will copy from '{}', mode {})",
                                desired.source.display(),
                                desired.mode
                            )],
                        )
                    } else if !actual.is_regular_file {
                        (
                            ActionKind::Update,
                            vec![
                                "path exists but is not a regular file (directory or symlink)"
                                    .to_string(),
                            ],
                        )
                    } else {
                        let mut drift_reasons = Vec::new();

                        if actual.sha256 != actual.source_sha256 {
                            let cur = actual.sha256.as_deref().map(|s| &s[..8]).unwrap_or("none");
                            let exp = actual
                                .source_sha256
                                .as_deref()
                                .map(|s| &s[..8])
                                .unwrap_or("none");
                            drift_reasons
                                .push(format!("content SHA-256 drift ({} -> {})", cur, exp));
                        }

                        if actual.mode.as_deref() != Some(desired.mode.as_str()) {
                            let cur_mode = actual.mode.as_deref().unwrap_or("unknown");
                            drift_reasons.push(format!(
                                "permissions drift ({} -> {})",
                                cur_mode, desired.mode
                            ));
                        }

                        if drift_reasons.is_empty() {
                            (ActionKind::NoOp, vec![])
                        } else {
                            (ActionKind::Update, drift_reasons)
                        }
                    }
                }
            };

            Self::record_summary(&mut summary, action);
            changes.push(ResourceChange {
                action,
                resource_id,
                reasons,
                target: ResourceTarget::File {
                    path: desired.path.clone(),
                    source: desired.source.clone(),
                    mode: desired.mode.clone(),
                },
            });
        }

        // 3. Reconciliar Symlinks
        for (desired, actual) in manifest
            .resources
            .symlinks
            .iter()
            .zip(observed.symlinks.iter())
        {
            let resource_id = format!("symlink.{}", desired.path.display());

            let (action, reasons) = match desired.state {
                ResourceState::Absent => {
                    if actual.exists {
                        (
                            ActionKind::Delete,
                            vec!["symlink exists but desired state is 'absent'".to_string()],
                        )
                    } else {
                        (ActionKind::NoOp, vec![])
                    }
                }
                ResourceState::Present => {
                    if !actual.exists {
                        (
                            ActionKind::Create,
                            vec![format!(
                                "symlink missing (will point to '{}')",
                                desired.target.display()
                            )],
                        )
                    } else if !actual.is_symlink {
                        (
                            ActionKind::Update,
                            vec!["path exists but is not a symlink".to_string()],
                        )
                    } else if actual.current_target.as_ref() != Some(&desired.target) {
                        let cur = actual
                            .current_target
                            .as_ref()
                            .map(|p| p.display().to_string())
                            .unwrap_or_else(|| "unknown".to_string());
                        (
                            ActionKind::Update,
                            vec![format!(
                                "symlink target drift ('{}' -> '{}')",
                                cur,
                                desired.target.display()
                            )],
                        )
                    } else {
                        (ActionKind::NoOp, vec![])
                    }
                }
            };

            Self::record_summary(&mut summary, action);
            changes.push(ResourceChange {
                action,
                resource_id,
                reasons,
                target: ResourceTarget::Symlink {
                    path: desired.path.clone(),
                    target: desired.target.clone(),
                },
            });
        }

        // 4. Reconciliar Serviços (systemd)
        for (desired, actual) in manifest
            .resources
            .services
            .iter()
            .zip(observed.services.iter())
        {
            let resource_id = format!("service.{}", desired.name);
            let desired_active = desired.state == ServiceState::Active;
            let mut drift_reasons = Vec::new();

            if !actual.systemd_available {
                drift_reasons.push(
                    "systemd not running as PID 1 (service state cannot be converged in this environment)"
                        .to_string(),
                );
            } else {
                if actual.active != desired_active {
                    drift_reasons.push(format!(
                        "runtime state drift (active={} -> active={})",
                        actual.active, desired_active
                    ));
                }
                if let Some(want_enabled) = desired.enabled {
                    if actual.enabled != want_enabled {
                        drift_reasons.push(format!(
                            "boot enablement drift (enabled={} -> enabled={})",
                            actual.enabled, want_enabled
                        ));
                    }
                }
            }

            let action = if drift_reasons.is_empty() {
                ActionKind::NoOp
            } else {
                ActionKind::Update
            };

            Self::record_summary(&mut summary, action);
            changes.push(ResourceChange {
                action,
                resource_id,
                reasons: drift_reasons,
                target: ResourceTarget::Service {
                    name: desired.name.clone(),
                    desired_active,
                    desired_enabled: desired.enabled,
                },
            });
        }

        ExecutionPlan {
            manifest_name: manifest.metadata.name.clone(),
            changes,
            summary,
        }
    }

    fn record_summary(summary: &mut PlanSummary, action: ActionKind) {
        match action {
            ActionKind::Create => summary.to_create += 1,
            ActionKind::Update => summary.to_update += 1,
            ActionKind::Delete => summary.to_delete += 1,
            ActionKind::NoOp => summary.unchanged += 1,
        }
    }

    /// Renderiza o plano no terminal com cores estilo Terraform
    pub fn print_human(plan: &ExecutionPlan, show_unchanged: bool) {
        for change in &plan.changes {
            match change.action {
                ActionKind::Create => {
                    println!("  {} {}", "+".green().bold(), change.resource_id.green());
                    for reason in &change.reasons {
                        println!("      {} {}", "↳".dimmed(), reason.dimmed());
                    }
                }
                ActionKind::Update => {
                    println!("  {} {}", "~".yellow().bold(), change.resource_id.yellow());
                    for reason in &change.reasons {
                        println!("      {} {}", "↳".dimmed(), reason.dimmed());
                    }
                }
                ActionKind::Delete => {
                    println!("  {} {}", "-".red().bold(), change.resource_id.red());
                    for reason in &change.reasons {
                        println!("      {} {}", "↳".dimmed(), reason.dimmed());
                    }
                }
                ActionKind::NoOp => {
                    if show_unchanged {
                        println!(
                            "  {} {} {}",
                            "=".dimmed(),
                            change.resource_id.dimmed(),
                            "(in sync)".dimmed()
                        );
                    }
                }
            }
        }

        println!(
            "\n{} {} to create, {} to update, {} to delete, {} unchanged.",
            "Plan:".bold(),
            plan.summary.to_create.to_string().green().bold(),
            plan.summary.to_update.to_string().yellow().bold(),
            plan.summary.to_delete.to_string().red().bold(),
            plan.summary.unchanged.to_string().dimmed()
        );
    }
}
