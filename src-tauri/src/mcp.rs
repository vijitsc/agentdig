//! A Model Context Protocol server on standard input and output, which coding
//! agents start to use AgentDig's tools. Supports the revision of 2026-07-28,
//! in which every request stands alone, and older ones that begin with a handshake.

use std::io::{self, BufRead, Write};

use serde_json::{Value, json};

const CURRENT: &str = "2026-07-28";
/// Newest first.
const WITH_HANDSHAKE: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

const PARSE_ERROR: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;
const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;
const UNSUPPORTED_VERSION: i64 = -32022;

pub trait Tools {
    /// How to use the tools, for the agent.
    fn instructions(&self) -> &str;
    /// Their definitions.
    fn list(&self) -> Value;
    /// `None` if there is no such tool. An `Err` is meant for the agent to read.
    fn call(&self, name: &str, arguments: &Value) -> Option<Result<String, String>>;
}

/// Answers requests until the client closes the input.
pub fn serve(tools: &impl Tools, mut input: impl BufRead, mut output: impl Write) -> io::Result<()> {
    let mut server = Server { tools, shook_hands: false };
    let mut line = Vec::new();
    while input.read_until(b'\n', &mut line)? > 0 {
        if !line.trim_ascii().is_empty()
            && let Some(answer) = server.answer(&line)
        {
            // JSON escapes line breaks, so this is always a single line.
            writeln!(output, "{answer}")?;
            output.flush()?;
        }
        line.clear();
    }
    Ok(())
}

struct Failure {
    code: i64,
    message: String,
    data: Option<Value>,
}

fn failure(code: i64, message: impl Into<String>) -> Failure {
    Failure { code, message: message.into(), data: None }
}

struct Server<'a, T> {
    tools: &'a T,
    shook_hands: bool,
}

impl<T: Tools> Server<'_, T> {
    fn answer(&mut self, message: &[u8]) -> Option<Value> {
        let (id, result) = match serde_json::from_slice::<Value>(message) {
            Err(_) => (Value::Null, Err(failure(PARSE_ERROR, "Not valid JSON"))),
            Ok(message) => match (message["method"].as_str(), message.get("id")) {
                // Notifications get no answer.
                (Some(_), None) => return None,
                (Some(method), Some(id)) => (id.clone(), self.handle(method, &message["params"])),
                (None, id) => (
                    id.cloned().unwrap_or_default(),
                    Err(failure(INVALID_REQUEST, "Not a request")),
                ),
            },
        };
        Some(match result {
            Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
            Err(Failure { code, message, data }) => {
                let mut error = json!({ "code": code, "message": message });
                if let Some(data) = data {
                    error["data"] = data;
                }
                json!({ "jsonrpc": "2.0", "id": id, "error": error })
            }
        })
    }

    fn handle(&mut self, method: &str, params: &Value) -> Result<Value, Failure> {
        if method == "initialize" {
            return Ok(self.shake_hands(params));
        }
        let meta = &params["_meta"];
        let version = meta["io.modelcontextprotocol/protocolVersion"].as_str();
        match version {
            Some(CURRENT) if !meta["io.modelcontextprotocol/clientCapabilities"].is_object() => {
                return Err(failure(INVALID_PARAMS, "The client's capabilities are missing"));
            }
            Some(CURRENT) => {}
            Some(other) => {
                let supported: Vec<_> = [CURRENT].into_iter().chain(WITH_HANDSHAKE).collect();
                return Err(Failure {
                    data: Some(json!({ "supported": supported, "requested": other })),
                    ..failure(UNSUPPORTED_VERSION, "Unsupported protocol version")
                });
            }
            None if self.shook_hands => {}
            None => return Err(failure(INVALID_PARAMS, "The protocol version is missing")),
        }

        let mut result = match method {
            "ping" => json!({}),
            "server/discover" if version.is_some() => json!({
                "supportedVersions": [CURRENT],
                "capabilities": { "tools": {} },
                "instructions": self.tools.instructions(),
            }),
            "tools/list" => json!({ "tools": self.tools.list() }),
            "tools/call" => self.call(params)?,
            _ => return Err(failure(METHOD_NOT_FOUND, format!("Unknown method: {method}"))),
        };
        if version.is_some() {
            result["resultType"] = "complete".into();
            result["_meta"] = json!({ "io.modelcontextprotocol/serverInfo": info() });
            if method != "tools/call" {
                result["ttlMs"] = 3_600_000.into();
                result["cacheScope"] = "private".into();
            }
        }
        Ok(result)
    }

    fn shake_hands(&mut self, params: &Value) -> Value {
        self.shook_hands = true;
        let wanted = params["protocolVersion"].as_str();
        let version = WITH_HANDSHAKE.into_iter().find(|v| Some(*v) == wanted);
        json!({
            "protocolVersion": version.unwrap_or(WITH_HANDSHAKE[0]),
            "capabilities": { "tools": {} },
            "serverInfo": info(),
            "instructions": self.tools.instructions(),
        })
    }

    fn call(&self, params: &Value) -> Result<Value, Failure> {
        let name = params["name"].as_str().unwrap_or_default();
        let result = self
            .tools
            .call(name, &params["arguments"])
            .ok_or_else(|| failure(INVALID_PARAMS, format!("Unknown tool: {name}")))?;
        let is_error = result.is_err();
        let text = result.unwrap_or_else(|e| e);
        Ok(json!({ "content": [{ "type": "text", "text": text }], "isError": is_error }))
    }
}

