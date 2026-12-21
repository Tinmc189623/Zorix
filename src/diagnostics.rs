//! JSON diagnostics shared by the command-line operations.
use crate::language::Program;
use serde_json::json;

pub fn report(status: &str, message: &str, program: Option<&Program>, details: serde_json::Value) {
    println!(
        "{}",
        json!({"schema":"zorix.diagnostic.v1", "status":status, "message":message, "program":program, "details":details})
    );
}
