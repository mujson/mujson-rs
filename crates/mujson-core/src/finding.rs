//! What a [`Diagnostic`] and a [`Notice`] have in common: places in the file, and the text form.
use crate::message::Line;
use crate::{Diagnostic, DiagnosticOrigin, Notice, Severity};
use serde::Serialize;
use std::fmt;

/// What stands for the name of the file at a place in a document that an importer made.
pub const MADE: &str = "(the score made from it)";

/// Another place that a finding is about, such as the first use of a doubled name.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[non_exhaustive]
pub struct Related {
    /// RFC 6901 pointer into the MuJSON document, as that of the finding.
    pub pointer: String,
    /// What is there, in a few words, such as `first used here`.
    pub message: String,
    /// One-based line and column in the same input as that of the finding, when known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location: Option<(usize, usize)>,
}

impl Related {
    /// A place with a short text about it, and no location.
    pub fn new(pointer: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            pointer: pointer.into(),
            message: message.into(),
            location: None,
        }
    }
}

/// A finding as text of several lines, made by [`Diagnostic::display`] and [`Notice::display`].
struct Text<'a> {
    /// The input that the locations count the lines of.
    file: &'a str,
    /// Whether the pointers lead into a document that an importer made from that input.
    made: bool,
    severity: Severity,
    code: &'a str,
    kind: Option<&'a str>,
    message: &'a str,
    pointer: &'a str,
    location: Option<(usize, usize)>,
    related: &'a [Related],
}

impl Text<'_> {
    fn place(
        &self,
        out: &mut fmt::Formatter<'_>,
        pointer: &str,
        location: Option<(usize, usize)>,
    ) -> fmt::Result {
        let made = self.made && location.is_none() && !pointer.is_empty();
        let file = if made { MADE } else { self.file };
        write!(out, "--> {}", Line(file))?;
        if let Some((line, column)) = location {
            write!(out, ":{line}:{column}")?;
        }
        if !pointer.is_empty() {
            write!(out, " {}", Line(pointer))?;
        }
        Ok(())
    }
}

impl fmt::Display for Text<'_> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { code, message, .. } = self;
        write!(out, "{}[{code}", self.severity)?;
        if let Some(kind) = self.kind {
            write!(out, " {kind}")?;
        }
        write!(out, "]: {}\n  ", Line(message))?;
        self.place(out, self.pointer, self.location)?;
        for related in self.related {
            write!(out, "\n    {}\n    ", Line(&related.message))?;
            self.place(out, &related.pointer, related.location)?;
        }
        Ok(())
    }
}

impl fmt::Display for Severity {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(match self {
            Self::Error => "error",
            Self::Warning => "warning",
            Self::Info => "info",
        })
    }
}

impl Diagnostic {
    /// The finding as text for people: severity, code and message, then the place in `file`, then
    /// the related places, indented. It has several lines and no line break at the end. Characters
    /// of the file or of its name that cannot be seen, such as a line break, are written as escapes.
    ///
    /// `file` is the input that [`Diagnostic::origin`] names. A place that is known only in the
    /// document that an importer made from it has `(the score made from it)` instead.
    ///
    /// ```text
    /// error[DUPLICATE_ID]: The name "m1" is already used by measure 1.
    ///   --> score.mujson:8:14 /music/measures/1/id
    ///     first used here
    ///     --> score.mujson:7:14 /music/measures/0/id
    /// ```
    pub fn display<'a>(&'a self, file: &'a str) -> impl fmt::Display + 'a {
        Text {
            file,
            made: !matches!(
                self.origin,
                DiagnosticOrigin::Mujson | DiagnosticOrigin::File
            ),
            severity: self.severity,
            code: self.code,
            kind: None,
            message: &self.message,
            pointer: &self.pointer,
            location: self.location,
            related: &self.related,
        }
    }
}

impl Notice {
    /// The finding as text for people, in the form of [`Diagnostic::display`], with the kind after
    /// the code. Use [`locate`] before, to have lines and columns.
    ///
    /// [`locate`]: crate::locate
    pub fn display<'a>(&'a self, file: &'a str) -> impl fmt::Display + 'a {
        Text {
            file,
            made: false,
            severity: self.severity,
            code: self.code,
            kind: Some(self.kind),
            message: &self.message,
            pointer: &self.pointer,
            location: self.location,
            related: &self.related,
        }
    }
}
