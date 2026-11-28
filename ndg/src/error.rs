use std::{fmt, io, num::ParseIntError, string::FromUtf8Error};

use thiserror::Error;
use toml::de::Error as TomlError;

/// Top-level error type for the ndg crate.
#[derive(Debug, Error)]
pub enum NdgError {
  #[error("Configuration error: {0}")]
  Config(String),

  #[error("Template error: {0}")]
  Template(String),

  #[error("I/O error: {0}")]
  Io(#[from] io::Error),

  #[error("Rendering error: {0}")]
  Render(String),

  #[error("External library error: {0}")]
  External(String),

  #[error("Serde error: {0}")]
  Serde(#[from] serde_json::Error),

  #[error("TOML error: {0}")]
  Toml(#[from] TomlError),

  #[error("Regex error: {0}")]
  Regex(#[from] regex::Error),

  #[error("Unknown error: {0}")]
  Unknown(String),
}

impl From<tera::Error> for NdgError {
  fn from(e: tera::Error) -> Self {
    Self::Template(e.to_string())
  }
}

impl From<FromUtf8Error> for NdgError {
  fn from(e: FromUtf8Error) -> Self {
    Self::External(e.to_string())
  }
}

impl From<ParseIntError> for NdgError {
  fn from(e: ParseIntError) -> Self {
    Self::Config(e.to_string())
  }
}

impl From<fmt::Error> for NdgError {
  fn from(e: fmt::Error) -> Self {
    Self::External(e.to_string())
  }
}
