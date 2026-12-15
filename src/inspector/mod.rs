pub mod files;
pub mod packages;
pub mod services;
pub mod symlinks;

use crate::error::IacError;
use crate::manifest::Manifest;
use serde::Serialize;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ObservedState {
    pub packages: Vec<ObservedPackage>,
    pub files: Vec<ObservedFile>,
    pub symlinks: Vec<ObservedSymlink>,
    pub services: Vec<ObservedService>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ObservedPackage {
    pub name: String,
    pub installed: bool,
    pub provider: String,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ObservedFile {
    pub path: PathBuf,
    pub exists: bool,
    pub is_regular_file: bool,
    pub sha256: Option<String>,
    pub mode: Option<String>,
    pub source_sha256: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ObservedSymlink {
    pub path: PathBuf,
    pub exists: bool,
    pub is_symlink: bool,
    pub current_target: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ObservedService {
    pub name: String,
    pub active: bool,
    pub enabled: bool,
    pub systemd_available: bool,
}

pub struct Inspector;

impl Inspector {
    pub fn inspect(manifest: &Manifest) -> Result<ObservedState, IacError> {
        let packages = packages::inspect_packages(&manifest.resources.packages)?;
        let files = files::inspect_files(&manifest.resources.files)?;
        let symlinks = symlinks::inspect_symlinks(&manifest.resources.symlinks)?;
        let services = services::inspect_services(&manifest.resources.services)?;

        Ok(ObservedState {
            packages,
            files,
            symlinks,
            services,
        })
    }
}
