//! Verifies that every operation documented in `docs/openapi.yaml` maps to a
//! contract function that actually exists in the Soroban contract sources.
//!
//! Issue #597: the OpenAPI spec documented `StarfundEscrow.confirm_payment`,
//! which does not exist. This test guards against that class of drift.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Collect the set of `pub fn` names defined in the contract crate sources.
fn contract_functions() -> BTreeSet<String> {
    let mut fns = BTreeSet::new();
    let contract_dir = Path::new("contracts");
    if !contract_dir.exists() {
        return fns;
    }

    let mut stack: Vec<PathBuf> = vec![contract_dir.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let entries = match fs::read_dir(&dir) {
            Ok(e) => e,
            Err(_) => continue,
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
                if let Ok(src) = fs::read_to_string(&path) {
                    for line in src.lines() {
                        let trimmed = line.trim_start();
                        if let Some(rest) = trimmed.strip_prefix("pub fn ") {
                            let name: String = rest
                                .chars()
                                .take_while(|c| c.is_alphanumeric() || *c == '_')
                                .collect();
                            if !name.is_empty() {
                                fns.insert(name);
                            }
                        }
                    }
                }
            }
        }
    }
    fns
}

/// Extract `operationId` values from the OpenAPI document.
fn documented_operations(openapi: &str) -> Vec<String> {
    let mut ops = Vec::new();
    for line in openapi.lines() {
        let trimmed = line.trim_start();
        if let Some(rest) = trimmed.strip_prefix("operationId:") {
            let id = rest.trim().trim_matches('"').trim_matches('\'').to_string();
            if !id.is_empty() {
                ops.push(id);
            }
        }
    }
    ops
}

/// Map an operationId to the contract function it targets.
///
/// Operation ids follow the `<contract>_<fn>` convention, e.g.
/// `escrow_confirm_payment` -> `confirm_payment`.
fn target_function(operation_id: &str) -> &str {
    match operation_id.rsplit_once('_') {
        Some((_, fn_name)) => fn_name,
        None => operation_id,
    }
}

#[test]
fn every_openapi_operation_maps_to_a_contract_function() {
    let openapi_path = Path::new("docs/openapi.yaml");
    let openapi = fs::read_to_string(openapi_path)
        .unwrap_or_else(|e| panic!("failed to read {}: {}", openapi_path.display(), e));

    let operations = documented_operations(&openapi);
    assert!(
        !operations.is_empty(),
        "expected at least one operationId in docs/openapi.yaml"
    );

    let fns = contract_functions();
    assert!(
        !fns.is_empty(),
        "expected to discover contract functions under contracts/"
    );

    let mut missing = Vec::new();
    for op in &operations {
        let target = target_function(op);
        if !fns.contains(target) {
            missing.push(format!("{} -> {}", op, target));
        }
    }

    assert!(
        missing.is_empty(),
        "OpenAPI operations reference nonexistent contract functions: {:?}",
        missing
    );
}
