//! A JSON value: build it, read it, print it and parse it.

use std::fmt;

use crate::Error;

/// Any JSON value.
///
/// An object is a list of `(key, value)` pairs, which keeps the keys in the
/// order they were written. Schemas rely on this: models fill in fields in order.
#[derive(Debug, Clone, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Number(f64),
    String(String),
    Array(Vec<Json>),
    Object(Vec<(String, Json)>),
}

/// Builds an object: `obj([("name", "Maria".into()), ("age", 41.0.into())])`.
///
/// The keys can be `&str` or `String`.
pub fn obj<K: Into<String>>(fields: impl IntoIterator<Item = (K, Json)>) -> Json {
    let fields = fields.into_iter().map(|(key, value)| (key.into(), value));
    Json::Object(fields.collect())
}

impl Json {
    /// The value under `key`, if this is an object with that key.
    pub fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Object(fields) => fields.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Json::String(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Json::Number(n) => Some(*n),
            _ => None,
        }
    }

    /// The number, if it is whole and fits an `i64`.
    pub fn as_i64(&self) -> Option<i64> {
        // Every number is stored as an f64. It fits an i64 if it converts there and back unchanged.
        let number = self.as_f64()?;
        let whole = number as i64;
        (whole as f64 == number).then_some(whole)
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Json::Bool(b) => Some(*b),
            _ => None,
        }
    }

    pub fn as_array(&self) -> Option<&[Json]> {
        match self {
            Json::Array(items) => Some(items),
            _ => None,
        }
    }
}

impl From<&str> for Json {
    fn from(s: &str) -> Self {
        Json::String(s.to_string())
    }
}

impl From<String> for Json {
    fn from(s: String) -> Self {
        Json::String(s)
    }
}

impl From<f64> for Json {
    fn from(n: f64) -> Self {
        Json::Number(n)
    }
}

// `Json` stores every number as an f64, which holds whole numbers exactly up to 2^53.
impl From<i64> for Json {
    fn from(n: i64) -> Self {
        Json::Number(n as f64)
    }
}

impl From<usize> for Json {
    fn from(n: usize) -> Self {
        Json::Number(n as f64)
    }
}

impl From<bool> for Json {
    fn from(b: bool) -> Self {
        Json::Bool(b)
    }
}

impl From<Vec<Json>> for Json {
    fn from(items: Vec<Json>) -> Self {
        Json::Array(items)
    }
}

/// Prints compact JSON text, so `value.to_string()` gives JSON.
impl fmt::Display for Json {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Json::Bool(b) => write!(f, "{b}"),
            Json::Number(n) if n.is_finite() => write!(f, "{n}"),
            // JSON has no NaN or infinity, so those print as null.
            Json::Null | Json::Number(_) => f.write_str("null"),
            Json::String(s) => write_string(f, s),
            Json::Array(items) => write_list(f, '[', ']', items, |f, item| write!(f, "{item}")),
            Json::Object(fields) => write_list(f, '{', '}', fields, |f, (key, value)| {
                write_string(f, key)?;
                write!(f, ":{value}")
            }),
        }
    }
}

/// Writes `open`, the items separated by commas, then `close`.
fn write_list<T>(
    f: &mut fmt::Formatter,
    open: char,
    close: char,
    items: &[T],
    mut write_item: impl FnMut(&mut fmt::Formatter, &T) -> fmt::Result,
) -> fmt::Result {
    write!(f, "{open}")?;
    for (i, item) in items.iter().enumerate() {
        if i > 0 {
            f.write_str(",")?;
        }
        write_item(f, item)?;
    }
    write!(f, "{close}")
}

fn write_string(f: &mut fmt::Formatter, s: &str) -> fmt::Result {
    f.write_str("\"")?;
    for c in s.chars() {
        match c {
            '"' => f.write_str("\\\"")?,
            '\\' => f.write_str("\\\\")?,
            '\n' => f.write_str("\\n")?,
            '\r' => f.write_str("\\r")?,
            '\t' => f.write_str("\\t")?,
            c if (c as u32) < 0x20 => write!(f, "\\u{:04x}", c as u32)?,
            c => write!(f, "{c}")?,
        }
    }
    f.write_str("\"")
}

