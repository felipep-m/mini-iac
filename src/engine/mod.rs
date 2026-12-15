pub mod diff;
pub mod executor;

use serde::Serialize;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ActionKind {
    /// Recurso ausente que precisa ser criado/instalado (+)
    Create,
    /// Recurso existente com drift de conteúdo, permissão ou estado (~)
    Update,
    /// Recurso marcado como 'absent' que precisa ser removido (-)
    Delete,
    /// Recurso já está idêntico ao estado desejado (=)
    NoOp,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum ResourceTarget {
    Package {
        name: String,
    },
    File {
        path: PathBuf,
        source: PathBuf,
        mode: String,
    },
    Symlink {
        path: PathBuf,
        target: PathBuf,
    },
    Service {
        name: String,
        desired_active: bool,
        desired_enabled: Option<bool>,
    },
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ResourceChange {
    pub action: ActionKind,
    pub resource_id: String,
    pub reasons: Vec<String>,
    pub target: ResourceTarget,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ExecutionPlan {
    pub manifest_name: String,
    pub changes: Vec<ResourceChange>,
    pub summary: PlanSummary,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct PlanSummary {
    pub to_create: usize,
    pub to_update: usize,
    pub to_delete: usize,
    pub unchanged: usize,
}

impl ExecutionPlan {
    pub fn has_drift(&self) -> bool {
        self.summary.to_create > 0 || self.summary.to_update > 0 || self.summary.to_delete > 0
    }
}
