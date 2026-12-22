//! Compiles `.proto` source with `protox` and converts compiler errors into editor diagnostics.

use std::path::{Path, PathBuf};

use miette::Diagnostic as _;
use prost_types::FileDescriptorSet;
use protox::Compiler;
use protox::file::{
    ChainFileResolver, File, FileResolver, GoogleFileResolver, IncludeFileResolver,
};

use super::model::ProtoModel;

#[allow(dead_code)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Severity {
    Error,
    Warning,
    Info,
}

/// A one-based range in the document, in editor `Position` conventions (zero-based).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SourceRange {
    pub start_line: usize,
    pub start_column: usize,
    pub end_line: usize,
    pub end_column: usize,
}

impl SourceRange {
    pub fn point(line: usize, column: usize) -> Self {
        Self {
            start_line: line,
            start_column: column,
            end_line: line,
            end_column: column + 1,
        }
    }

    fn from_offsets(source: &str, offset: usize, length: usize) -> Self {
        let offset = offset.min(source.len());
        let (start_line, start_column) = line_column(source, offset);
        let end = (offset + length.max(1)).min(source.len());
        let (end_line, end_column) = line_column(source, end);
        Self {
            start_line,
            start_column,
            end_line,
            end_column: if end_line == start_line && end_column <= start_column {
                start_column + 1
            } else {
                end_column
            },
        }
    }
}

