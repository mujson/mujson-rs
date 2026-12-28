//! Qualify external MusicXML identifiers; never resolve a DTD or its entities.
use crate::codes::*;
use crate::xml::failure;
use crate::ImportError;
use xmlparser::{ExternalId, Token, Tokenizer};

const MAX_PROLOG_BYTES: usize = 64 * 1024;
const MAX_PROLOG_TOKENS: usize = 1024;

#[derive(Clone, Copy)]
pub(crate) struct Declaration<'a> {
    pub(crate) version: Option<&'a str>,
    root: &'a str,
}
fn unsupported(message: &str) -> ImportError {
    failure(UNSUPPORTED_XML_DTD, None, message)
}

/// Tokenize only the prolog. A subset is refused at its opening token,
/// before either tokenizer or tree parser can interpret any declarations.
pub(crate) fn qualify(text: &str, music: bool) -> Result<Option<Declaration<'_>>, ImportError> {
    let mut declaration = None;
    for (i, token) in Tokenizer::from(text).enumerate() {
        let token = token.map_err(|e| {
            failure(
                INVALID_XML,
                Some((e.pos().row as usize, e.pos().col as usize)),
                e.to_string(),
            )
        })?;
        match token {
            Token::Declaration {
                encoding: Some(name),
                ..
            } if !name.as_str().eq_ignore_ascii_case("utf-8") => {
                return Err(failure(
                    UNSUPPORTED_XML_ENCODING,
                    None,
                    "This file declares an encoding other than UTF-8. Save it in UTF-8",
                ));
            }
            Token::DtdStart { .. } | Token::EntityDeclaration { .. } | Token::DtdEnd { .. } => {
                return Err(unsupported(
                    "This file defines XML entities or includes an internal DTD. Save it without \
                     these declarations",
                ));
            }
            Token::EmptyDtd {
                name, external_id, ..
            } => {
                if !music || !matches!(name.as_str(), "score-partwise" | "score-timewise") {
                    return Err(unsupported(
                        "Only a MusicXML Partwise or Timewise external declaration is supported",
                    ));
                }
                let system = if name.as_str() == "score-partwise" {
                    "http://www.musicxml.org/dtds/partwise.dtd"
                } else {
                    "http://www.musicxml.org/dtds/timewise.dtd"
                };
                let known_system = |uri: &str| {
                    uri == system
                        || uri == system.replacen("http:", "https:", 1)
                        || ["1.0", "1.1", "2.0", "3.0", "3.1", "4.0"]
                            .iter()
                            .any(|version| {
                                let base = if name.as_str() == "score-partwise" {
                                    "partwise"
                                } else {
                                    "timewise"
                                };
                                uri == format!("http://www.musicxml.org/dtds/{version}/{base}.dtd")
                                    || uri
                                        == format!(
                                            "https://www.musicxml.org/dtds/{version}/{base}.dtd"
                                        )
                            })
                };
                let version = match external_id {
                    Some(ExternalId::System(uri)) if known_system(uri.as_str()) => None,
                    Some(ExternalId::Public(public, uri)) if known_system(uri.as_str()) => {
                        let kind = if name.as_str() == "score-partwise" {
                            "Partwise"
                        } else {
                            "Timewise"
                        };
                        Some(
                            ["1.0", "1.1", "2.0", "3.0", "3.1", "4.0"]
                                .into_iter()
                                .find(|version| {
                                    public.as_str()
                                        == format!(
                                            "-//Recordare//DTD MusicXML {version} {kind}//EN"
                                        )
                                })
                                .ok_or_else(|| {
                                    unsupported("The file gives an unknown MusicXML version in the document \
                                     type. Check the version on the DOCTYPE line")
                                })?,
                        )
                    }
                    _ => {
                        return Err(unsupported(
                            "The document type at the start of the file is missing its \
                             MusicXML reference or has an unknown one. Correct or delete the \
                             DOCTYPE line",
                        ))
                    }
                };
                declaration = Some(Declaration {
                    version,
                    root: name.as_str(),
                });
            }
            Token::ElementStart { prefix, local, .. } => {
                if declaration.is_some_and(|d| !prefix.is_empty() || local.as_str() != d.root) {
                    return Err(unsupported(
                        "The document type names a different kind of score from the first element \
                         in the file. Check the DOCTYPE line",
                    ));
                }
                if declaration.is_some()
                    && (token.span().end() > MAX_PROLOG_BYTES || i >= MAX_PROLOG_TOKENS)
                {
                    return Err(failure(
                        XML_RESOURCE_LIMIT,
                        None,
                        "There is too much text before the first element of this file",
                    ));
                }
                return Ok(declaration);
            }
            _ => {}
        }
        if declaration.is_some()
            && (token.span().end() > MAX_PROLOG_BYTES || i >= MAX_PROLOG_TOKENS)
        {
            return Err(failure(
                XML_RESOURCE_LIMIT,
                None,
                "There is too much text before the first element of this file",
            ));
        }
    }
    Ok(declaration)
}
