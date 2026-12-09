//! TypeScript from an [axum-contract](https://docs.rs/axum-contract) [`Contract`]: the types of
//! every schema, one type per problem, an `Operations` map with each route's input, success body
//! and problem union, and a small typed `fetch` client.
//!
//! Generate from a test, so the files never go stale without CI noticing:
//!
//! ```no_run
//! # fn app_contract() -> axum_contract::Contract { unimplemented!() }
//! #[test]
//! fn typescript_is_fresh() {
//!     let contract = app_contract(); // from ContractRouter::split
//!     axum_contract_codegen::check_or_write(&contract, &axum_contract_codegen::Targets::new("../web/src/api"))
//!         .unwrap();
//! }
//! ```
//!
//! `UPDATE_CONTRACT=1 cargo test` writes the files; a plain `cargo test` fails when they differ
//! from what the contract generates.
#![forbid(unsafe_code)]

mod client;
mod names;
mod ts;

use std::collections::BTreeMap;
use std::fmt;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use axum_contract::{Contract, Operation};
use serde_json::Value;

use crate::names::{doc_comment, identifier, problem_name, string_literal};
use crate::ts::Emitter;

/// Internals the tests reach. Not part of the API.
#[doc(hidden)]
pub mod __private {
    pub use crate::names::{doc_comment, identifier, problem_name, property_key, string_literal};
    pub use crate::ts::parenthesize;

    /// Whether an `UPDATE_CONTRACT` value asks for rewriting: set, and neither empty nor `0`.
    #[must_use]
    pub fn update_requested(value: Option<&str>) -> bool {
        value.is_some_and(|v| !v.is_empty() && v != "0")
    }
}

/// Type names the generated files define themselves.
const RESERVED: &[&str] = &["Operations", "AnyProblem"];

/// Why generation failed.
#[derive(Debug)]
#[non_exhaustive]
pub enum CodegenError {
    /// A schema uses JSON Schema that has no TypeScript form here. Generation stops rather than
    /// fall back to `unknown`.
    Unsupported {
        /// The JSON Pointer of the schema in `contract.json`.
        at: String,
        /// The keyword or construct.
        keyword: String,
    },
    /// Two schemas or problem types map to one TypeScript name.
    NameCollision {
        /// The TypeScript name.
        name: String,
        /// The first schema name or problem `type`.
        first: String,
        /// The second.
        second: String,
    },
    /// A problem `type` has no word to name its TypeScript type after.
    UnnamedProblem {
        /// The `type` URI.
        type_uri: String,
    },
    /// Reading or writing a file failed.
    Io {
        /// The file.
        path: PathBuf,
        /// The error.
        source: std::io::Error,
    },
    /// Generated files differ from the files on disk.
    Stale {
        /// The files that differ or are missing.
        files: Vec<PathBuf>,
    },
}

impl CodegenError {
    fn unsupported(at: &str, keyword: &str) -> Self {
        Self::Unsupported {
            at: at.to_owned(),
            keyword: keyword.to_owned(),
        }
    }
}

impl fmt::Display for CodegenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unsupported { at, keyword } => write!(
                f,
                "contract.json {at}: `{keyword}` has no TypeScript form in axum-contract-codegen; \
                 change the Rust type so its schema avoids it"
            ),
            Self::NameCollision {
                name,
                first,
                second,
            } => write!(
                f,
                "`{first}` and `{second}` both become the TypeScript type `{name}`; rename one \
                 (`#[schemars(rename = \"...\")]` for a schema, the `type` for a problem)"
            ),
            Self::UnnamedProblem { type_uri } => write!(
                f,
                "problem type `{type_uri}` has no word in its last segment to name a TypeScript type after"
            ),
            Self::Io { path, source } => write!(f, "{}: {source}", path.display()),
            Self::Stale { files } => {
                let files: Vec<String> = files.iter().map(|p| p.display().to_string()).collect();
                write!(
                    f,
                    "generated files are out of date: {}; run `UPDATE_CONTRACT=1 cargo test` to rewrite them",
                    files.join(", ")
                )
            }
        }
    }
}

impl std::error::Error for CodegenError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

