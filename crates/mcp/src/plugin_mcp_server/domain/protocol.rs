//! The Model Context Protocol as far as a server of tools needs it: one JSON-RPC message in, one JSON answer out, nothing kept in
//! between. Clients of two ages are served: those of the 2026-07-28 revision, which describe themselves in every request, and
//! those before it, which open with `initialize`.
// @aidlc-unit plugin-mcp-server
// @aidlc-story US-plugin-mcp-server-endpoint
// @aidlc-adr ADR-plugin-mcp-server-protocol-implementation

use serde_json::{Map, Value, json};

/// The revision whose requests describe themselves.
pub const MODERN: &str = "2026-07-28";
/// Revisions that open with `initialize`, newest first.
pub const INITIALIZED: [&str; 3] = ["2025-11-25", "2025-06-18", "2025-03-26"];

const META: &str = "_meta";
const META_VERSION: &str = "io.modelcontextprotocol/protocolVersion";
const META_CAPABILITIES: &str = "io.modelcontextprotocol/clientCapabilities";
const META_SERVER: &str = "io.modelcontextprotocol/serverInfo";

const PARSE_ERROR: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;
const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;
const INTERNAL_ERROR: i64 = -32603;
const HEADER_MISMATCH: i64 = -32020;
const UNSUPPORTED_VERSION: i64 = -32022;

/// Headers a request mirrors its body in.
#[derive(Debug, Clone, Copy, Default)]
pub struct Headers<'h> {
    /// `MCP-Protocol-Version`.
    pub version: Option<&'h str>,
    /// `Mcp-Method`.
    pub method: Option<&'h str>,
    /// `Mcp-Name`.
    pub name: Option<&'h str>,
}

/// Which age a client speaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Age {
    /// Describes itself in every request.
    Modern,
    /// Opened with `initialize`.
    Initialized,
}

/// A request to answer.
#[derive(Debug, Clone, PartialEq)]
pub struct Call {
    id: Value,
    /// Age of the client.
    pub age: Age,
    /// Method asked for.
    pub method: String,
    /// Its parameters.
    pub params: Map<String, Value>,
}

/// A message a client sent.
#[derive(Debug, Clone, PartialEq)]
pub enum Message {
    /// Waits for an answer.
    Call(Call),
    /// Waits for none.
    Notification,
}

/// An answer and the HTTP status it goes with.
#[derive(Debug, Clone, PartialEq)]
pub struct Answer {
    /// HTTP status.
    pub status: u16,
    /// JSON body.
    pub body: Value,
}

/// An error about a message that could not be taken for a request, or about the request `id`.
fn error(status: u16, id: Value, code: i64, message: &str, data: Option<Value>) -> Answer {
    let mut error = json!({ "code": code, "message": message });
    if let Some(data) = data {
        error["data"] = data;
    }
    let mut body = json!({ "jsonrpc": "2.0", "error": error });
    // WHY left out and not null: an id is a text or a number in this protocol.
    if !id.is_null() {
        body["id"] = id;
    }
    Answer { status, body }
}

