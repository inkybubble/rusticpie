//! Sends one HTTP request to a server on your machine or network.
//!
//! Plain HTTP only: HTTPS needs a TLS library, and this crate has no dependencies.

use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::time::Duration;

use crate::Error;

/// Sends one request and returns the body of the reply.
///
/// `body` is JSON text, or `""` for no body. A `token` is sent as a bearer token.
/// Sending or reading that takes longer than `timeout` gives `Error::Timeout`.
pub fn send(
    host: &str,
    method: &str,
    path: &str,
    token: Option<&str>,
    body: &str,
    timeout: Duration,
) -> Result<String, Error> {
    let network_error = |error: io::Error| match error.kind() {
        // A read or write that waits past the timeout fails with one of these.
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut => Error::Timeout {
            host: host.to_string(),
            after: timeout,
        },
        _ => Error::Network {
            host: host.to_string(),
            error,
        },
    };

    // With HTTP/1.0 the server sends the whole reply and then closes the
    // connection, so one read_to_string reads all of it.
    let auth = token.map(|token| format!("Authorization: Bearer {token}\r\n"));
    let request = format!(
        "{method} {path} HTTP/1.0\r\n\
         Host: {host}\r\n\
         {auth}\
         Content-Type: application/json\r\n\
         Content-Length: {length}\r\n\
         \r\n\
         {body}",
        auth = auth.unwrap_or_default(),
        length = body.len(),
    );

    let mut stream = TcpStream::connect(host).map_err(network_error)?;
    stream
        .set_read_timeout(Some(timeout))
        .map_err(network_error)?;
    stream
        .set_write_timeout(Some(timeout))
        .map_err(network_error)?;
    stream
        .write_all(request.as_bytes())
        .map_err(network_error)?;
    let mut reply = String::new();
    stream.read_to_string(&mut reply).map_err(network_error)?;

    // A reply is a status line, headers, a blank line, then the body.
    let (head, body) = reply
        .split_once("\r\n\r\n")
        .ok_or_else(|| Error::Reply("the HTTP reply has no blank line after its headers".into()))?;
    let status_line = head.lines().next().unwrap_or_default(); // "HTTP/1.1 200 OK"
    let status = status_line.split(' ').nth(1).unwrap_or_default(); // "200"
    if !status.starts_with('2') {
        return Err(Error::Status {
            line: status_line.to_string(),
            body: body.to_string(),
        });
    }
    Ok(body.to_string())
}