/// One generated file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct File {
    /// The file name, such as `types.ts`.
    pub name: &'static str,
    /// The contents.
    pub contents: String,
}

/// Every file the contract generates: `contract.json`, `types.ts` and `client.ts`.
///
/// # Errors
///
/// [`CodegenError::Unsupported`], [`CodegenError::NameCollision`] or
/// [`CodegenError::UnnamedProblem`] when the contract cannot be written as TypeScript.
pub fn generate(contract: &Contract) -> Result<Vec<File>, CodegenError> {
    let json = serde_json::to_string_pretty(contract).unwrap_or_default() + "\n";
    Ok(vec![
        File {
            name: "contract.json",
            contents: json,
        },
        File {
            name: "types.ts",
            contents: types_ts(contract)?,
        },
        File {
            name: "client.ts",
            contents: client::client_ts(contract),
        },
    ])
}

/// Where [`check_or_write`] puts the files, and whether it rewrites them.
#[derive(Debug, Clone)]
pub struct Targets {
    out_dir: PathBuf,
    update: bool,
}

impl Targets {
    /// Files go to `out_dir`. They are rewritten when the `UPDATE_CONTRACT` environment variable
    /// is set to anything but empty or `0`, and checked otherwise.
    pub fn new(out_dir: impl Into<PathBuf>) -> Self {
        let update = __private::update_requested(std::env::var("UPDATE_CONTRACT").ok().as_deref());
        Self {
            out_dir: out_dir.into(),
            update,
        }
    }

    /// Rewrite (`true`) or check (`false`), whatever `UPDATE_CONTRACT` says.
    #[must_use]
    pub fn update(mut self, update: bool) -> Self {
        self.update = update;
        self
    }
}

/// Generates the files and writes them to the target directory, or checks that the files there
/// match.
///
/// # Errors
///
/// [`CodegenError::Stale`] when checking finds a file missing or different, [`CodegenError::Io`]
/// when a file cannot be read or written, and any error of [`generate`].
pub fn check_or_write(contract: &Contract, targets: &Targets) -> Result<(), CodegenError> {
    let files = generate(contract)?;
    let io = |path: &Path| {
        let path = path.to_owned();
        move |source| CodegenError::Io { path, source }
    };
    if targets.update {
        std::fs::create_dir_all(&targets.out_dir).map_err(io(&targets.out_dir))?;
        for file in &files {
            let path = targets.out_dir.join(file.name);
            std::fs::write(&path, &file.contents).map_err(io(&path))?;
        }
        return Ok(());
    }
    let mut stale = Vec::new();
    for file in &files {
        let path = targets.out_dir.join(file.name);
        match std::fs::read_to_string(&path) {
            Ok(on_disk) if on_disk == file.contents => {}
            Ok(_) => stale.push(path),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => stale.push(path),
            Err(e) => return Err(io(&path)(e)),
        }
    }
    if stale.is_empty() {
        Ok(())
    } else {
        Err(CodegenError::Stale { files: stale })
    }
}

/// Schema name → TypeScript name, and problem `type` → TypeScript name, with collisions refused.
/// Schema or problem name → TypeScript name.
type Names = BTreeMap<String, String>;

fn type_names(contract: &Contract) -> Result<(Names, Names), CodegenError> {
    let mut taken: BTreeMap<String, String> = RESERVED
        .iter()
        .map(|name| {
            (
                (*name).to_owned(),
                format!("axum-contract-codegen's {name}"),
            )
        })
        .collect();
    let mut claim = |name: String, owner: &str| {
        if let Some(first) = taken.get(&name) {
            return Err(CodegenError::NameCollision {
                name,
                first: first.clone(),
                second: owner.to_owned(),
            });
        }
        taken.insert(name.clone(), owner.to_owned());
        Ok(name)
    };
    let mut schemas = BTreeMap::new();
    for name in contract.schemas.keys() {
        schemas.insert(name.clone(), claim(identifier(name), name)?);
    }
    let mut problems = BTreeMap::new();
    for problem in &contract.problems {
        let name = problem_name(&problem.type_uri).ok_or_else(|| CodegenError::UnnamedProblem {
            type_uri: problem.type_uri.clone(),
        })?;
        problems.insert(problem.type_uri.clone(), claim(name, &problem.type_uri)?);
    }
    Ok((schemas, problems))
}

