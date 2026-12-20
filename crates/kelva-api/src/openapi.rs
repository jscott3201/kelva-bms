//! The OpenAPI 3.1 document of the API.
//!
//! It is written from the [catalog](crate::catalog) and from the types of the answers. The copy that is checked
//! in, `openapi.json`, is compared with it by a test, byte for byte. With `KELVA_WRITE_OPENAPI=1` in the
//! environment the same test writes it anew.

use std::collections::BTreeMap;

use schemars::SchemaGenerator;
use schemars::generate::SchemaSettings;
use serde_json::{Map, Value, json};

use crate::catalog::{Effect, FOR_ANY_REQUEST, Method, OPERATIONS, Operation, Parameter, Place};
use crate::problem::{Code, Document, PROBLEM_JSON};
use crate::stream::message::KINDS;

/// Real answers, to stand in the document as examples.
#[derive(Clone, Debug, Default)]
pub struct Examples {
    /// The answer of an operation, by the operation's name.
    pub answers: BTreeMap<&'static str, Value>,
    /// The problem document with this code.
    pub problems: BTreeMap<Code, Value>,
}

/// Writes the document, with these examples in it.
#[must_use]
pub fn document(examples: &Examples) -> Value {
    let mut settings = SchemaSettings::draft2020_12().for_serialize();
    settings.definitions_path = "/components/schemas".into();
    settings.meta_schema = None;
    let mut schemas = settings.into_generator();

    let mut paths = Map::new();
    for operation in OPERATIONS {
        let path = paths
            .entry(operation.path)
            .or_insert_with(|| Value::Object(Map::new()));
        path[method(operation.method)] = describe(operation, examples, &mut schemas);
    }
    json!({
        "openapi": "3.1.0",
        "info": {
            "title": "Kelva site node",
            "version": "v0",
            "description": "The API of one site node. It is free to change until 1.0.",
            "license": {"name": "MIT OR Apache-2.0", "identifier": "MIT OR Apache-2.0"},
        },
        "paths": paths,
        "components": {"schemas": schemas.take_definitions(true)},
    })
}

const fn method(method: Method) -> &'static str {
    match method {
        Method::Get => "get",
        Method::Post => "post",
    }
}

fn describe(operation: &Operation, examples: &Examples, schemas: &mut SchemaGenerator) -> Value {
    let mut answer = json!({"schema": (operation.answer)(schemas)});
    if let Some(example) = examples.answers.get(operation.name) {
        answer["example"] = example.clone();
    }
    if operation.media_type == "text/event-stream" {
        // OpenAPI 3.1 has no place for what comes in a stream.
        let kinds = KINDS.iter();
        answer["x-messages"] = kinds
            .map(|(name, schema)| ((*name).to_owned(), schema(schemas).to_value()))
            .collect();
    }
    let mut responses = Map::new();
    responses.insert(
        "200".to_owned(),
        json!({"description": operation.summary, "content": {operation.media_type: answer}}),
    );
    let mut by_status: BTreeMap<u16, Vec<Code>> = BTreeMap::new();
    for &code in operation.errors.iter().chain(FOR_ANY_REQUEST) {
        by_status.entry(code.status()).or_default().push(code);
    }
    for (status, codes) in by_status {
        responses.insert(status.to_string(), problem(&codes, examples, schemas));
    }
    json!({
        "operationId": operation.name,
        "summary": operation.summary,
        "description": operation.description,
        "parameters": operation.parameters.iter().map(parameter).collect::<Vec<_>>(),
        "responses": responses,
        "x-effect": match operation.effect {
            Effect::Read => "read",
            Effect::Change => "change",
        },
    })
}

fn parameter(parameter: &Parameter) -> Value {
    let place = match parameter.place {
        Place::Path => "path",
        Place::Query => "query",
        Place::Header => "header",
    };
    json!({
        "name": parameter.name,
        "in": place,
        "required": parameter.place == Place::Path,
        "description": parameter.description,
        "schema": (parameter.schema)(),
    })
}

/// The answer for the codes that share a status.
fn problem(codes: &[Code], examples: &Examples, schemas: &mut SchemaGenerator) -> Value {
    let lines: Vec<_> = codes
        .iter()
        .map(|code| format!("- `{}`: {}.", code.as_str(), code.title()))
        .collect();
    let mut content = json!({"schema": schemas.subschema_for::<Document>()});
    let found: Map<_, _> = codes
        .iter()
        .filter_map(|code| {
            let example = examples.problems.get(code)?;
            Some((code.as_str().to_owned(), json!({"value": example})))
        })
        .collect();
    if !found.is_empty() {
        content["examples"] = found.into();
    }
    json!({"description": lines.join("\n"), "content": {PROBLEM_JSON: content}})
}
