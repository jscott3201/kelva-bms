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
    /// The body that an operation was sent, by the operation's name.
    pub bodies: BTreeMap<&'static str, Value>,
    /// The answer of an operation, by the operation's name.
    pub answers: BTreeMap<&'static str, Value>,
    /// The problem document with this code that an operation gave, by the operation's name.
    pub problems: BTreeMap<(&'static str, Code), Value>,
}

/// Writes the document, with these examples in it.
#[must_use]
pub fn document(examples: &Examples) -> Value {
    let mut settings = SchemaSettings::draft2020_12();
    settings.definitions_path = "/components/schemas".into();
    settings.meta_schema = None;
    let mut schemas = settings.clone().for_serialize().into_generator();
    // What a caller may leave out is not what an answer may. No type is in both.
    let mut bodies = settings.for_deserialize().into_generator();

    let mut paths = Map::new();
    for operation in OPERATIONS {
        let path = paths
            .entry(operation.path)
            .or_insert_with(|| Value::Object(Map::new()));
        path[method(operation.method)] = describe(operation, examples, &mut schemas, &mut bodies);
    }
    let mut definitions = schemas.take_definitions(true);
    definitions.extend(bodies.take_definitions(true));
    json!({
        "openapi": "3.1.0",
        "info": {
            "title": "Kelva site node",
            "version": "v0",
            "description": "The API of one site node. It is free to change until 1.0.",
            "license": {"name": "MIT OR Apache-2.0", "identifier": "MIT OR Apache-2.0"},
        },
        // The file is the same for every node, so it cannot name one. This is the address that the guide uses.
        "servers": [{
            "url": "http://{address}",
            "description": "Your node",
            "variables": {
                "address": {
                    "default": "127.0.0.1:8470",
                    "description": "The address and port of the API of your node.",
                },
            },
        }],
        // Nobody signs in yet. An empty list says so, and no list would leave it open.
        "security": [],
        "paths": paths,
        "components": {"schemas": definitions},
        // OpenAPI has no place for an answer to a request that no operation takes.
        "x-errors-without-operation": errors_without_operation(),
    })
}

/// The codes that no operation gives, because the request did not reach one.
fn errors_without_operation() -> Map<String, Value> {
    let of_operations = OPERATIONS.iter().flat_map(|operation| operation.errors);
    let known: Vec<_> = of_operations.chain(FOR_ANY_REQUEST).collect();
    let others = Code::ALL.iter().filter(|code| !known.contains(code));
    others
        .map(|code| {
            let says =
                json!({"status": code.status(), "description": format!("{}.", code.title())});
            (code.as_str().to_owned(), says)
        })
        .collect()
}

const fn method(method: Method) -> &'static str {
    match method {
        Method::Get => "get",
        Method::Post => "post",
    }
}

fn describe(
    operation: &Operation,
    examples: &Examples,
    schemas: &mut SchemaGenerator,
    bodies: &mut SchemaGenerator,
) -> Value {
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
        let answer = problem(operation.name, &codes, examples, schemas);
        responses.insert(status.to_string(), answer);
    }
    let mut described = json!({
        "operationId": operation.name,
        // Tools group the operations by this.
        "tags": [operation.name.split('.').next()],
        "summary": operation.summary,
        "description": operation.description,
        "parameters": operation.parameters.iter().map(parameter).collect::<Vec<_>>(),
        "responses": responses,
        "x-effect": match operation.effect {
            Effect::Read => "read",
            Effect::Change => "change",
        },
    });
    if let Some(body) = operation.body {
        let mut content = json!({"schema": body(bodies)});
        if let Some(example) = examples.bodies.get(operation.name) {
            content["example"] = example.clone();
        }
        described["requestBody"] =
            json!({"required": true, "content": {"application/json": content}});
    }
    described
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
        "required": parameter.is_required,
        "description": parameter.description,
        "schema": (parameter.schema)(),
    })
}

/// The answer of an operation for the codes that share a status.
fn problem(
    operation: &'static str,
    codes: &[Code],
    examples: &Examples,
    schemas: &mut SchemaGenerator,
) -> Value {
    let lines: Vec<_> = codes
        .iter()
        .map(|code| format!("- `{}`: {}.", code.as_str(), code.title()))
        .collect();
    let mut content = json!({"schema": schemas.subschema_for::<Document>()});
    let found: Map<_, _> = codes
        .iter()
        .filter_map(|code| {
            let example = examples.problems.get(&(operation, *code))?;
            Some((code.as_str().to_owned(), json!({"value": example})))
        })
        .collect();
    if !found.is_empty() {
        content["examples"] = found.into();
    }
    json!({"description": lines.join("\n"), "content": {PROBLEM_JSON: content}})
}