fn info() -> Value {
    json!({ "name": "agentdig", "title": "AgentDig", "version": env!("CARGO_PKG_VERSION") })
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Echo;

    impl Tools for Echo {
        fn instructions(&self) -> &str {
            "how to"
        }
        fn list(&self) -> Value {
            json!([{ "name": "echo" }])
        }
        fn call(&self, name: &str, arguments: &Value) -> Option<Result<String, String>> {
            let text = arguments["text"].as_str().map(Into::into);
            (name == "echo").then(|| text.ok_or("no text".into()))
        }
    }

    fn talk(messages: &[Value]) -> Vec<Value> {
        let input: String = messages.iter().map(|m| format!("{m}\n")).collect();
        talk_raw(&input)
    }

    fn talk_raw(input: &str) -> Vec<Value> {
        let mut output = Vec::new();
        serve(&Echo, input.as_bytes(), &mut output).unwrap();
        String::from_utf8(output).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect()
    }

    fn request(method: &str, mut params: Value, version: &str) -> Value {
        params["_meta"] = json!({
            "io.modelcontextprotocol/protocolVersion": version,
            "io.modelcontextprotocol/clientCapabilities": {},
        });
        json!({ "jsonrpc": "2.0", "id": "a", "method": method, "params": params })
    }

    #[test]
    fn answers_requests_that_stand_alone() {
        let call = json!({ "name": "echo", "arguments": { "text": "a\nb" } });
        let answers = talk(&[
            request("server/discover", json!({}), CURRENT),
            request("tools/list", json!({}), CURRENT),
            request("tools/call", call, CURRENT),
            request("tools/call", json!({ "name": "echo" }), CURRENT),
            request("tools/call", json!({ "name": "other" }), CURRENT),
            request("tools/list", json!({}), "1900-01-01"),
            json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }),
        ]);
        assert_eq!(answers[0]["result"]["supportedVersions"], json!([CURRENT]));
        assert_eq!(answers[0]["id"], "a");
        assert_eq!(answers[1]["result"]["tools"][0]["name"], "echo");
        assert_eq!(answers[1]["result"]["resultType"], "complete");
        assert_eq!(answers[2]["result"]["content"][0]["text"], "a\nb");
        assert_eq!(answers[2]["result"]["isError"], false);
        assert_eq!(answers[3]["result"]["isError"], true);
        assert_eq!(answers[4]["error"]["code"], INVALID_PARAMS);
        assert_eq!(answers[5]["error"]["code"], UNSUPPORTED_VERSION);
        assert_eq!(answers[5]["error"]["data"]["requested"], "1900-01-01");
        assert_eq!(answers[6]["error"]["code"], INVALID_PARAMS);
    }

    #[test]
    fn answers_clients_that_shake_hands() {
        let start = |version: &str| {
            let params = json!({ "protocolVersion": version, "capabilities": {} });
            json!({ "jsonrpc": "2.0", "id": 0, "method": "initialize", "params": params })
        };
        let answers = talk(&[
            start("2025-06-18"),
            json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
            json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }),
            json!({ "jsonrpc": "2.0", "id": 2, "method": "ping" }),
            json!({ "jsonrpc": "2.0", "id": 3, "method": "resources/list" }),
        ]);
        assert_eq!(answers.len(), 4);
        assert_eq!(answers[0]["result"]["protocolVersion"], "2025-06-18");
        assert_eq!(answers[1]["result"], json!({ "tools": [{ "name": "echo" }] }));
        assert_eq!(answers[2]["result"], json!({}));
        assert_eq!(answers[3]["error"]["code"], METHOD_NOT_FOUND);
        assert_eq!(talk(&[start("x")])[0]["result"]["protocolVersion"], WITH_HANDSHAKE[0]);
    }

    #[test]
    fn survives_nonsense() {
        let answers = talk_raw("nonsense\n\n[]\n{\"id\":4}\n");
        let codes: Vec<_> = answers.iter().map(|a| a["error"]["code"].as_i64().unwrap()).collect();
        assert_eq!(codes, [PARSE_ERROR, INVALID_REQUEST, INVALID_REQUEST]);
    }
}
