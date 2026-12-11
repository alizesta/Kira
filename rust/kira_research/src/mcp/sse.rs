//! Server-Sent-Events decoding for the MCP streamable-HTTP transport (pure, no I/O).
//!
//! An HTTP MCP server may answer a POST with `text/event-stream`. The adapter feeds body chunks
//! to [`SseDecoder`]; every complete event's `data` is a JSON-RPC message that goes through
//! `protocol::classify` / `response_result` like a stdio line. Total size and event size are
//! bounded, so a server cannot make the client buffer without limit.
use crate::mcp::protocol::{McpError, MAX_LINE};
use serde_json::Value;

/// Upper bound for everything one response may carry.
pub const MAX_STREAM: usize = 16 * 1024 * 1024;

#[derive(Default)]
pub struct SseDecoder {
    buf: Vec<u8>,
    data: Vec<u8>,
    has_data: bool,
    total: usize,
}

fn err<T>(m: &str) -> Result<T, McpError> {
    Err(McpError(m.to_owned()))
}

impl SseDecoder {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a body chunk; returns the JSON objects of the events completed by it. Event data
    /// that is not a JSON object is dropped (comments, keep-alives, logs).
    pub fn feed(&mut self, chunk: &[u8]) -> Result<Vec<Value>, McpError> {
        self.total += chunk.len();
        if self.total > MAX_STREAM {
            return err("event stream too large");
        }
        self.buf.extend_from_slice(chunk);
        let mut out = Vec::new();
        while let Some(pos) = self.buf.iter().position(|b| *b == b'\n') {
            let mut line: Vec<u8> = self.buf.drain(..=pos).collect();
            line.pop();
            if line.last() == Some(&b'\r') {
                line.pop();
            }
            self.line(&line, &mut out)?;
        }
        if self.buf.len() > MAX_LINE {
            return err("event line too long");
        }
        Ok(out)
    }

    fn line(&mut self, line: &[u8], out: &mut Vec<Value>) -> Result<(), McpError> {
        if line.is_empty() {
            if self.has_data {
                let text = String::from_utf8_lossy(&self.data).into_owned();
                if let Ok(v) = serde_json::from_str::<Value>(&text) {
                    if v.is_object() {
                        out.push(v);
                    }
                }
            }
            self.data.clear();
            self.has_data = false;
            return Ok(());
        }
        let Some(rest) = line.strip_prefix(b"data:") else {
            return Ok(()); // event:, id:, retry:, comments
        };
        let rest = rest.strip_prefix(b" ").unwrap_or(rest);
        if self.has_data {
            self.data.push(b'\n');
        }
        if self.data.len() + rest.len() > MAX_LINE {
            return err("event too large");
        }
        self.data.extend_from_slice(rest);
        self.has_data = true;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_split_across_chunks_decode_once() {
        let mut d = SseDecoder::new();
        assert!(d
            .feed(b"event: message\r\ndata: {\"a\":")
            .unwrap()
            .is_empty());
        let got = d
            .feed(b"1}\r\n\r\n: keep-alive\n\ndata: not json\n\n")
            .unwrap();
        assert_eq!(got.len(), 1);
        assert_eq!(got[0]["a"], 1);
    }

    #[test]
    fn multi_line_data_is_joined_with_newline() {
        let mut d = SseDecoder::new();
        let got = d.feed(b"data: {\"a\":\ndata: 2}\n\n").unwrap();
        assert_eq!(got[0]["a"], 2);
    }

    #[test]
    fn non_objects_and_unfinished_events_are_ignored() {
        let mut d = SseDecoder::new();
        assert!(d.feed(b"data: [1]\n\ndata: {\"a\":1}").unwrap().is_empty());
    }

    #[test]
    fn size_limits_hold() {
        let mut d = SseDecoder::new();
        assert!(d.feed(&vec![b'x'; MAX_LINE + 2]).is_err());
        let mut d = SseDecoder::new();
        let mut line = b"data: ".to_vec();
        line.extend(vec![b'y'; MAX_LINE + 1]);
        line.push(b'\n');
        assert!(d.feed(&line).is_err());
        let mut d = SseDecoder::new();
        let chunk = vec![b'z'; 1 << 20];
        let failed = (0..20).any(|_| d.feed(&chunk).is_err());
        assert!(failed);
    }
}
