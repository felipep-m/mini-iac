use std::path::PathBuf;
use thiserror::Error;

#[derive(Error, Debug)]
pub enum IacError {
    #[error("Failed to read manifest file at '{path}': {source}")]
    ManifestRead {
        path: PathBuf,
        source: std::io::Error,
    },

    #[error("Invalid YAML syntax in manifest: {0}")]
    ManifestParse(#[from] serde_yaml::Error),

    #[error("Semantic validation failed:\n{0}")]
    Validation(String),

    #[error("System inspection error: {0}")]
    Inspection(String),

    #[error("Execution error: {0}")]
    Execution(String),
}
