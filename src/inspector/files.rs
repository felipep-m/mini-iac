use crate::error::IacError;
use crate::inspector::ObservedFile;
use crate::manifest::FileResource;
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{BufReader, Read};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

pub fn inspect_files(files: &[FileResource]) -> Result<Vec<ObservedFile>, IacError> {
    let mut results = Vec::with_capacity(files.len());

    for file in files {
        let source_sha256 = if file.source.is_file() {
            Some(compute_sha256(&file.source)?)
        } else {
            None
        };

        match fs::symlink_metadata(&file.path) {
            Ok(meta) => {
                let is_regular_file = meta.file_type().is_file();
                let raw_mode = meta.permissions().mode() & 0o7777;
                let mode = Some(format!("{:04o}", raw_mode));

                let sha256 = if is_regular_file {
                    Some(compute_sha256(&file.path)?)
                } else {
                    None
                };

                results.push(ObservedFile {
                    path: file.path.clone(),
                    exists: true,
                    is_regular_file,
                    sha256,
                    mode,
                    source_sha256,
                });
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                results.push(ObservedFile {
                    path: file.path.clone(),
                    exists: false,
                    is_regular_file: false,
                    sha256: None,
                    mode: None,
                    source_sha256,
                });
            }
            Err(err) => {
                return Err(IacError::Inspection(format!(
                    "Failed to inspect file '{}': {}",
                    file.path.display(),
                    err
                )));
            }
        }
    }

    Ok(results)
}

pub fn compute_sha256(path: &Path) -> Result<String, IacError> {
    let file = File::open(path).map_err(|e| {
        IacError::Inspection(format!(
            "Failed to open '{}' for SHA-256 hashing: {}",
            path.display(),
            e
        ))
    })?;

    let mut reader = BufReader::new(file);
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 8192];

    loop {
        let bytes_read = reader.read(&mut buffer).map_err(|e| {
            IacError::Inspection(format!(
                "Failed reading '{}' during SHA-256 hashing: {}",
                path.display(),
                e
            ))
        })?;
        if bytes_read == 0 {
            break;
        }
        hasher.update(&buffer[..bytes_read]);
    }

    Ok(hex::encode(hasher.finalize()))
}