/// Reads the message in `body`.
///
/// # Errors
///
/// The answer to a message that breaks the protocol.
///
/// AI-DLC: unit plugin-mcp-server · story US-plugin-mcp-server-endpoint
pub fn read(body: &[u8], headers: Headers<'_>) -> Result<Message, Box<Answer>> {
    let bad = |code: i64, message: &str| Box::new(error(400, Value::Null, code, message, None));
    let Ok(message) = serde_json::from_slice::<Value>(body) else {
        return Err(bad(PARSE_ERROR, "Parse error: the body is not JSON."));
    };
    let Value::Object(mut message) = message else {
        return Err(bad(INVALID_REQUEST, "Invalid request: send one JSON object."));
    };
    let method = match message.remove("method") {
        Some(Value::String(method)) if message.get("jsonrpc") == Some(&json!("2.0")) => method,
        _ => {
            return Err(bad(
                INVALID_REQUEST,
                "Invalid request: jsonrpc must be 2.0 and method a text.",
            ));
        }
    };
    let Some(id) = message.remove("id") else {
        return Ok(Message::Notification);
    };
    if !(id.is_string() || id.is_i64() || id.is_u64()) {
        return Err(bad(
            INVALID_REQUEST,
            "Invalid request: id must be a text or a whole number.",
        ));
    }
    let params = match message.remove("params") {
        None | Some(Value::Null) => Map::new(),
        Some(Value::Object(params)) => params,
        Some(_) => {
            return Err(Box::new(error(
                400,
                id,
                INVALID_PARAMS,
                "Invalid params: params must be an object.",
                None,
            )));
        }
    };
    let age = age_of(&id, &method, &params, headers)?;
    Ok(Message::Call(Call {
        id,
        age,
        method,
        params,
    }))
}

/// The age of the client that sent `method`, once what its age asks of it is there.
fn age_of(id: &Value, method: &str, params: &Map<String, Value>, headers: Headers<'_>) -> Result<Age, Box<Answer>> {
    let refuse = |code: i64, message: String| Box::new(error(400, id.clone(), code, &message, None));
    let meta = params.get(META).and_then(Value::as_object);
    let (version, capabilities) = (
        meta.and_then(|meta| meta.get(META_VERSION)),
        meta.and_then(|meta| meta.get(META_CAPABILITIES)),
    );
    let described = version.is_some() || capabilities.is_some();
    if !described && headers.version != Some(MODERN) {
        return match headers.version {
            Some(version) if !INITIALIZED.contains(&version) => Err(unsupported(id, version)),
            _ => Ok(Age::Initialized),
        };
    }
    let Some(version) = version.and_then(Value::as_str) else {
        return Err(refuse(
            INVALID_PARAMS,
            format!("Invalid params: _meta lacks [{META_VERSION}]."),
        ));
    };
    if !capabilities.is_some_and(Value::is_object) {
        return Err(refuse(
            INVALID_PARAMS,
            format!("Invalid params: _meta lacks [{META_CAPABILITIES}]."),
        ));
    }
    let name = params.get("name").and_then(Value::as_str);
    let named = method == "tools/call";
    for (header, sent, told, needed) in [
        (
            "MCP-Protocol-Version",
            headers.version.map(str::to_owned),
            Some(version),
            true,
        ),
        ("Mcp-Method", headers.method.map(str::to_owned), Some(method), true),
        ("Mcp-Name", headers.name.map(decoded), name, named),
    ] {
        let wrong = match (&sent, told) {
            (None, _) => needed,
            (Some(sent), Some(told)) => sent != told,
            (Some(_), None) => false,
        };
        if wrong {
            return Err(refuse(
                HEADER_MISMATCH,
                format!("Header mismatch: {header} must be there and say what the body says."),
            ));
        }
    }
    if version != MODERN {
        return Err(unsupported(id, version));
    }
    Ok(Age::Modern)
}

/// The answer to a client of a revision this server does not know.
fn unsupported(id: &Value, asked: &str) -> Box<Answer> {
    let supported: Vec<&str> = std::iter::once(MODERN).chain(INITIALIZED).collect();
    let asked: String = asked.chars().filter(|c| !c.is_control()).take(40).collect();
    let data = json!({ "supported": supported, "requested": asked });
    Box::new(error(
        400,
        id.clone(),
        UNSUPPORTED_VERSION,
        "Unsupported protocol version",
        Some(data),
    ))
}

/// A header value, which a client writes in base64 when a header could not hold it as it is.
fn decoded(value: &str) -> String {
    value
        .strip_prefix("=?base64?")
        .and_then(|rest| rest.strip_suffix("?="))
        .and_then(from_base64)
        .unwrap_or_else(|| value.to_owned())
}

