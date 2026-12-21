//! Stable fingerprints and explicit acceptance of source-level contracts.
use crate::language::Program;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{fs, io::Write, path::Path};

pub fn fingerprint(p: &Program) -> Result<String, String> {
    let bytes = if !p.intrinsics.is_empty() {
        let contracts: Vec<_> = p
            .functions
            .iter()
            .map(|f| (&f.name, &f.params, &f.pre, &f.post))
            .collect();
        serde_json::to_vec(&(
            "zorix.contracts.v4",
            &p.params,
            &p.pre,
            &p.post,
            contracts,
            &p.externs,
            &p.intrinsics,
        ))
    } else if !p.externs.is_empty() {
        let contracts: Vec<_> = p
            .functions
            .iter()
            .map(|f| (&f.name, &f.params, &f.pre, &f.post))
            .collect();
        serde_json::to_vec(&(
            "zorix.contracts.v3",
            &p.params,
            &p.pre,
            &p.post,
            contracts,
            &p.externs,
        ))
    } else if p.functions.is_empty() {
        serde_json::to_vec(&(&p.params, &p.pre, &p.post))
    } else {
        let contracts: Vec<_> = p
            .functions
            .iter()
            .map(|f| (&f.name, &f.params, &f.pre, &f.post))
            .collect();
        serde_json::to_vec(&("zorix.contracts.v2", &p.params, &p.pre, &p.post, contracts))
    }
    .map_err(|e| e.to_string())?;
    Ok(format!("{:x}", Sha256::digest(bytes)))
}

pub fn accept(path: &Path, digest: &str) -> Result<(), String> {
    let data = json!({"schema":"zorix.baseline.v1", "contract_sha256":digest});
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::AlreadyExists {
                "baseline already exists; choose a new path to explicitly accept a changed contract"
                    .to_string()
            } else {
                format!("cannot create baseline: {e}")
            }
        })?;
    file.write_all(data.to_string().as_bytes())
        .map_err(|e| e.to_string())
}

pub fn check(path: &Path, digest: &str) -> Result<(), String> {
    let data = fs::read_to_string(path).map_err(|e| format!("baseline unavailable: {e}"))?;
    let value: serde_json::Value =
        serde_json::from_str(&data).map_err(|e| format!("invalid baseline: {e}"))?;
    if value["schema"] != "zorix.baseline.v1" || value["contract_sha256"] != digest {
        return Err("contract differs from accepted baseline".into());
    }
    Ok(())
}
