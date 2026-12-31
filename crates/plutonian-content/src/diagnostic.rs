use std::fmt;

/// How serious a catalog finding is.
///
/// Errors stop loading at the first failure; warnings are reported through
/// the diagnostic callback in [`load_catalogs_with_report`](crate::load_catalogs_with_report) and loading
/// continues, so a warning alone never rejects a catalog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiagnosticSeverity {
    Warning,
    Error,
}

/// One catalog validation finding, shared by boot validation, offline tools
/// and the `plutonian-validate` CLI so all of them format findings alike.
///
/// `path` is relative to the data root where the loading boundary knows it.
/// Owning-record and field context (for example
/// `entry sella field equipment[0].item`) is carried in `message` by the
/// validating catalog. Warnings render with a `warning: ` prefix so they
/// stay visible while loading continues; errors keep the established
/// `{path}: {message}` form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogDiagnostic {
    severity: DiagnosticSeverity,
    path: Option<String>,
    message: String,
}

impl CatalogDiagnostic {
    pub fn error(message: impl Into<String>) -> Self {
        Self {
            severity: DiagnosticSeverity::Error,
            path: None,
            message: message.into(),
        }
    }

    pub fn warning(message: impl Into<String>) -> Self {
        Self {
            severity: DiagnosticSeverity::Warning,
            path: None,
            message: message.into(),
        }
    }

    pub fn severity(&self) -> DiagnosticSeverity {
        self.severity
    }

    /// Attach the data-root-relative catalog path this finding belongs to.
    pub fn with_path(mut self, path: impl Into<String>) -> Self {
        self.path = Some(path.into());
        self
    }
}

impl fmt::Display for CatalogDiagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.severity == DiagnosticSeverity::Warning {
            write!(f, "warning: ")?;
        }
        if let Some(path) = &self.path {
            write!(f, "{path}: ")?;
        }
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for CatalogDiagnostic {}
