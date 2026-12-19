#![no_main]
use libfuzzer_sys::fuzz_target;
use serde_json::Value;

// Parser-only: never open a workspace or IRONTOMB_DB. Campaign drives the real
// MCP binary against a disposable database for mutation effects.
fn classify(line: &str) -> Option<i32> {
    let Ok(request) = serde_json::from_str::<Value>(line) else {
        return Some(-32700);
    };
    if request["jsonrpc"] != "2.0" || !request["method"].is_string() {
        return Some(-32600);
    }
    request.get("id")?;
    match request["method"].as_str()? {
        "initialize" | "ping" | "tools/list" | "tools/call" => None,
        _ => Some(-32601),
    }
}

fuzz_target!(|text: &str| {
    let _ = classify(text);
    if let Ok(value) = serde_json::from_str::<Value>(text) {
        let _ = value.get("method");
        let _ = value.get("params");
    }
});
