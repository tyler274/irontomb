use super::tools::{call, tools};
use irontomb_store::Store;
use serde_json::{Value, json};
use std::io::{self, BufRead, Write};

pub struct Session {
    store: Store,
}

impl Session {
    pub fn new(store: Store) -> Self {
        Self { store }
    }

    pub fn respond(&mut self, line: &str) -> Option<Value> {
        respond(&mut self.store, line)
    }
}

fn error(id: &Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}

fn respond(store: &mut Store, line: &str) -> Option<Value> {
    let Ok(request) = serde_json::from_str::<Value>(line) else {
        return Some(error(&Value::Null, -32700, "Parse error"));
    };
    let id = &request["id"];
    if request["jsonrpc"] != "2.0" || !request["method"].is_string() {
        return Some(error(&Value::Null, -32600, "Invalid request"));
    }
    request.get("id")?;
    let mut params = request["params"].clone();
    let result = match request["method"].as_str()? {
        "initialize" => {
            let version = params["protocolVersion"]
                .as_str()
                .filter(|value| matches!(*value, "2024-11-05" | "2025-03-26" | "2025-06-18"))
                .unwrap_or("2025-11-25");
            json!({"protocolVersion":version,"capabilities":{"tools":{}},
                "serverInfo":{"name":"irontomb-mcp-local","version":env!("CARGO_PKG_VERSION")}})
        }
        "ping" => json!({}),
        "tools/list" => tools(),
        "tools/call" => {
            let Some(object) = params.as_object_mut() else {
                return Some(error(id, -32602, "Expected tool parameters"));
            };
            object.remove("_meta");
            object.entry("arguments").or_insert_with(|| json!({}));
            let Some(name) = object.get("name").and_then(Value::as_str) else {
                return Some(error(id, -32602, "Expected tool name"));
            };
            let arguments = object
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            let (failed, text) = match call(store, name, arguments) {
                Ok(value) => (false, value.to_string()),
                Err(value) => (true, value.to_string()),
            };
            json!({"content":[{"type":"text","text":text}],"isError":failed})
        }
        _ => return Some(error(id, -32601, "Method not found")),
    };
    Some(json!({"jsonrpc":"2.0","id":id,"result":result}))
}

pub fn serve_stdio(store: Store) -> Result<(), String> {
    let mut session = Session::new(store);
    let mut output = io::stdout().lock();
    for line in io::stdin().lock().lines() {
        if let Some(reply) = session.respond(&line.map_err(|error| error.to_string())?) {
            writeln!(output, "{reply}")
                .and_then(|_| output.flush())
                .map_err(|error| error.to_string())?;
        }
    }
    Ok(())
}
