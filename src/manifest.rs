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

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_temp_dir(prefix: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("mini_iac_{}_{}", prefix, nanos));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn base_manifest() -> Manifest {
        Manifest {
            version: "1.0".to_string(),
            metadata: Metadata {
                name: "test-env".to_string(),
                description: Some("Unit test manifest".to_string()),
                target_os: Some("debian".to_string()),
            },
            resources: Resources::default(),
        }
    }

    #[test]
    fn test_from_file_resolves_relative_source_paths() {
        let temp_dir = unique_temp_dir("from_file");
        let templates_dir = temp_dir.join("templates");
        fs::create_dir_all(&templates_dir).unwrap();

        let source_file = templates_dir.join("app.conf");
        fs::write(&source_file, "port=8080\n").unwrap();

        let manifest_path = temp_dir.join("manifest.yaml");
        let yaml = r#"
version: "1.0"
metadata:
  name: "relative-path-test"
resources:
  packages:
    - curl
    - name: nano
      state: absent
  files:
    - path: /etc/app.conf
      source: templates/app.conf
"#;
        fs::write(&manifest_path, yaml).unwrap();

        let manifest =
            Manifest::from_file(&manifest_path).expect("Manifest should parse and validate");
        assert_eq!(manifest.metadata.name, "relative-path-test");
        assert_eq!(manifest.total_resources(), 3);
        assert_eq!(manifest.resources.files[0].mode, "0644");
        assert_eq!(manifest.resources.files[0].source, source_file);

        let _ = fs::remove_dir_all(temp_dir);
    }

    #[test]
    fn test_invalid_version_and_empty_metadata_name() {
        let mut manifest = base_manifest();
        manifest.version = "2.0".to_string();
        manifest.metadata.name = "   ".to_string();

        let err = manifest.validate().unwrap_err().to_string();
        assert!(err.contains("Unsupported manifest version '2.0'"));
        assert!(err.contains("'metadata.name' cannot be empty"));
    }

    #[test]
    fn test_octal_mode_validation() {
        let temp_dir = unique_temp_dir("octal");
        let src = temp_dir.join("sample.conf");
        fs::write(&src, "data").unwrap();

        for invalid_mode in ["755", "0888", "06444", "rw-r--r--", ""] {
            let mut manifest = base_manifest();
            manifest.resources.files.push(FileResource {
                path: PathBuf::from("/etc/app.conf"),
                source: src.clone(),
                mode: invalid_mode.to_string(),
                state: ResourceState::Present,
            });

            let err = manifest.validate().unwrap_err().to_string();
            assert!(
                err.contains("Invalid POSIX file mode"),
                "Expected mode '{}' to fail validation",
                invalid_mode
            );
        }

        let _ = fs::remove_dir_all(temp_dir);
    }

    #[test]
    fn test_missing_source_fails_only_when_present() {
        let missing = PathBuf::from("/tmp/mini_iac_non_existent_template_99999.conf");

        // Deve falhar quando state == Present
        let mut present_manifest = base_manifest();
        present_manifest.resources.files.push(FileResource {
            path: PathBuf::from("/etc/app.conf"),
            source: missing.clone(),
            mode: "0644".to_string(),
            state: ResourceState::Present,
        });
        assert!(present_manifest.validate().is_err());

        // Deve passar quando state == Absent (não precisa de arquivo fonte para remover)
        let mut absent_manifest = base_manifest();
        absent_manifest.resources.files.push(FileResource {
            path: PathBuf::from("/etc/app.conf"),
            source: missing,
            mode: "0644".to_string(),
            state: ResourceState::Absent,
        });
        assert!(absent_manifest.validate().is_ok());
    }

    #[test]
    fn test_duplicate_resources_and_path_conflicts() {
        let temp_dir = unique_temp_dir("conflicts");
        let src = temp_dir.join("sample.conf");
        fs::write(&src, "data").unwrap();

        let mut manifest = base_manifest();
        manifest
            .resources
            .packages
            .push(PackageResource::Simple("git".to_string()));
        manifest.resources.packages.push(PackageResource::Detailed {
            name: "git".to_string(),
            state: ResourceState::Absent,
        });

        manifest.resources.files.push(FileResource {
            path: PathBuf::from("/etc/shared_path"),
            source: src,
            mode: "0644".to_string(),
            state: ResourceState::Present,
        });
        manifest.resources.symlinks.push(SymlinkResource {
            path: PathBuf::from("/etc/shared_path"),
            target: PathBuf::from("/opt/target"),
            state: ResourceState::Present,
        });

        manifest.resources.services.push(ServiceResource {
            name: "nginx".to_string(),
            state: ServiceState::Active,
            enabled: Some(true),
        });
        manifest.resources.services.push(ServiceResource {
            name: "nginx".to_string(),
            state: ServiceState::Inactive,
            enabled: Some(false),
        });

        let err = manifest.validate().unwrap_err().to_string();
        assert!(err.contains("Duplicate package declaration: 'git'"));
        assert!(err.contains("Path conflict on symlink '/etc/shared_path'"));
        assert!(err.contains("Duplicate service declaration: 'nginx'"));

        let _ = fs::remove_dir_all(temp_dir);
    }
}
