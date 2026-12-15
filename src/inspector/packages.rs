use crate::error::IacError;
use crate::inspector::ObservedPackage;
use crate::manifest::PackageResource;
use std::env;
use std::path::Path;
use std::process::Command;

#[derive(Debug, Clone, Copy)]
enum PackageManager {
    Dpkg,
    Pacman,
    PathFallback,
}

impl PackageManager {
    fn detect() -> Self {
        if command_exists("dpkg-query") {
            PackageManager::Dpkg
        } else if command_exists("pacman") {
            PackageManager::Pacman
        } else {
            PackageManager::PathFallback
        }
    }

    fn as_str(&self) -> &'static str {
        match self {
            PackageManager::Dpkg => "dpkg",
            PackageManager::Pacman => "pacman",
            PackageManager::PathFallback => "path",
        }
    }
}

pub fn inspect_packages(packages: &[PackageResource]) -> Result<Vec<ObservedPackage>, IacError> {
    let pm = PackageManager::detect();
    let mut results = Vec::with_capacity(packages.len());

    for pkg in packages {
        let name = pkg.name().to_string();
        let installed = match pm {
            PackageManager::Dpkg => is_installed_dpkg(&name),
            PackageManager::Pacman => is_installed_pacman(&name),
            PackageManager::PathFallback => command_exists(&name),
        };

        results.push(ObservedPackage {
            name,
            installed,
            provider: pm.as_str().to_string(),
        });
    }

    Ok(results)
}

fn is_installed_dpkg(name: &str) -> bool {
    Command::new("dpkg-query")
        .args(["-W", "-f=${Status}", name])
        .output()
        .map(|out| {
            out.status.success()
                && String::from_utf8_lossy(&out.stdout).contains("install ok installed")
        })
        .unwrap_or(false)
}

fn is_installed_pacman(name: &str) -> bool {
    Command::new("pacman")
        .args(["-Qi", name])
        .output()
        .map(|out| out.status.success())
        .unwrap_or(false)
}

fn command_exists(bin: &str) -> bool {
    if let Ok(path_var) = env::var("PATH") {
        for dir in env::split_paths(&path_var) {
            let candidate = Path::new(&dir).join(bin);
            if candidate.is_file() {
                return true;
            }
        }
    }
    false
}
