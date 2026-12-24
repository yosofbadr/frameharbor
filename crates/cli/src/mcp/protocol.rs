//! The JSON-RPC and MCP message shapes, for the two ways a client can talk to
//! a server. Up to 2025-11-25 a client opens with `initialize`, and what they
//! agree on holds until the end. Since 2026-07-28 there is no opening, and
//! every request names its version in `_meta`.

use serde_json::{Map, Value, json};

/// The revision that requests name in `_meta`.
const MODERN: &str = "2026-07-28";
/// The revisions that `initialize` can agree on, newest first. Older ones have
/// no `structuredContent`, and the oldest require batches.
const LEGACY: [&str; 2] = ["2025-11-25", "2025-06-18"];

const VERSION_KEY: &str = "io.modelcontextprotocol/protocolVersion";
const CAPABILITIES_KEY: &str = "io.modelcontextprotocol/clientCapabilities";
const SERVER_KEY: &str = "io.modelcontextprotocol/serverInfo";

/// How long a client may keep an answer that only a new binary changes.
const TTL_MS: u32 = 3_600_000;

pub type Object = Map<String, Value>;

/// A JSON-RPC error: the message itself was wrong, as opposed to a tool that
/// ran and failed.
#[derive(Debug, PartialEq)]
pub struct RpcError {
    code: i32,
    message: String,
    data: Option<Value>,
}

impl RpcError {
    fn new(code: i32, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            data: None,
        }
    }

    fn parse(error: &serde_json::Error) -> Self {
        Self::new(-32700, format!("Parse error: {error}"))
    }

    fn invalid_request(message: &str) -> Self {
        Self::new(-32600, message)
    }

    pub fn method_not_found(method: &str) -> Self {
        Self::new(-32601, format!("Method not found: {method}"))
    }

    pub fn invalid_params(message: impl Into<String>) -> Self {
        Self::new(-32602, message)
    }

    fn unsupported_version(requested: &str) -> Self {
        Self {
            data: Some(json!({"supported": [MODERN], "requested": requested})),
            ..Self::new(-32022, "Unsupported protocol version")
        }
    }
}

/// What a line from the client asks for.
#[derive(Debug, PartialEq)]
pub enum Message {
    Request(Request),
    /// The client no longer wants the answer to the request with this id.
    Cancelled(Value),
    /// A notification that needs no action, or a response, although this
    /// server never asks a client anything.
    Ignored,
}

#[derive(Debug, PartialEq)]
pub struct Request {
    pub id: Value,
    pub method: String,
    pub params: Object,
}

/// An error, with the id of its request if that could be read.
pub type Rejection = (Option<Value>, RpcError);

impl Message {
    pub fn parse(line: &[u8]) -> Result<Self, Rejection> {
        let message = serde_json::from_slice(line).map_err(|e| (None, RpcError::parse(&e)))?;
        let Value::Object(mut message) = message else {
            return Err((None, RpcError::invalid_request("Not a JSON-RPC message")));
        };
        let id = match message.remove("id") {
            Some(id) if id.is_string() || id.is_i64() || id.is_u64() => Some(id),
            Some(_) => {
                let error = RpcError::invalid_request("`id` must be a string or an integer");
                return Err((None, error));
            }
            None => None,
        };
        if message.get("jsonrpc") != Some(&json!("2.0")) {
            return Err((id, RpcError::invalid_request("`jsonrpc` must be \"2.0\"")));
        }
        let method = match message.remove("method") {
            Some(Value::String(method)) => method,
            None if message.contains_key("result") || message.contains_key("error") => {
                return Ok(Self::Ignored);
            }
            _ => return Err((id, RpcError::invalid_request("`method` must be a string"))),
        };
        let params = message.remove("params");
        let Some(id) = id else {
            let request = params.and_then(|mut params| Some(params.get_mut("requestId")?.take()));
            return Ok(match request {
                Some(request) if method == "notifications/cancelled" => Self::Cancelled(request),
                _ => Self::Ignored,
            });
        };
        match params.unwrap_or_else(|| json!({})) {
            Value::Object(params) => Ok(Self::Request(Request { id, method, params })),
            _ => {
                let error = RpcError::invalid_params("`params` must be an object");
                Err((Some(id), error))
            }
        }
    }
}

impl Request {
    fn meta(&self, key: &str) -> Option<&Value> {
        self.params.get("_meta")?.get(key)
    }

    pub fn progress_token(&self) -> Option<Value> {
        self.meta("progressToken").cloned()
    }