fn line_column(source: &str, offset: usize) -> (usize, usize) {
    let mut line = 0;
    let mut column = 0;
    for (index, ch) in source.char_indices() {
        if index >= offset {
            break;
        }
        if ch == '\n' {
            line += 1;
            column = 0;
        } else {
            column += 1;
        }
    }
    (line, column)
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Diagnostic {
    pub severity: Severity,
    pub message: String,
    pub range: SourceRange,
}

/// Result of compiling one `.proto` document.
#[allow(dead_code)]
pub struct Analysis {
    /// The browsable model, when compilation succeeded.
    pub model: Option<ProtoModel>,
    pub diagnostics: Vec<Diagnostic>,
    /// Full descriptor set (document + imports) for reflection-style resolution.
    pub descriptor_set: Option<FileDescriptorSet>,
    /// Virtual name the document was compiled under.
    pub file_name: String,
}

/// Serves the in-memory document to the protox compiler while imports fall through to disk.
struct MemoryResolver {
    name: String,
    source: String,
    path: Option<PathBuf>,
}

impl FileResolver for MemoryResolver {
    fn resolve_path(&self, path: &Path) -> Option<String> {
        if self.path.as_deref().is_some_and(|own| own == path) || path == Path::new(&self.name) {
            Some(self.name.clone())
        } else {
            None
        }
    }

    fn open_file(&self, name: &str) -> Result<File, protox::Error> {
        if name == self.name {
            File::from_source(name, &self.source)
        } else {
            Err(protox::Error::file_not_found(name))
        }
    }
}

/// Compiles `source`, resolving imports relative to the document and `include_paths`.
pub fn analyze(source: &str, path: Option<&Path>, include_paths: &[PathBuf]) -> Analysis {
    let name = path
        .and_then(Path::file_name)
        .and_then(|name| name.to_str())
        .map(str::to_owned)
        .unwrap_or_else(|| "document.proto".to_string());

    let mut resolver = ChainFileResolver::new();
    resolver.add(MemoryResolver {
        name: name.clone(),
        source: source.to_string(),
        path: path.map(Path::to_path_buf),
    });
    if let Some(directory) = path.and_then(Path::parent) {
        resolver.add(IncludeFileResolver::new(directory.to_path_buf()));
    }
    for include in include_paths {
        resolver.add(IncludeFileResolver::new(include.clone()));
    }
    resolver.add(GoogleFileResolver::new());

    let mut compiler = Compiler::with_file_resolver(resolver);
    compiler.include_source_info(true).include_imports(true);

    let opened = match path {
        Some(path) => compiler.open_file(path),
        None => compiler.open_file(&name),
    };
    match opened {
        Ok(_) => {
            let descriptor_set = compiler.file_descriptor_set();
            let model = ProtoModel::from_file_descriptor_set(&descriptor_set, &name);
            Analysis {
                model,
                diagnostics: Vec::new(),
                descriptor_set: Some(descriptor_set),
                file_name: name,
            }
        }
        Err(error) => Analysis {
            diagnostics: vec![diagnostic_from_error(&error, source, &name)],
            model: None,
            descriptor_set: None,
            file_name: name,
        },
    }
}

fn diagnostic_from_error(error: &protox::Error, source: &str, name: &str) -> Diagnostic {
    let mut range = SourceRange::point(0, 0);
    if error.file() == Some(name)
        && let Some(label) = error.labels().and_then(|mut labels| labels.next())
    {
        range = SourceRange::from_offsets(source, label.offset(), label.len());
    }
    Diagnostic {
        severity: Severity::Error,
        message: error.to_string(),
        range,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compiles_a_valid_document_and_extracts_a_model() {
        let source = r#"
syntax = "proto3";
package demo.v1;

// A greeting service.
service Greeter {
  // Says hello.
  rpc SayHello(HelloRequest) returns (HelloReply);
}

message HelloRequest { string name = 1; }
message HelloReply { string message = 1; }
"#;
        let analysis = analyze(source, None, &[]);
        assert!(
            analysis.diagnostics.is_empty(),
            "{:?}",
            analysis.diagnostics
        );
        let model = analysis.model.expect("model");
        assert_eq!(model.package, "demo.v1");
        assert_eq!(model.services.len(), 1);
        let service = &model.services[0];
        assert_eq!(service.full_name, "demo.v1.Greeter");
        assert_eq!(service.description, "A greeting service.");
        assert_eq!(service.methods.len(), 1);
        let method = &service.methods[0];
        assert_eq!(method.full_name, "demo.v1.Greeter/SayHello");
        assert_eq!(method.input_type, "demo.v1.HelloRequest");
        assert_eq!(method.output_type, "demo.v1.HelloReply");
        assert_eq!(method.description, "Says hello.");
        assert!(!method.client_streaming && !method.server_streaming);
        assert_eq!(model.locations.get("demo.v1.Greeter"), Some(&(5, 0)));
        assert_eq!(
            model.locations.get("demo.v1.Greeter/SayHello"),
            Some(&(7, 2))
        );
        assert_eq!(model.locations.get("demo.v1.HelloRequest"), Some(&(10, 0)));
    }

    #[test]
    fn reports_parse_errors_with_a_source_range() {
        let source = "syntax = \"proto3\";\nmessage Broken {\n  string name = ;\n}\n";
        let analysis = analyze(source, None, &[]);
        assert!(analysis.model.is_none());
        let diagnostic = &analysis.diagnostics[0];
        assert_eq!(diagnostic.severity, Severity::Error);
        assert!(!diagnostic.message.is_empty());
        assert!(diagnostic.range.start_line >= 1);
    }

    #[test]
    fn resolves_imports_from_include_paths() {
        let directory = std::env::temp_dir().join(format!(
            "apiary-proto-test-{}-{}",
            std::process::id(),
            line!()
        ));
        std::fs::create_dir_all(&directory).unwrap();
        std::fs::write(
            directory.join("common.proto"),
            "syntax = \"proto3\";\npackage common;\nmessage Shared { string id = 1; }\n",
        )
        .unwrap();
        let source = r#"
syntax = "proto3";
package demo;
import "common.proto";
message UsesShared { common.Shared shared = 1; }
"#;
        let analysis = analyze(source, None, std::slice::from_ref(&directory));
        assert!(
            analysis.diagnostics.is_empty(),
            "{:?}",
            analysis.diagnostics
        );
        let model = analysis.model.expect("model");
        assert!(
            model
                .messages
                .iter()
                .any(|message| message.name == "UsesShared")
        );
        std::fs::remove_dir_all(&directory).ok();
    }
}
