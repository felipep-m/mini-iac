use crate::error::IacError;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Manifest {
    pub version: String,
    pub metadata: Metadata,
    #[serde(default)]
    pub resources: Resources,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Metadata {
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub target_os: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Resources {
    #[serde(default)]
    pub packages: Vec<PackageResource>,
    #[serde(default)]
    pub files: Vec<FileResource>,
    #[serde(default)]
    pub symlinks: Vec<SymlinkResource>,
    #[serde(default)]
    pub services: Vec<ServiceResource>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(untagged)]
pub enum PackageResource {
    /// Short syntax: `- git`
    Simple(String),
    /// Detailed syntax: `- name: docker, state: present`
    Detailed {
        name: String,
        #[serde(default = "default_presence")]
        state: ResourceState,
    },
}

impl PackageResource {
    pub fn name(&self) -> &str {
        match self {
            PackageResource::Simple(name) => name,
            PackageResource::Detailed { name, .. } => name,
        }
    }

    pub fn desired_state(&self) -> ResourceState {
        match self {
            PackageResource::Simple(_) => ResourceState::Present,
            PackageResource::Detailed { state, .. } => *state,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ResourceState {
    Present,
    Absent,
}

fn default_presence() -> ResourceState {
    ResourceState::Present
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FileResource {
    /// Destination path on target system (e.g., "/etc/myapp/config.toml")
    pub path: PathBuf,
    /// Local source template path relative to manifest directory
    pub source: PathBuf,
    /// POSIX octal permissions (e.g., "0644")
    #[serde(default = "default_file_mode")]
    pub mode: String,
    #[serde(default = "default_presence")]
    pub state: ResourceState,
}

fn default_file_mode() -> String {
    "0644".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SymlinkResource {
    /// Link location on target system
    pub path: PathBuf,
    /// Target file/directory the symlink points to
    pub target: PathBuf,
    #[serde(default = "default_presence")]
    pub state: ResourceState,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ServiceResource {
    pub name: String,
    /// Desired runtime state ("active" or "inactive")
    pub state: ServiceState,
    /// Whether the service should start on boot
    #[serde(default)]
    pub enabled: Option<bool>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ServiceState {
    Active,
    Inactive,
}

impl Manifest {
    /// Load and parse a manifest from disk, then run semantic validation
    pub fn from_file(manifest_path: &Path) -> Result<Self, IacError> {
        let raw = fs::read_to_string(manifest_path).map_err(|source| IacError::ManifestRead {
            path: manifest_path.to_path_buf(),
            source,
        })?;

        let mut manifest: Manifest = serde_yaml::from_str(&raw)?;
        let base_dir = manifest_path.parent().unwrap_or_else(|| Path::new("."));

        manifest.resolve_paths(base_dir);
        manifest.validate()?;

        Ok(manifest)
    }

    /// Resolve relative source paths against the manifest's parent directory
    fn resolve_paths(&mut self, base_dir: &Path) {
        for file in &mut self.resources.files {
            if file.source.is_relative() {
                file.source = base_dir.join(&file.source);
            }
        }
    }

    /// Perform semantic checks beyond basic YAML deserialization
    pub fn validate(&self) -> Result<(), IacError> {
        let mut errors = Vec::new();

        if self.version != "1.0" {
            errors.push(format!(
                "- Unsupported manifest version '{}'. Expected '1.0'.",
                self.version
            ));
        }

        if self.metadata.name.trim().is_empty() {
            errors.push("- 'metadata.name' cannot be empty.".to_string());
        }

        // Validate packages (check duplicates)
        let mut seen_packages = HashSet::new();
        for pkg in &self.resources.packages {
            let name = pkg.name().trim();
            if name.is_empty() {
                errors.push("- Package name cannot be empty.".to_string());
            } else if !seen_packages.insert(name.to_string()) {
                errors.push(format!("- Duplicate package declaration: '{}'.", name));
            }
        }

        // Validate files (octal mode, duplicate paths, source existence)
        let mut seen_paths = HashSet::new();
        for file in &self.resources.files {
            if !seen_paths.insert(file.path.clone()) {
                errors.push(format!(
                    "- Duplicate file resource path: '{}'.",
                    file.path.display()
                ));
            }

            if !is_valid_octal_mode(&file.mode) {
                errors.push(format!(
                    "- Invalid POSIX file mode '{}' for '{}'. Expected 4-digit octal (e.g., '0644').",
                    file.mode,
                    file.path.display()
                ));
            }

            if file.state == ResourceState::Present && !file.source.exists() {
                errors.push(format!(
                    "- Source file '{}' for target '{}' does not exist.",
                    file.source.display(),
                    file.path.display()
                ));
            }
        }

        // Validate symlinks
        for link in &self.resources.symlinks {
            if !seen_paths.insert(link.path.clone()) {
                errors.push(format!(
                    "- Path conflict on symlink '{}': already declared as a file or symlink.",
                    link.path.display()
                ));
            }
        }

        // Validate services
        let mut seen_services = HashSet::new();
        for svc in &self.resources.services {
            if svc.name.trim().is_empty() {
                errors.push("- Service name cannot be empty.".to_string());
            } else if !seen_services.insert(svc.name.clone()) {
                errors.push(format!("- Duplicate service declaration: '{}'.", svc.name));
            }
        }

        if errors.is_empty() {
            Ok(())
        } else {
            Err(IacError::Validation(errors.join("\n")))
        }
    }

    pub fn total_resources(&self) -> usize {
        self.resources.packages.len()
            + self.resources.files.len()
            + self.resources.symlinks.len()
            + self.resources.services.len()
    }
}

fn is_valid_octal_mode(mode: &str) -> bool {
    mode.len() == 4 && mode.chars().all(|c| ('0'..='7').contains(&c))
}
