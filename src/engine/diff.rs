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
#[cfg(test)]
mod tests {
    use super::*;
    use crate::inspector::{
        ObservedFile, ObservedPackage, ObservedService, ObservedState, ObservedSymlink,
    };
    use crate::manifest::{
        FileResource, Metadata, PackageResource, Resources, ServiceResource, SymlinkResource,
    };
    use std::path::PathBuf;

    fn empty_manifest(name: &str) -> Manifest {
        Manifest {
            version: "1.0".to_string(),
            metadata: Metadata {
                name: name.to_string(),
                description: None,
                target_os: None,
            },
            resources: Resources::default(),
        }
    }

    fn empty_observed() -> ObservedState {
        ObservedState {
            packages: vec![],
            files: vec![],
            symlinks: vec![],
            services: vec![],
        }
    }

    #[test]
    fn test_diff_packages_create_delete_and_noop() {
        let mut manifest = empty_manifest("pkg-test");
        manifest.resources.packages = vec![
            PackageResource::Simple("curl".to_string()),
            PackageResource::Detailed {
                name: "telnet".to_string(),
                state: ResourceState::Absent,
            },
            PackageResource::Simple("git".to_string()),
        ];

        let mut observed = empty_observed();
        observed.packages = vec![
            ObservedPackage {
                name: "curl".to_string(),
                installed: false,
                provider: "dpkg".to_string(),
            },
            ObservedPackage {
                name: "telnet".to_string(),
                installed: true,
                provider: "dpkg".to_string(),
            },
            ObservedPackage {
                name: "git".to_string(),
                installed: true,
                provider: "dpkg".to_string(),
            },
        ];

        let plan = DiffEngine::compute(&manifest, &observed);
        assert!(plan.has_drift());
        assert_eq!(plan.summary.to_create, 1);
        assert_eq!(plan.summary.to_delete, 1);
        assert_eq!(plan.summary.unchanged, 1);
        assert_eq!(plan.changes[0].action, ActionKind::Create);
        assert_eq!(plan.changes[1].action, ActionKind::Delete);
        assert_eq!(plan.changes[2].action, ActionKind::NoOp);
    }

    #[test]
    fn test_diff_files_content_mode_type_and_deletion() {
        let mut manifest = empty_manifest("file-test");
        manifest.resources.files = vec![
            // 1. Não existe -> Create
            FileResource {
                path: PathBuf::from("/etc/new.conf"),
                source: PathBuf::from("src/new.conf"),
                mode: "0644".to_string(),
                state: ResourceState::Present,
            },
            // 2. Hash igual, mas permissão diferente -> Update
            FileResource {
                path: PathBuf::from("/etc/perms.conf"),
                source: PathBuf::from("src/perms.conf"),
                mode: "0600".to_string(),
                state: ResourceState::Present,
            },
            // 3. Permissão igual, mas hash diferente -> Update
            FileResource {
                path: PathBuf::from("/etc/content.conf"),
                source: PathBuf::from("src/content.conf"),
                mode: "0644".to_string(),
                state: ResourceState::Present,
            },
            // 4. Existe mas state: absent -> Delete
            FileResource {
                path: PathBuf::from("/etc/obsolete.conf"),
                source: PathBuf::from("src/obsolete.conf"),
                mode: "0644".to_string(),
                state: ResourceState::Absent,
            },
        ];

        let mut observed = empty_observed();
        observed.files = vec![
            ObservedFile {
                path: PathBuf::from("/etc/new.conf"),
                exists: false,
                is_regular_file: false,
                sha256: None,
                mode: None,
                source_sha256: Some("abc".to_string()),
            },
            ObservedFile {
                path: PathBuf::from("/etc/perms.conf"),
                exists: true,
                is_regular_file: true,
                sha256: Some("same_hash".to_string()),
                mode: Some("0644".to_string()),
                source_sha256: Some("same_hash".to_string()),
            },
            ObservedFile {
                path: PathBuf::from("/etc/content.conf"),
                exists: true,
                is_regular_file: true,
                sha256: Some("old_hash".to_string()),
                mode: Some("0644".to_string()),
                source_sha256: Some("new_hash".to_string()),
            },
            ObservedFile {
                path: PathBuf::from("/etc/obsolete.conf"),
                exists: true,
                is_regular_file: true,
                sha256: Some("any".to_string()),
                mode: Some("0644".to_string()),
                source_sha256: None,
            },
        ];

        let plan = DiffEngine::compute(&manifest, &observed);
        assert_eq!(plan.summary.to_create, 1);
        assert_eq!(plan.summary.to_update, 2);
        assert_eq!(plan.summary.to_delete, 1);
        assert_eq!(plan.summary.unchanged, 0);
    }

    #[test]
    fn test_diff_symlinks_and_services() {
        let mut manifest = empty_manifest("link-svc-test");
        manifest.resources.symlinks = vec![
            SymlinkResource {
                path: PathBuf::from("/usr/local/bin/tool"),
                target: PathBuf::from("/opt/tool/v2"),
                state: ResourceState::Present,
            },
            SymlinkResource {
                path: PathBuf::from("/usr/local/bin/converged"),
                target: PathBuf::from("/opt/tool/v1"),
                state: ResourceState::Present,
            },
        ];
        manifest.resources.services = vec![
            ServiceResource {
                name: "nginx".to_string(),
                state: ServiceState::Active,
                enabled: Some(true),
            },
            ServiceResource {
                name: "ssh".to_string(),
                state: ServiceState::Active,
                enabled: Some(true),
            },
        ];

        let mut observed = empty_observed();
        observed.symlinks = vec![
            ObservedSymlink {
                path: PathBuf::from("/usr/local/bin/tool"),
                exists: true,
                is_symlink: true,
                current_target: Some(PathBuf::from("/opt/tool/v1")),
            },
            ObservedSymlink {
                path: PathBuf::from("/usr/local/bin/converged"),
                exists: true,
                is_symlink: true,
                current_target: Some(PathBuf::from("/opt/tool/v1")),
            },
        ];
        observed.services = vec![
            ObservedService {
                name: "nginx".to_string(),
                active: false,
                enabled: false,
                systemd_available: true,
            },
            ObservedService {
                name: "ssh".to_string(),
                active: true,
                enabled: true,
                systemd_available: true,
            },
        ];

        let plan = DiffEngine::compute(&manifest, &observed);
        assert!(plan.has_drift());
        assert_eq!(plan.summary.to_update, 2); // symlink /usr/local/bin/tool + service nginx
        assert_eq!(plan.summary.unchanged, 2); // symlink converged + service ssh
    }
}
