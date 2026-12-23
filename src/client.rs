//! Sends a prompt to the model and returns the reply, and checks and loads
//! models in LM Studio.

use std::net::TcpStream;
use std::time::{Duration, Instant};

use crate::json::{self, Json, obj};
use crate::{Error, http};

/// Talks to one model on one server.
pub struct Client {
    /// Where the server listens. LM Studio uses `"localhost:1234"` by default.
    pub host: String,
    /// The model's name in LM Studio, such as `"nvidia/nemotron-3-nano-4b"`.
    pub model: String,
    /// The API token, if authentication is turned on in LM Studio.
    pub token: Option<String>,
    /// The most tokens a reply may have, counting any hidden reasoning. A
    /// longer reply is cut off and gives `Error::CutOff`. 4,096 by default.
    pub max_tokens: usize,
    /// How long to wait for a reply before giving up with `Error::Timeout`.
    /// 10 minutes by default.
    pub timeout: Duration,
}

/// A reply from `chat_full`: the text, the model's reasoning and the stats.
#[derive(Debug, Clone, PartialEq)]
pub struct Reply {
    /// What the model wrote.
    pub text: String,
    /// What the model thought before writing, for models that reason.
    /// LM Studio sends it apart from the text, as `reasoning_content`.
    pub reasoning: Option<String>,
    pub stats: Stats,
}

/// How long one reply took, and how many tokens it used.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stats {
    /// Seconds from sending the request to having the whole reply.
    pub seconds: f64,
    /// Tokens in the prompt. The model reads them all before it writes (prefill).
    pub prompt_tokens: i64,
    /// Seconds spent reading the prompt, until the first token of the reply.
    pub prefill_seconds: f64,
    /// Tokens the model wrote, counting any hidden reasoning (decode).
    pub answer_tokens: i64,
    /// Seconds spent writing them.
    pub decode_seconds: f64,
}

impl Client {
    /// A client for `model` on `host`, with no token, a 4,096-token cap on
    /// each reply and a 10-minute timeout.
    pub fn new(host: &str, model: &str) -> Self {
        Client {
            host: host.to_string(),
            model: model.to_string(),
            token: None,
            max_tokens: 4096,
            timeout: Duration::from_secs(600),
        }
    }

    /// Sends `prompt` to the model and returns what it wrote.
    ///
    /// `format` goes in the request's `response_format`. With a JSON Schema
    /// format, the server limits the reply to JSON that matches the schema.
    /// `None` lets the model write anything. Uses `/v1/chat/completions`,
    /// which other servers have too.
    pub fn chat(&self, prompt: &str, format: Option<&Json>) -> Result<String, Error> {
        let reply = self.send_chat("/v1/chat/completions", prompt, format)?;
        text_in(&reply)
    }

    /// Like `chat`, and also returns the model's reasoning, how long the reply
    /// took and how many tokens it used.
    ///
    /// Uses LM Studio's own chat endpoint, `/api/v0/chat/completions`, which
    /// reports the timings. Other servers don't have it.
    pub fn chat_full(&self, prompt: &str, format: Option<&Json>) -> Result<Reply, Error> {
        let started = Instant::now();
        let reply = self.send_chat("/api/v0/chat/completions", prompt, format)?;
        let seconds = started.elapsed().as_secs_f64();

        let stats = stats_in(&reply, seconds)
            .ok_or_else(|| Error::Reply("the reply has no usage or stats".into()))?;
        Ok(Reply {
            text: text_in(&reply)?,
            reasoning: reasoning_in(&reply),
            stats,
        })
    }

    /// Whether anything is listening on `host`.
    pub fn server_is_up(&self) -> bool {
        TcpStream::connect(&self.host).is_ok()
    }

    /// The names of the language models LM Studio has, such as `"nvidia/nemotron-3-nano-4b"`,
    /// in the order LM Studio lists them. Leaves out other kinds of model, such
    /// as embedding models, which can't answer questions. Needs LM Studio 0.4 or newer.
    pub fn models(&self) -> Result<Vec<String>, Error> {
        let list = self.model_list()?;
        let names = models_in(&list)
            .iter()
            .filter(|model| model.get("type").and_then(Json::as_str) == Some("llm"))
            .filter_map(model_key)
            .map(String::from)
            .collect();
        Ok(names)
    }

    /// Whether `model` is loaded in memory. Needs LM Studio 0.4 or newer.
    pub fn model_is_loaded(&self) -> Result<bool, Error> {
        let model = self.model_info()?;
        let instances = model
            .get("loaded_instances")
            .and_then(Json::as_array)
            .unwrap_or_default();
        Ok(!instances.is_empty())
    }

