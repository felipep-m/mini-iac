use crate::error::IacError;
use crate::inspector::ObservedService;
use crate::manifest::ServiceResource;
use std::path::Path;
use std::process::Command;

pub fn inspect_services(services: &[ServiceResource]) -> Result<Vec<ObservedService>, IacError> {
    let systemd_available = Path::new("/run/systemd/system").exists();
    let mut results = Vec::with_capacity(services.len());

    for svc in services {
        if !systemd_available {
            results.push(ObservedService {
                name: svc.name.clone(),
                active: false,
                enabled: false,
                systemd_available: false,
            });
            continue;
        }

        let active = Command::new("systemctl")
            .args(["is-active", "--quiet", &svc.name])
            .status()
            .map(|s| s.success())
            .unwrap_or(false);

        let enabled = Command::new("systemctl")
            .args(["is-enabled", "--quiet", &svc.name])
            .status()
            .map(|s| s.success())
            .unwrap_or(false);

        results.push(ObservedService {
            name: svc.name.clone(),
            active,
            enabled,
            systemd_available: true,
        });
    }

    Ok(results)
}
