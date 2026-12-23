# rusticpie

A Rust client for a local LLM server such as LM Studio, with no dependencies.
It sends a prompt and returns the reply, and lists and loads LM Studio's models.

```rust
let client = Client::new("localhost:1234", "nvidia/nemotron-3-nano-4b");
let text = client.chat("In two sentences, what is a sourdough starter?", None)?;
```

`structured`, in `../rustcured-output`, uses it to ask for typed answers.

## Requirements

- Rust 1.94 or newer. `rust-toolchain.toml` pins 1.94.0 for rustup.
- [LM Studio](https://lmstudio.ai) 0.4 or newer, with a model downloaded.
  `chat` also works with any server that offers the OpenAI
  `/v1/chat/completions` API.

## Run

Start LM Studio's server (Developer tab, or `lms server start`). It listens on
`localhost:1234`. The example asks `nvidia/nemotron-3-nano-4b`. For another
model, change the name in `examples/chat.rs`. Then:

```
cargo run --example chat
```

## Client

`Client::new(host, model)` sets these public fields:

| Field        | Default    | Meaning                                              |
|--------------|------------|------------------------------------------------------|
| `token`      | none       | sent as a bearer token, if LM Studio requires one    |
| `max_tokens` | 4,096      | the most tokens per reply, counting hidden reasoning |
| `timeout`    | 10 minutes | the longest wait for each read or write              |

| Method                      | Does                                                                                                                            |
|-----------------------------|---------------------------------------------------------------------------------------------------------------------------------|
| `chat(prompt, format)`      | sends `prompt` to `/v1/chat/completions` and returns the text. A `format` goes in the request's `response_format`               |
| `chat_full(prompt, format)` | the same through LM Studio's `/api/v0/chat/completions`. Returns a `Reply`: the `text`, the model's `reasoning` and the `stats` |
| `server_is_up()`            | whether anything listens on `host`                                                                                              |
| `models()`                  | LM Studio's language models (`GET /api/v1/models`)                                                                              |
| `model_is_loaded()`         | whether the client's model is loaded                                                                                            |
| `load_model(parallel)`      | loads it (`POST /api/v1/models/load`) with its full context, room for `parallel` replies at once, and its MTP draft head if any |

`models`, `model_is_loaded` and `load_model` need LM Studio 0.4 or newer. If LM
Studio refuses MTP, `load_model` loads the model without it. That happens with a
model that has no draft head, and with an engine that uses a separate draft
model, such as Splash.

## Stats

| Field             | Meaning                               | From the reply              |
|-------------------|---------------------------------------|-----------------------------|
| `seconds`         | from sending the request to the reply | measured by the client      |
| `prompt_tokens`   | tokens in the prompt                  | `usage.prompt_tokens`       |
| `prefill_seconds` | time spent reading the prompt         | `stats.time_to_first_token` |
| `answer_tokens`   | tokens written, counting reasoning    | `usage.completion_tokens`   |
| `decode_seconds`  | time spent writing them               | `stats.generation_time`     |

## Errors

| `Error` variant | Meaning                                                         |
|-----------------|-----------------------------------------------------------------|
| `Network`       | connecting, sending or reading failed                           |
| `Timeout`       | a read or write waited longer than `timeout`                    |
| `CutOff`        | the reply reached `max_tokens` (`finish_reason` is `"length"`)  |
| `Status`        | the server replied with a status outside 200 to 299             |
| `Json`          | text that should be JSON could not be parsed                    |
| `Reply`         | the reply is missing a part                                     |
| `UnknownModel`  | LM Studio has no model with that name. It lists the ones it has |

## Reading order

After `lib.rs`, which lists the modules, each file uses only the standard
library and the files before it.

| Step | File                   | Lines | What it has                                                                                     |
|-----:|------------------------|------:|-------------------------------------------------------------------------------------------------|
|    1 | `Cargo.toml`           |     7 | the name, edition and minimum Rust version. No dependencies                                     |
|    2 | `src/lib.rs`           |    20 | the modules, and the names other code uses                                                      |
|    3 | `src/error.rs`         |    46 | the `Error` enum, and a message for each kind of problem                                        |
|    4 | `src/json.rs`          |   406 | the `Json` value, `obj`, readers such as `get` and `as_str`, the printer and a parser           |
|    5 | `src/http.rs`          |    76 | private. `send` writes one HTTP/1.0 request, reads the whole reply and checks the status        |
|    6 | `src/client.rs`        |   269 | `Client`: `chat` and `chat_full` call `send_chat`, which calls `call`. Then the model functions |
|    7 | `examples/chat.rs`     |    22 | a complete program                                                                              |
|    8 | `tests/fake_server.rs` |   262 | the tests, then the fake LM Studio they run against                                             |

## Tests

`cargo test` needs no model or server. The tests use a fake LM Studio.

## Limits

- Plain HTTP only. HTTPS would need a TLS library.
- No streaming: each reply arrives whole.
- One user message per request.

## License

MIT, copyright 2026 inkybubble. See [LICENSE](LICENSE).
