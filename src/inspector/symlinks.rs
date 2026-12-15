use crate::error::IacError;
use crate::inspector::ObservedSymlink;
use crate::manifest::SymlinkResource;
use std::fs;

pub fn inspect_symlinks(symlinks: &[SymlinkResource]) -> Result<Vec<ObservedSymlink>, IacError> {
    let mut results = Vec::with_capacity(symlinks.len());

    for link in symlinks {
        match fs::symlink_metadata(&link.path) {
            Ok(meta) => {
                let is_symlink = meta.file_type().is_symlink();
                let current_target = if is_symlink {
                    fs::read_link(&link.path).ok()
                } else {
                    None
                };

                results.push(ObservedSymlink {
                    path: link.path.clone(),
                    exists: true,
                    is_symlink,
                    current_target,
                });
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                results.push(ObservedSymlink {
                    path: link.path.clone(),
                    exists: false,
                    is_symlink: false,
                    current_target: None,
                });
            }
            Err(err) => {
                return Err(IacError::Inspection(format!(
                    "Failed to inspect symlink '{}': {}",
                    link.path.display(),
                    err
                )));
            }
        }
    }

    Ok(results)
}