/// The text written in base64 as `text`.
fn from_base64(text: &str) -> Option<String> {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let text = text.trim_end_matches('=');
    let (mut bits, mut held, mut bytes) = (0_u32, 0_u32, Vec::with_capacity(text.len() * 3 / 4));
    for byte in text.bytes() {
        let value = ALPHABET.iter().position(|known| *known == byte)?;
        bits = bits << 6 | u32::try_from(value).ok()?;
        held += 6;
        if held >= 8 {
            held -= 8;
            bytes.push(u8::try_from(bits >> held & 0xff).ok()?);
        }
    }
    String::from_utf8(bytes).ok()
}

/// What the server says of itself.
#[derive(Debug, Clone, Copy)]
pub struct ServerFacts {
    /// Name for people.
    pub name: &'static str,
    /// Version.
    pub version: &'static str,
    /// What an agent should know before it uses the tools.
    pub instructions: &'static str,
}

impl ServerFacts {
    /// Name and version as the protocol tells them.
    fn told(&self) -> Value {
        json!({ "name": self.name, "version": self.version })
    }
}

impl Call {
    /// The answer with `result`. `kept` is for the lists a client may keep: here it must ask every time, because a list depends
    /// on what the account may do at that moment.
    fn answer(&self, facts: &ServerFacts, mut result: Value, kept: bool) -> Answer {
        if self.age == Age::Modern {
            result["resultType"] = json!("complete");
            result[META] = json!({ META_SERVER: facts.told() });
            if kept {
                result["ttlMs"] = json!(0);
                result["cacheScope"] = json!("private");
            }
        }
        Answer {
            status: 200,
            body: json!({ "jsonrpc": "2.0", "id": self.id, "result": result }),
        }
    }

    /// An error about this request. A client of the first age takes a failed HTTP status for a broken connection and never reads
    /// the error, so it gets `200`.
    fn refuse(&self, status: u16, code: i64, message: &str) -> Answer {
        let status = if self.age == Age::Modern { status } else { 200 };
        error(status, self.id.clone(), code, message, None)
    }

    /// The answer to `initialize`.
    ///
    /// AI-DLC: unit plugin-mcp-server · story US-plugin-mcp-server-endpoint
    pub fn initialized(&self, facts: &ServerFacts) -> Answer {
        let asked = self.params.get("protocolVersion").and_then(Value::as_str);
        let version = INITIALIZED
            .into_iter()
            .find(|version| Some(*version) == asked)
            .unwrap_or(INITIALIZED[0]);
        let result = json!({
            "protocolVersion": version,
            "capabilities": { "tools": { "listChanged": false } },
            "serverInfo": facts.told(),
            "instructions": facts.instructions,
        });
        self.answer(facts, result, false)
    }

    /// The answer to `server/discover`.
    ///
    /// AI-DLC: unit plugin-mcp-server · story US-plugin-mcp-server-endpoint
    pub fn discovered(&self, facts: &ServerFacts) -> Answer {
        let result = json!({
            "supportedVersions": [MODERN],
            "capabilities": { "tools": { "listChanged": false } },
            "instructions": facts.instructions,
        });
        self.answer(facts, result, true)
    }

    /// The answer to `ping`.
    pub fn pong(&self, facts: &ServerFacts) -> Answer {
        self.answer(facts, json!({}), false)
    }

    /// The answer to `tools/list`.
    ///
    /// AI-DLC: unit plugin-mcp-server · story US-plugin-mcp-server-rbac-tools
    pub fn tools(&self, facts: &ServerFacts, tools: Vec<Value>) -> Answer {
        self.answer(facts, json!({ "tools": tools }), true)
    }

    /// What a tool found. It is written twice: as data, and as text for a client that reads only text.
    ///
    /// AI-DLC: unit plugin-mcp-server · story US-plugin-mcp-server-endpoint
    pub fn found(&self, facts: &ServerFacts, data: Value) -> Answer {
        let result = json!({
            "content": [{ "type": "text", "text": data.to_string() }],
            "structuredContent": data,
            "isError": false,
        });
        self.answer(facts, result, false)
    }

