//! What the compiler says when it cannot compile.

use std::fmt;
use std::path::{Path, PathBuf};

/// Why a file did not compile, and where.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompileError {
    /// The file the position is in, when it is not the one being compiled: a style
    /// sheet, for instance.
    pub file: Option<PathBuf>,
    /// Line, counting from 1.
    pub line: usize,
    /// Column in characters, counting from 1.
    pub column: usize,
    /// What is wrong and, where possible, what to write instead.
    pub message: String,
}

impl CompileError {
    /// An error at byte `offset` of `source`.
    pub(crate) fn at(source: &str, offset: usize, message: impl Into<String>) -> Self {
        let mut end = offset.min(source.len());
        while !source.is_char_boundary(end) {
            end -= 1;
        }
        let before = &source[..end];
        let start_of_line = before.rfind('\n').map_or(0, |at| at + 1);
        Self {
            file: None,
            line: before.matches('\n').count() + 1,
            column: before[start_of_line..].chars().count() + 1,
            message: message.into(),
        }
    }
}

impl CompileError {
    /// An error with no position in any text, such as a file that cannot be read.
    pub(crate) fn unreadable(path: &Path, error: &std::io::Error) -> Self {
        Self {
            file: Some(path.to_path_buf()),
            line: 1,
            column: 1,
            message: format!("cannot read this file: {error}"),
        }
    }

    /// Says the position is in `file`.
    pub(crate) fn in_file(mut self, file: &Path) -> Self {
        self.file = Some(file.to_path_buf());
        self
    }

    /// `file:line:column: message`, with the file the error is in, or `compiled`
    /// if it is in the one being compiled.
    pub fn located(&self, compiled: &Path) -> String {
        let file = self.file.as_deref().unwrap_or(compiled);
        format!("{}:{self}", file.display())
    }
}

impl fmt::Display for CompileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}: {}", self.line, self.column, self.message)
    }
}

impl std::error::Error for CompileError {}
