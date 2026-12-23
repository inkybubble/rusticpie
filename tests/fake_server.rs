//! Runs the client against a fake LM Studio, so the tests need no model and no server.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::thread;
use std::time::Duration;

use rusticpie::json::obj;
use rusticpie::{Client, Error, Stats};

#[test]
fn chat_returns_the_text() {
    let client = Client::new(&fake_lm_studio(), "test-model");
    assert_eq!(client.chat("Say hello.", None).unwrap(), "Hello!");
}

#[test]
fn chat_sends_the_format() {
    // The client sends any format as it is, as `response_format`.
    let client = Client::new(&fake_lm_studio(), "test-model");
    let format = obj([("type", "json_object".into())]);
    let text = client.chat("Maria is 41.", Some(&format)).unwrap();
    assert_eq!(text, r#"{"name":"Maria","age":41}"#);
}

#[test]
fn chat_full_reports_reasoning_tokens_and_timings() {
    let client = Client::new(&fake_lm_studio(), "test-model");
    let reply = client.chat_full("Say hello.", None).unwrap();
    assert_eq!(reply.text, "Hello!");
    assert_eq!(reply.reasoning.as_deref(), Some("They want a greeting."));

    // `seconds` is measured by the client, so the test only checks it is there.
    let stats = reply.stats;
    assert!(stats.seconds > 0.0);
    let reported = Stats {
        seconds: stats.seconds,
        prompt_tokens: 20,
        prefill_seconds: 0.5,
        answer_tokens: 10,
        decode_seconds: 0.25,
    };
    assert_eq!(stats, reported);
}

#[test]
fn a_reply_cut_off_at_max_tokens_is_an_error() {
    let client = Client::new(&fake_lm_studio(), "test-model");
    match client.chat("Write forever.", None) {
        Err(Error::CutOff { max_tokens }) => assert_eq!(max_tokens, 4096),
        other => panic!("expected CutOff, got {other:?}"),
    }
}

#[test]
fn a_server_that_never_replies_times_out() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    // Take the connection and hold it open without ever replying.
    thread::spawn(move || {
        let _connection = listener.accept();
        thread::sleep(Duration::from_secs(5));
    });

    let mut client = Client::new(&address, "test-model");
    client.timeout = Duration::from_millis(200);
    match client.chat("Say hello.", None) {
        Err(Error::Timeout { after, .. }) => assert_eq!(after, Duration::from_millis(200)),
        other => panic!("expected Timeout, got {other:?}"),
    }
}

#[test]
fn checks_and_loads_the_model() {
    let client = Client::new(&fake_lm_studio(), "test-model");
    assert!(client.server_is_up());
    assert!(!client.model_is_loaded().unwrap());
    // The fake loads test-model only with its full context and MTP draft head.
    client.load_model(4).unwrap();
}

#[test]
fn loads_a_model_without_a_draft_head_without_mtp() {
    // The fake refuses MTP for plain-model, as LM Studio does.
    let client = Client::new(&fake_lm_studio(), "plain-model");
    client.load_model(4).unwrap();
}

#[test]
fn loads_a_model_with_a_separate_draft_model_without_mtp() {
    // The fake refuses MTP for splash-model in the words of LM Studio's Splash
    // engine, which don't mention MTP.
    let client = Client::new(&fake_lm_studio(), "splash-model");
    client.load_model(4).unwrap();
}

#[test]
fn a_model_that_cannot_be_loaded_is_an_error() {
    let client = Client::new(&fake_lm_studio(), "huge-model");
    match client.load_model(4) {
        Err(Error::Status { body, .. }) => assert!(body.contains("not enough memory")),
        other => panic!("expected Status, got {other:?}"),
    }
}

#[test]
fn unknown_model_lists_the_available_ones() {
    let client = Client::new(&fake_lm_studio(), "no-such-model");
    match client.model_is_loaded() {
        Err(Error::UnknownModel { available, .. }) => {
            let models = [
                "test-model",
                "plain-model",
                "splash-model",
                "huge-model",
                "test-embedder",
            ];
            assert_eq!(available, models);
        }
        other => panic!("expected UnknownModel, got {other:?}"),
    }
}

#[test]
fn lists_only_the_language_models() {
    // The fake also has an embedding model, which can't answer questions.
    let client = Client::new(&fake_lm_studio(), "test-model");
    let models = ["test-model", "plain-model", "splash-model", "huge-model"];
    assert_eq!(client.models().unwrap(), models);
}

#[test]
fn server_down() {
    // Nothing listens on port 1.
    let client = Client::new("127.0.0.1:1", "test-model");
    assert!(!client.server_is_up());
    assert!(matches!(
        client.chat("Say hello.", None),
        Err(Error::Network { .. })
    ));
}

