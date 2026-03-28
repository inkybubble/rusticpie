//! Asks a local model a question, then prints the reply and how long it took.
//!
//!     cargo run --example chat

use rusticpie::{Client, Error};

fn main() -> Result<(), Error> {
    let client = Client::new("localhost:1234", "nvidia/nemotron-3-nano-4b");
    let reply = client.chat_full("In two sentences, what is a sourdough starter?", None)?;

    println!("{}\n", reply.text);
    let stats = reply.stats;
    println!(
        "Read {} tokens in {:.1}s, wrote {} in {:.1}s, {:.1}s in all.",
        stats.prompt_tokens,
        stats.prefill_seconds,
        stats.answer_tokens,
        stats.decode_seconds,
        stats.seconds,
    );
    Ok(())
}