    /// Why a tool did not do what it was asked, for the agent to read and try again.
    pub fn failed(&self, facts: &ServerFacts, why: &str) -> Answer {
        let result = json!({ "content": [{ "type": "text", "text": why }], "isError": true });
        self.answer(facts, result, false)
    }

    /// The tool `name` is not there for this account. One answer for a tool that does not exist, is switched off or is not
    /// allowed: it tells nothing about the site.
    ///
    /// AI-DLC: unit plugin-mcp-server · story US-plugin-mcp-server-rbac-tools
    pub fn no_tool(&self, name: &str) -> Answer {
        let name: String = name.chars().filter(|c| !c.is_control()).take(64).collect();
        self.refuse(400, INVALID_PARAMS, &format!("Unknown tool: {name}"))
    }

    /// The parameters of the method itself are wrong.
    pub fn bad_params(&self, why: &str) -> Answer {
        self.refuse(400, INVALID_PARAMS, &format!("Invalid params: {why}"))
    }

    /// This server has no such method.
    pub fn no_method(&self) -> Answer {
        self.refuse(404, METHOD_NOT_FOUND, "Method not found")
    }

    /// Something broke on this side. What it was stays in the log of the site.
    pub fn broken(&self) -> Answer {
        self.refuse(500, INTERNAL_ERROR, "The shop could not complete this request.")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FACTS: ServerFacts = ServerFacts {
        name: "Shop",
        version: "1.0.0",
        instructions: "Ask first.",
    };

    fn meta() -> Value {
        json!({ META_VERSION: MODERN, META_CAPABILITIES: {} })
    }

    fn headers<'h>(method: &'h str, name: Option<&'h str>) -> Headers<'h> {
        Headers {
            version: Some(MODERN),
            method: Some(method),
            name,
        }
    }

    fn call(body: &Value, headers: Headers<'_>) -> Call {
        match read(body.to_string().as_bytes(), headers) {
            Ok(Message::Call(call)) => call,
            other => panic!("{other:?}"),
        }
    }

    fn refused(body: &str, headers: Headers<'_>) -> (u16, i64) {
        let answer = read(body.as_bytes(), headers).expect_err("refused");
        assert!(answer.body.get("id").is_none_or(|id| !id.is_null()), "{}", answer.body);
        (answer.status, answer.body["error"]["code"].as_i64().expect("a code"))
    }

    #[test]
    fn a_request_that_describes_itself_is_modern() {
        let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call",
                           "params": { "name": "find", "arguments": {}, "_meta": meta() } });
        let call = call(&body, headers("tools/call", Some("find")));
        assert_eq!((call.age, call.method.as_str()), (Age::Modern, "tools/call"));
        let answer = call.found(&FACTS, json!({ "a": 1 }));
        assert_eq!(answer.status, 200);
        let result = &answer.body["result"];
        assert_eq!(
            (&result["resultType"], &result["isError"]),
            (&json!("complete"), &json!(false))
        );
        assert_eq!(
            (&result["structuredContent"]["a"], &result["content"][0]["text"]),
            (&json!(1), &json!("{\"a\":1}"))
        );
        assert_eq!(result[META][META_SERVER]["name"], "Shop");
        assert!(result.get("ttlMs").is_none());
    }

    #[test]
    fn a_request_without_a_description_is_of_the_first_age() {
        let body = json!({ "jsonrpc": "2.0", "id": "a", "method": "initialize", "params": { "protocolVersion": "2025-06-18" } });
        let call = call(&body, Headers::default());
        assert_eq!(call.age, Age::Initialized);
        let answer = call.initialized(&FACTS);
        let result = &answer.body["result"];
        assert_eq!(
            (&result["protocolVersion"], &result["serverInfo"]["version"]),
            (&json!("2025-06-18"), &json!("1.0.0"))
        );
        assert!(result.get("resultType").is_none());
        let unknown = Call {
            params: Map::new(),
            ..call
        };
        assert_eq!(
            unknown.initialized(&FACTS).body["result"]["protocolVersion"],
            "2025-11-25"
        );
        assert_eq!(
            unknown.no_method().status,
            200,
            "an older client reads errors only in a good answer"
        );
    }

    #[test]
    fn a_header_must_say_what_the_body_says() {
        let body =
            json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "find", "_meta": meta() } })
                .to_string();
        let mismatch = (400, HEADER_MISMATCH);
        assert_eq!(refused(&body, headers("tools/list", Some("find"))), mismatch);
        assert_eq!(refused(&body, headers("tools/call", Some("other"))), mismatch);
        assert_eq!(refused(&body, headers("tools/call", None)), mismatch);
        assert_eq!(refused(&body, Headers::default()), mismatch);
        assert!(read(body.as_bytes(), headers("tools/call", Some("=?base64?ZmluZA==?="))).is_ok());
    }

    #[test]
    fn a_revision_nobody_knows_is_told_which_ones_are() {
        let old = json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }).to_string();
        let asked = Headers {
            version: Some("1999-01-01"),
            ..Headers::default()
        };
        let answer = read(old.as_bytes(), asked).expect_err("refused");
        assert_eq!(answer.body["error"]["code"], UNSUPPORTED_VERSION);
        assert_eq!(
            answer.body["error"]["data"]["supported"],
            json!([MODERN, "2025-11-25", "2025-06-18", "2025-03-26"])
        );
        let new = json!({ "jsonrpc": "2.0", "id": 1, "method": "ping",
                          "params": { "_meta": { META_VERSION: "2030-01-01", META_CAPABILITIES: {} } } })
        .to_string();
        let asked = Headers {
            version: Some("2030-01-01"),
            method: Some("ping"),
            name: None,
        };
        assert_eq!(refused(&new, asked), (400, UNSUPPORTED_VERSION));
        assert_eq!(
            refused(&old, headers("ping", None)),
            (400, INVALID_PARAMS),
            "a modern request lacks its description"
        );
    }

    #[test]
    fn what_is_no_request_is_refused() {
        for (body, code) in [
            ("{", PARSE_ERROR),
            ("[]", INVALID_REQUEST),
            (r#"{"jsonrpc":"1.0","id":1,"method":"ping"}"#, INVALID_REQUEST),
            (r#"{"jsonrpc":"2.0","id":1,"result":{}}"#, INVALID_REQUEST),
            (r#"{"jsonrpc":"2.0","id":null,"method":"ping"}"#, INVALID_REQUEST),
            (r#"{"jsonrpc":"2.0","id":1.5,"method":"ping"}"#, INVALID_REQUEST),
            (
                r#"{"jsonrpc":"2.0","id":1,"method":"ping","params":[1]}"#,
                INVALID_PARAMS,
            ),
        ] {
            assert_eq!(refused(body, Headers::default()), (400, code), "{body}");
        }
        let told = br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#;
        assert_eq!(read(told, Headers::default()), Ok(Message::Notification));
    }

    #[test]
    fn a_list_is_asked_for_every_time() {
        let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": { "_meta": meta() } });
        let call = call(&body, headers("tools/list", None));
        let result = call.tools(&FACTS, vec![]).body["result"].clone();
        assert_eq!(
            (&result["ttlMs"], &result["cacheScope"]),
            (&json!(0), &json!("private"))
        );
        assert_eq!(
            call.discovered(&FACTS).body["result"]["supportedVersions"],
            json!([MODERN])
        );
        assert_eq!(
            (call.no_method().status, call.broken().status, call.no_tool("x").status),
            (404, 500, 400)
        );
    }
}