/// Starts a server that answers like LM Studio and returns its address.
fn fake_lm_studio() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let (status, body) = answer(&read_request(&mut stream));
            let reply = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(reply.as_bytes()).unwrap();
        }
    });
    address
}

/// The status and body LM Studio would send for `request`.
fn answer(request: &str) -> (&'static str, &'static str) {
    if request.starts_with("GET /api/v1/models ") {
        (
            "200 OK",
            r#"{"models":[{"key":"test-model","type":"llm","loaded_instances":[],"max_context_length":32768},
                          {"key":"plain-model","type":"llm","loaded_instances":[]},
                          {"key":"splash-model","type":"llm","loaded_instances":[]},
                          {"key":"huge-model","type":"llm","loaded_instances":[]},
                          {"key":"test-embedder","type":"embedding","loaded_instances":[]}]}"#,
        )
    } else if request.starts_with("POST /api/v1/models/load ")
        && request.contains(r#""model":"plain-model""#)
        && request.contains(r#""speculative_draft_mtp":true"#)
    {
        (
            "400 Bad Request",
            r#"{"error":{"type":"model_load_failed","message":"MTP speculative decoding requires a GGUF model with a bundled supported MTP head."}}"#,
        )
    } else if request.starts_with("POST /api/v1/models/load ")
        && request.contains(r#""model":"splash-model""#)
        && request.contains(r#""speculative_draft_mtp":true"#)
    {
        (
            "500 Internal Server Error",
            r#"{"error":{"type":"model_load_failed","message":"Splash GGUF/MLX targets require DFlash with a selected draft model."}}"#,
        )
    } else if request.starts_with("POST /api/v1/models/load ")
        && request.contains(r#""model":"huge-model""#)
    {
        (
            "500 Internal Server Error",
            r#"{"error":{"type":"model_load_failed","message":"There is not enough memory."}}"#,
        )
    } else if request.starts_with("POST /api/v1/models/load ")
        && request.contains(r#""parallel":4"#)
        // test-model has an MTP draft head, so it must be loaded with it, and
        // with its full context.
        && (request.contains(r#""model":"plain-model""#)
            || request.contains(r#""model":"splash-model""#)
            || request.contains(r#""context_length":32768,"speculative_draft_mtp":true"#))
    {
        (
            "200 OK",
            r#"{"type":"llm","instance_id":"test-model","status":"loaded"}"#,
        )
    } else if request.contains("Write forever.") {
        // The server stopped the reply at max_tokens, partway through.
        (
            "200 OK",
            r#"{"choices":[{"message":{"content":"Once upon a"},"finish_reason":"length"}]}"#,
        )
    } else if request.starts_with("POST /v1/chat/completions ")
        && request.contains(r#""response_format":{"type":"json_object"}"#)
    {
        // The text is JSON inside a JSON string, hence the \"
        (
            "200 OK",
            r#"{"choices":[{"message":{"content":"{\"name\":\"Maria\",\"age\":41}"}}]}"#,
        )
    } else if request.starts_with("POST /v1/chat/completions ")
        && request.contains(r#""max_tokens":4096"#)
    {
        (
            "200 OK",
            r#"{"choices":[{"message":{"content":"Hello!"}}]}"#,
        )
    } else if request.starts_with("POST /api/v0/chat/completions ") {
        // LM Studio's own endpoint adds token counts and timings to the same reply.
        (
            "200 OK",
            r#"{"choices":[{"message":{"content":"Hello!",
                                         "reasoning_content":"They want a greeting."}}],
                "usage":{"prompt_tokens":20,"completion_tokens":10},
                "stats":{"time_to_first_token":0.5,"generation_time":0.25}}"#,
        )
    } else {
        ("400 Bad Request", r#"{"error":"unexpected request"}"#)
    }
}

/// Reads one request: the headers, then `Content-Length` bytes of body.
fn read_request(stream: &mut TcpStream) -> String {
    let mut data = Vec::new();
    let mut buffer = [0; 4096];
    loop {
        let n = stream.read(&mut buffer).unwrap();
        data.extend_from_slice(&buffer[..n]);
        let text = String::from_utf8_lossy(&data).into_owned();
        let complete = text.split_once("\r\n\r\n").is_some_and(|(head, body)| {
            let length = head
                .lines()
                .find_map(|line| line.strip_prefix("Content-Length: "))
                .and_then(|value| value.parse().ok())
                .unwrap_or(0);
            body.len() >= length
        });
        if complete || n == 0 {
            return text;
        }
    }
}