    /// The rules this request is made under. `opened` says whether the client
    /// has sent `initialize`.
    pub fn era(&self, opened: bool) -> Result<Era, RpcError> {
        match self.meta(VERSION_KEY) {
            Some(Value::String(version)) if version == MODERN => {
                if self.meta(CAPABILITIES_KEY).is_some_and(Value::is_object) {
                    Ok(Era::Modern)
                } else {
                    let message = format!("`_meta` must have an object `{CAPABILITIES_KEY}`");
                    Err(RpcError::invalid_params(message))
                }
            }
            Some(Value::String(version)) => Err(RpcError::unsupported_version(version)),
            None if opened => Ok(Era::Legacy),
            _ => Err(RpcError::invalid_params(format!(
                "Send `initialize` first, or name a protocol version in `_meta` as `{VERSION_KEY}`"
            ))),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Era {
    Legacy,
    Modern,
}

impl Era {
    /// Adds what every result needs under these rules.
    pub fn result(self, mut result: Value) -> Value {
        if self == Self::Modern {
            result["resultType"] = json!("complete");
            result["_meta"] = json!({SERVER_KEY: server_info()});
        }
        result
    }

    /// A result that stays the same while the server runs.
    pub fn lasting_result(self, mut result: Value) -> Value {
        if self == Self::Modern {
            result["ttlMs"] = json!(TTL_MS);
            result["cacheScope"] = json!("public");
        }
        self.result(result)
    }
}

fn server_info() -> Value {
    json!({
        "name": "frameharbor",
        "title": "FrameHarbor",
        "version": env!("CARGO_PKG_VERSION"),
    })
}

/// Answers `initialize`.
pub fn initialize(params: &Object, instructions: &str) -> Result<Value, RpcError> {
    let Some(Value::String(requested)) = params.get("protocolVersion") else {
        return Err(RpcError::invalid_params(
            "`protocolVersion` must be a string",
        ));
    };
    let version = LEGACY.iter().find(|version| *version == requested);
    Ok(json!({
        "protocolVersion": version.unwrap_or(&LEGACY[0]),
        "capabilities": {"tools": {}},
        "serverInfo": server_info(),
        "instructions": instructions,
    }))
}

/// Answers `server/discover`, which takes the place of `initialize`.
pub fn discover(instructions: &str) -> Value {
    json!({
        "supportedVersions": [MODERN],
        "capabilities": {"tools": {}},
        "instructions": instructions,
    })
}

pub fn response(id: &Value, result: &Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

/// Leaves out an id that could not be read, because MCP does not allow `null`.
pub fn error_response((id, error): &Rejection) -> Value {
    let mut response = json!({
        "jsonrpc": "2.0",
        "error": {"code": error.code, "message": error.message},
    });
    if let Some(id) = id {
        response["id"] = id.clone();
    }
    if let Some(data) = &error.data {
        response["error"]["data"] = data.clone();
    }
    response
}

pub fn progress(token: &Value, fraction: f64) -> Value {
    json!({
        "jsonrpc": "2.0",
        "method": "notifications/progress",
        "params": {"progressToken": token, "progress": fraction, "total": 1},
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rejection(line: &str) -> (Option<Value>, i32) {
        let (id, error) = Message::parse(line.as_bytes()).unwrap_err();
        (id, error.code)
    }

    #[test]
    fn broken_messages_are_rejected_with_the_id_they_have() {
        assert_eq!(rejection("{"), (None, -32700));
        assert_eq!(rejection("\u{0}"), (None, -32700));
        for line in ["[]", "1", r#"{"jsonrpc":"2.0","id":null,"method":"ping"}"#] {
            assert_eq!(rejection(line), (None, -32600), "{line}");
        }
        for line in [
            r#"{"id":1,"method":"ping"}"#,
            r#"{"jsonrpc":"2.0","id":1}"#,
            r#"{"jsonrpc":"2.0","id":1,"method":7}"#,
        ] {
            assert_eq!(rejection(line), (Some(json!(1)), -32600), "{line}");
        }
        let line = r#"{"jsonrpc":"2.0","id":"a","method":"ping","params":[]}"#;
        assert_eq!(rejection(line), (Some(json!("a")), -32602));
    }

    #[test]
    fn notifications_and_responses_never_get_an_answer() {
        for line in [
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            r#"{"jsonrpc":"2.0","method":"notifications/unknown","params":[]}"#,
            r#"{"jsonrpc":"2.0","method":"notifications/cancelled"}"#,
            r#"{"jsonrpc":"2.0","id":1,"result":{}}"#,
        ] {
            assert_eq!(Message::parse(line.as_bytes()), Ok(Message::Ignored));
        }
        let cancel =
            r#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":7}}"#;
        let cancelled = Ok(Message::Cancelled(json!(7)));
        assert_eq!(Message::parse(cancel.as_bytes()), cancelled);
    }

    #[test]
    fn a_request_names_its_version_or_follows_initialize() {
        let request = |meta: Value| Request {
            id: json!(1),
            method: "tools/list".to_owned(),
            params: Object::from_iter([("_meta".to_owned(), meta)]),
        };
        let modern = request(json!({VERSION_KEY: MODERN, CAPABILITIES_KEY: {}}));
        for opened in [false, true] {
            assert_eq!(modern.era(opened), Ok(Era::Modern));
        }
        assert_eq!(request(json!({})).era(true), Ok(Era::Legacy));

        let code = |meta: Value| request(meta).era(true).unwrap_err().code;
        assert_eq!(request(json!({})).era(false).unwrap_err().code, -32602);
        assert_eq!(code(json!({VERSION_KEY: MODERN})), -32602);
        assert_eq!(code(json!({VERSION_KEY: 1})), -32602);
        assert_eq!(code(json!({VERSION_KEY: "2099-01-01"})), -32022);
    }

    #[test]
    fn initialize_agrees_on_the_newest_version_both_sides_know() {
        let agreed = |requested: &str| {
            let params = json!({"protocolVersion": requested});
            let result = initialize(params.as_object().unwrap(), "").unwrap();
            result["protocolVersion"].as_str().unwrap().to_owned()
        };
        assert_eq!(agreed("2025-06-18"), "2025-06-18");
        assert_eq!(agreed("2025-11-25"), "2025-11-25");
        assert_eq!(agreed("2024-11-05"), "2025-11-25");
        assert_eq!(agreed(MODERN), "2025-11-25");
        assert!(initialize(&Object::new(), "").is_err());
    }
}