    /// Loads `model` into memory, with its full context and room to write
    /// `parallel` replies at the same time. The context is the most tokens the
    /// model can read and write at once. Large models can take a while.
    ///
    /// Turns on the model's MTP draft head, if it has one: it guesses the next
    /// tokens and the model checks them, so replies come faster and are just as
    /// good. LM Studio refuses MTP for a model without one, and for an engine
    /// that drafts with a separate model, such as Splash. Versions from before
    /// MTP refuse the setting. Then the model is loaded without it.
    pub fn load_model(&self, parallel: usize) -> Result<(), Error> {
        let full_context = self
            .model_info()?
            .get("max_context_length")
            .and_then(Json::as_i64);
        let load = |mtp: bool| {
            let mut request = vec![
                ("model", self.model.as_str().into()),
                ("parallel", parallel.into()),
            ];
            if let Some(context) = full_context {
                request.push(("context_length", context.into()));
            }
            if mtp {
                request.push(("speculative_draft_mtp", true.into()));
            }
            self.call("POST", "/api/v1/models/load", &obj(request).to_string())
        };
        match load(true) {
            Err(Error::Status { body, .. }) if is_about_drafting(&body) => load(false)?,
            result => result?,
        };
        Ok(())
    }

    /// LM Studio's list of the models it has, downloaded or loaded.
    fn model_list(&self) -> Result<Json, Error> {
        self.call("GET", "/api/v1/models", "")
    }

    /// What LM Studio's model list says about `model`.
    fn model_info(&self) -> Result<Json, Error> {
        let list = self.model_list()?;
        let models = models_in(&list);
        let found = models
            .iter()
            .find(|m| model_key(m) == Some(self.model.as_str()));
        match found {
            Some(model) => Ok(model.clone()),
            None => Err(Error::UnknownModel {
                name: self.model.clone(),
                available: models
                    .iter()
                    .filter_map(model_key)
                    .map(String::from)
                    .collect(),
            }),
        }
    }

    /// Sends a chat request to `path` and returns the whole reply.
    fn send_chat(&self, path: &str, prompt: &str, format: Option<&Json>) -> Result<Json, Error> {
        let message = obj([("role", "user".into()), ("content", prompt.into())]);
        let mut request = vec![
            ("model", self.model.as_str().into()),
            ("messages", vec![message].into()),
        ];
        if let Some(format) = format {
            request.push(("response_format", format.clone()));
        }
        request.push(("max_tokens", self.max_tokens.into()));
        let reply = self.call("POST", path, &obj(request).to_string())?;

        // The server stops a reply at max_tokens, and says so in finish_reason.
        let finish_reason = reply
            .get("choices")
            .and_then(Json::as_array)
            .and_then(|choices| choices.first())
            .and_then(|choice| choice.get("finish_reason"))
            .and_then(Json::as_str);
        if finish_reason == Some("length") {
            return Err(Error::CutOff {
                max_tokens: self.max_tokens,
            });
        }
        Ok(reply)
    }

    /// Sends one request to the server and parses the reply as JSON.
    fn call(&self, method: &str, path: &str, body: &str) -> Result<Json, Error> {
        let token = self.token.as_deref();
        let reply = http::send(&self.host, method, path, token, body, self.timeout)?;
        json::parse(&reply)
    }
}

/// The message in a chat reply, at choices[0].message.
fn message_in(reply: &Json) -> Option<&Json> {
    reply.get("choices")?.as_array()?.first()?.get("message")
}

/// What the model wrote, in the message's `content`.
fn text_in(reply: &Json) -> Result<String, Error> {
    message_in(reply)
        .and_then(|message| message.get("content"))
        .and_then(Json::as_str)
        .map(String::from)
        .ok_or_else(|| Error::Reply("the reply has no choices[0].message.content".into()))
}

/// The model's reasoning in a chat reply, if it reasoned.
fn reasoning_in(reply: &Json) -> Option<String> {
    let reasoning = message_in(reply)?.get("reasoning_content")?.as_str()?;
    (!reasoning.is_empty()).then(|| reasoning.to_string())
}

/// The token counts and timings in a reply from LM Studio's `/api/v0` chat endpoint.
fn stats_in(reply: &Json, seconds: f64) -> Option<Stats> {
    let usage = reply.get("usage")?;
    let stats = reply.get("stats")?;
    Some(Stats {
        seconds,
        prompt_tokens: usage.get("prompt_tokens")?.as_i64()?,
        prefill_seconds: stats.get("time_to_first_token")?.as_f64()?,
        answer_tokens: usage.get("completion_tokens")?.as_i64()?,
        decode_seconds: stats.get("generation_time")?.as_f64()?,
    })
}

/// Whether an error from LM Studio is about drafting: guessing the next tokens,
/// with an MTP draft head or with a separate draft model.
fn is_about_drafting(error: &str) -> bool {
    let error = error.to_lowercase();
    error.contains("mtp") || error.contains("draft")
}

/// The models in LM Studio's model list, or none if the list has no `models`.
fn models_in(list: &Json) -> &[Json] {
    list.get("models")
        .and_then(Json::as_array)
        .unwrap_or_default()
}

/// A model's name in LM Studio's model list.
fn model_key(model: &Json) -> Option<&str> {
    model.get("key")?.as_str()
}