/// The text of `types.ts`.
fn types_ts(contract: &Contract) -> Result<String, CodegenError> {
    let (schema_names, problem_names) = type_names(contract)?;
    let emitter = Emitter {
        names: &schema_names,
    };
    let mut out =
        String::from("// Generated by axum-contract-codegen from contract.json. Do not edit.\n");

    for (name, schema) in &contract.schemas {
        let ty = emitter.ty(schema, &format!("/schemas/{name}"), "")?;
        out.push('\n');
        out.push_str(&doc_comment(
            schema.get("description").and_then(Value::as_str),
            "",
        ));
        let _ = writeln!(out, "export type {} = {ty};", schema_names[name]);
    }

    for (index, problem) in contract.problems.iter().enumerate() {
        let ty = emitter.ty(&problem.schema, &format!("/problems/{index}/schema"), "")?;
        let _ = write!(
            out,
            "\n/** {} {}: `{}`. */\nexport type {} = {ty};\n",
            problem.status,
            problem.title.replace("*/", "*\\/"),
            problem.type_uri.replace("*/", "*\\/"),
            problem_names[&problem.type_uri]
        );
    }
    let every: Vec<&str> = problem_names.values().map(String::as_str).collect();
    let _ = write!(
        out,
        "\n/** Every problem type in the contract. */\nexport type AnyProblem = {};\n",
        if every.is_empty() {
            "never".to_owned()
        } else {
            every.join(" | ")
        }
    );

    out.push_str("\n/** Every route: its input, success body and the problems it can answer with. */\nexport type Operations = {\n");
    for (index, operation) in contract.operations.iter().enumerate() {
        out.push_str(&operation_entry(
            contract,
            &emitter,
            &problem_names,
            index,
            operation,
        )?);
    }
    out.push_str("};\n");
    Ok(out)
}

/// One member of `Operations`.
fn operation_entry(
    contract: &Contract,
    emitter: &Emitter<'_>,
    problem_names: &BTreeMap<String, String>,
    index: usize,
    operation: &Operation,
) -> Result<String, CodegenError> {
    let at = format!("/operations/{index}");
    let mut input = Vec::new();
    if let Some(body) = &operation.body {
        input.push(format!(
            "body: {}",
            emitter.ty(&body.schema, &format!("{at}/body/schema"), "      ")?
        ));
    }
    if let Some(query) = &operation.query {
        input.push(format!(
            "query: {}",
            emitter.ty(query, &format!("{at}/query"), "      ")?
        ));
    }
    let parameters = contract.path_parameters(operation);
    if !parameters.is_empty() {
        let members = parameters
            .iter()
            .map(|(name, schema)| {
                let ty = emitter.ty(schema, &format!("{at}/path_params"), "      ")?;
                Ok(format!("{}: {ty}", names::property_key(name)))
            })
            .collect::<Result<Vec<_>, CodegenError>>()?;
        input.push(format!("path: {{ {} }}", members.join("; ")));
    }
    let response = match &operation.response {
        Some(body) => emitter.ty(&body.schema, &format!("{at}/response/schema"), "    ")?,
        None => "undefined".to_owned(),
    };
    let problems: Vec<&str> = operation
        .problems
        .iter()
        .filter_map(|type_uri| problem_names.get(type_uri).map(String::as_str))
        .collect();
    let input = if input.is_empty() {
        "{}".to_owned()
    } else {
        let members = input.iter().fold(String::new(), |mut out, member| {
            let _ = writeln!(out, "      {member};");
            out
        });
        format!("{{\n{members}    }}")
    };
    Ok(format!(
        "  {}: {{\n    input: {input};\n    response: {response};\n    problem: {};\n  }};\n",
        string_literal(&format!("{} {}", operation.method, operation.path)),
        if problems.is_empty() {
            "never".to_owned()
        } else {
            problems.join(" | ")
        },
    ))
}
