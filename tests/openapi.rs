//! The OpenAPI document (docs/api.md, "The contract"): the one the repository keeps is the one the code
//! writes, and every tool it lists names a route it states.

use bmo_cache_warmer::openapi::{openapi, openapi_json};

#[test]
fn the_kept_document_is_the_one_the_code_writes() {
  let kept = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/openapi.json")).unwrap();

  assert!(
    kept == openapi_json(),
    "docs/openapi.json differs from what the code writes; write it again with \
     cargo run --example openapi > docs/openapi.json"
  );
}

#[test]
fn every_tool_names_a_route_the_document_states() {
  let document = openapi();
  for tool in document["x-tools"].as_array().unwrap() {
    let (method, path) = tool["route"].as_str().unwrap().split_once(' ').unwrap();

    assert!(document["paths"][path][method.to_lowercase()].is_object(), "{tool}");
  }
}