/// Parses JSON text into a [`Json`] value.
pub fn parse(text: &str) -> Result<Json, Error> {
    let mut parser = Parser {
        bytes: text.as_bytes(),
        pos: 0,
    };
    let value = parser.value()?;
    parser.skip_whitespace();
    if parser.pos < parser.bytes.len() {
        return Err(parser.error("unexpected text after the value"));
    }
    Ok(value)
}

/// Reads JSON one byte at a time. Each kind of value has its own method,
/// and `value` picks the method from the first byte.
struct Parser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl Parser<'_> {
    fn value(&mut self) -> Result<Json, Error> {
        self.skip_whitespace();
        match self.peek() {
            Some(b'{') => self.object(),
            Some(b'[') => self.array(),
            Some(b'"') => Ok(Json::String(self.string()?)),
            Some(b't') => self.literal("true", Json::Bool(true)),
            Some(b'f') => self.literal("false", Json::Bool(false)),
            Some(b'n') => self.literal("null", Json::Null),
            Some(b'-' | b'0'..=b'9') => self.number(),
            _ => Err(self.error("expected a value")),
        }
    }

    fn array(&mut self) -> Result<Json, Error> {
        let mut items = Vec::new();
        self.list(b'[', b']', |parser| {
            items.push(parser.value()?);
            Ok(())
        })?;
        Ok(Json::Array(items))
    }

    fn object(&mut self) -> Result<Json, Error> {
        let mut fields = Vec::new();
        self.list(b'{', b'}', |parser| {
            parser.skip_whitespace();
            let key = parser.string()?;
            parser.skip_whitespace();
            parser.expect(b':')?;
            fields.push((key, parser.value()?));
            Ok(())
        })?;
        Ok(Json::Object(fields))
    }

    /// Reads `open`, items separated by commas, then `close`.
    /// `item` reads one item each time it is called.
    fn list(
        &mut self,
        open: u8,
        close: u8,
        mut item: impl FnMut(&mut Self) -> Result<(), Error>,
    ) -> Result<(), Error> {
        self.expect(open)?;
        self.skip_whitespace();
        if self.peek() == Some(close) {
            self.pos += 1;
            return Ok(());
        }
        loop {
            item(self)?;
            self.skip_whitespace();
            match self.next_byte() {
                Some(b',') => {}
                Some(byte) if byte == close => return Ok(()),
                _ => return Err(self.error(&format!("expected ',' or '{}'", close as char))),
            }
        }
    }

    fn string(&mut self) -> Result<String, Error> {
        self.expect(b'"')?;
        let mut out = Vec::new();
        loop {
            match self.next_byte() {
                Some(b'"') => break,
                Some(b'\\') => {
                    let c = match self.next_byte() {
                        Some(b'"') => '"',
                        Some(b'\\') => '\\',
                        Some(b'/') => '/',
                        Some(b'b') => '\u{8}',
                        Some(b'f') => '\u{c}',
                        Some(b'n') => '\n',
                        Some(b'r') => '\r',
                        Some(b't') => '\t',
                        Some(b'u') => self.unicode_escape()?,
                        _ => return Err(self.error("invalid escape")),
                    };
                    out.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
                }
                Some(byte) => out.push(byte),
                None => return Err(self.error("unterminated string")),
            }
        }
        // The input is valid UTF-8 and is only cut at ASCII bytes, so this succeeds.
        String::from_utf8(out).map_err(|_| self.error("invalid UTF-8"))
    }

    /// Reads the `XXXX` of `\uXXXX`. Characters past U+FFFF, such as emoji,
    /// are written as two of these in a row (a surrogate pair).
    fn unicode_escape(&mut self) -> Result<char, Error> {
        let first = self.hex4()?;
        let code = if (0xD800..0xDC00).contains(&first) {
            if self.next_byte() != Some(b'\\') || self.next_byte() != Some(b'u') {
                return Err(self.error("unpaired surrogate"));
            }
            let second = self.hex4()?;
            if !(0xDC00..0xE000).contains(&second) {
                return Err(self.error("unpaired surrogate"));
            }
            0x10000 + ((first - 0xD800) << 10) + (second - 0xDC00)
        } else {
            first
        };
        char::from_u32(code).ok_or_else(|| self.error("invalid \\u escape"))
    }

    fn hex4(&mut self) -> Result<u32, Error> {
        let bytes = self.bytes;
        let digits = bytes
            .get(self.pos..self.pos + 4)
            .ok_or_else(|| self.error("short \\u escape"))?;
        let code = digits
            .iter()
            .try_fold(0, |code, &b| Some(code * 16 + char::from(b).to_digit(16)?));
        self.pos += 4;
        code.ok_or_else(|| self.error("bad \\u escape"))
    }

    fn number(&mut self) -> Result<Json, Error> {
        let start = self.pos;
        while let Some(b'0'..=b'9' | b'-' | b'+' | b'.' | b'e' | b'E') = self.peek() {
            self.pos += 1;
        }
        let text = std::str::from_utf8(&self.bytes[start..self.pos]).unwrap_or_default();
        text.parse()
            .map(Json::Number)
            .map_err(|_| self.error("invalid number"))
    }

    fn literal(&mut self, word: &str, value: Json) -> Result<Json, Error> {
        if self.bytes[self.pos..].starts_with(word.as_bytes()) {
            self.pos += word.len();
            Ok(value)
        } else {
            Err(self.error("invalid literal"))
        }
    }

    fn skip_whitespace(&mut self) {
        while let Some(b' ' | b'\n' | b'\r' | b'\t') = self.peek() {
            self.pos += 1;
        }
    }

    fn expect(&mut self, byte: u8) -> Result<(), Error> {
        if self.next_byte() == Some(byte) {
            Ok(())
        } else {
            Err(self.error(&format!("expected '{}'", byte as char)))
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn next_byte(&mut self) -> Option<u8> {
        let byte = self.peek()?;
        self.pos += 1;
        Some(byte)
    }

    fn error(&self, message: &str) -> Error {
        Error::Json(format!("JSON error at byte {}: {message}", self.pos))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let text = r#"{"name":"Maria","age":41,"tags":["math","code"],"ok":true,"none":null}"#;
        assert_eq!(parse(text).unwrap().to_string(), text);
    }

    #[test]
    fn whitespace_and_nesting() {
        let value = parse(" { \"a\" : [ 1.5 , { \"b\" : -2e3 } ] , \"c\" : [ ] } ").unwrap();
        assert_eq!(value.to_string(), r#"{"a":[1.5,{"b":-2000}],"c":[]}"#);
    }

    #[test]
    fn escapes() {
        let value = parse(r#""line\nbreak \"quoted\" \u00e9 \ud834\udd1e""#).unwrap();
        assert_eq!(value.as_str(), Some("line\nbreak \"quoted\" é 𝄞"));
        assert_eq!(value.to_string(), r#""line\nbreak \"quoted\" é 𝄞""#);
    }

    #[test]
    fn whole_numbers() {
        assert_eq!(parse("41").unwrap().as_i64(), Some(41));
        assert_eq!(parse("-2e3").unwrap().as_i64(), Some(-2000));
        assert_eq!(parse("4.5").unwrap().as_i64(), None);
        assert_eq!(parse(r#""41""#).unwrap().as_i64(), None);
    }

    #[test]
    fn errors() {
        for bad in [
            r#"{"a":}"#,
            "[1,2",
            "[1,]",
            "true false",
            r#""\ud834""#,
            r#""\u12""#,
        ] {
            assert!(parse(bad).is_err(), "{bad} should not parse");
        }
    }
}
