use std::collections::HashMap;

/// Maximum buffer size before clearing (1MB)
const MAX_BUFFER_SIZE: usize = 1_048_576;

/// One server-sent event: its `event:` name, if it had one, and its `data:` lines joined by `\n`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SseEvent {
    pub event: Option<String>,
    pub data: String,
}

/// Simple SSE event parser that accumulates lines until a blank line, then yields the event.
/// This follows the SSE spec: multiple `data:` lines per event are joined by `\n`.
/// Uses Vec<u8> buffer to handle split UTF-8 characters safely.
pub struct SseEventParser {
    buf: Vec<u8>,
    // The current event's `event:` name and `data:` lines, until a blank line.
    cur_event: Option<String>,
    cur_data_lines: Vec<String>,
}

/// A line without its line ending (`\n` or `\r\n`).
fn trim_line_ending(line: &[u8]) -> &[u8] {
    let line = line.strip_suffix(b"\n").unwrap_or(line);
    line.strip_suffix(b"\r").unwrap_or(line)
}

/// The value of an SSE field, after its `name:` prefix.
fn field_value(value: &[u8]) -> String {
    // from_utf8_lossy is safe here because we are at line boundaries
    // (assuming SSE lines are valid UTF-8, which they should be)
    String::from_utf8_lossy(value).trim_start().to_string()
}

impl SseEventParser {
    pub fn new() -> Self {
        Self {
            buf: Vec::with_capacity(16 * 1024),
            cur_event: None,
            cur_data_lines: Vec::with_capacity(4),
        }
    }

    /// The current event, if it has data, and start the next one.
    fn take_event(&mut self) -> Option<SseEvent> {
        let event = self.cur_event.take();
        if self.cur_data_lines.is_empty() {
            return None;
        }
        let data = self.cur_data_lines.join("\n");
        self.cur_data_lines.clear();
        Some(SseEvent { event, data })
    }

    /// Handle one non-blank line, without its line ending.
    fn push_line(&mut self, line: &[u8], out: &mut Vec<SseEvent>) {
        if let Some(value) = line.strip_prefix(b"data:") {
            self.cur_data_lines.push(field_value(value));
        } else if let Some(value) = line.strip_prefix(b"event:") {
            self.cur_event = Some(field_value(value));
        } else if line.trim_ascii_start().starts_with(b"{") {
            // The Chutes API reports a failure after the stream started as a bare JSON
            // object on its own line, with no `data:` prefix, at the end of the stream. An
            // event still waiting for its blank line is complete at this point.
            out.extend(self.take_event());
            out.push(SseEvent {
                event: None,
                data: String::from_utf8_lossy(line).trim().to_string(),
            });
        }
        // Other lines (`id:`, `retry:`, comments) are ignored.
    }

    /// Feed bytes and extract zero or more complete SSE events.
    pub fn push_and_drain_events(&mut self, chunk: &[u8]) -> Vec<SseEvent> {
        // Check buffer size limit to prevent unbounded growth
        if self.buf.len() + chunk.len() > MAX_BUFFER_SIZE {
            log::warn!(
                "⚠️  SSE buffer exceeded {}MB limit (current: {} bytes, incoming: {} bytes). Clearing buffer to prevent memory exhaustion.",
                MAX_BUFFER_SIZE / 1_048_576,
                self.buf.len(),
                chunk.len()
            );
            // Clear buffer and start fresh with new chunk
            self.buf.clear();
            self.cur_event = None;
            self.cur_data_lines.clear();
        }

        self.buf.extend_from_slice(chunk);
        let mut out = Vec::new();

        // Find next newline
        while let Some(pos) = self.buf.iter().position(|&b| b == b'\n') {
            // Take the line including the newline
            let line_bytes: Vec<u8> = self.buf.drain(..=pos).collect();
            let line = trim_line_ending(&line_bytes);

            // Blank line => event terminator
            if line.is_empty() {
                out.extend(self.take_event());
            } else {
                self.push_line(line, &mut out);
            }
        }

        out
    }

    /// Flush at end-of-stream: the last line without a line ending, and an event without its
    /// final blank line.
    pub fn flush(mut self) -> Vec<SseEvent> {
        let mut out = Vec::new();
        let line_bytes = std::mem::take(&mut self.buf);
        let line = trim_line_ending(&line_bytes);
        if !line.is_empty() {
            self.push_line(line, &mut out);
        }
        out.extend(self.take_event());
        out
    }
}

#[derive(Clone)]
pub struct ToolBuf {
    pub block_index: i32,
    pub id: Option<String>,
    pub name: Option<String>,
    pub pending_args: String,
    pub has_sent_start: bool,
}

pub type ToolsMap = HashMap<usize, ToolBuf>;

#[cfg(test)]
mod tests {
    use super::*;

    fn data(events: Vec<SseEvent>) -> Vec<String> {
        events.into_iter().map(|event| event.data).collect()
    }

    // ============================================================================
    // SseEventParser tests
    // ============================================================================

    #[test]
    fn test_sse_parser_single_event() {
        let mut parser = SseEventParser::new();
        let events = parser.push_and_drain_events(b"data: hello\n\n");

        assert_eq!(events.len(), 1);
        assert_eq!(events[0].data, "hello");
    }

    #[test]
    fn test_sse_parser_multiple_events() {
        let mut parser = SseEventParser::new();
        let events = parser.push_and_drain_events(b"data: first\n\ndata: second\n\n");

        assert_eq!(events.len(), 2);
        assert_eq!(events[0].data, "first");
        assert_eq!(events[1].data, "second");
    }

    #[test]
    fn test_sse_parser_multiline_data() {
        let mut parser = SseEventParser::new();
        let events = parser.push_and_drain_events(b"data: line1\ndata: line2\n\n");

        assert_eq!(events.len(), 1);
        assert_eq!(events[0].data, "line1\nline2");
    }

    #[test]
    fn test_sse_parser_incomplete_event() {
        let mut parser = SseEventParser::new();

        // First chunk - incomplete
        let events1 = parser.push_and_drain_events(b"data: incomplete");
        assert_eq!(events1.len(), 0);

        // Second chunk - completion
        let events2 = parser.push_and_drain_events(b"\n\n");
        assert_eq!(events2.len(), 1);
        assert_eq!(events2[0].data, "incomplete");
    }

    #[test]
    fn test_sse_parser_split_across_chunks() {
        let mut parser = SseEventParser::new();

        let events1 = parser.push_and_drain_events(b"data: ");
        assert_eq!(events1.len(), 0);

        let events2 = parser.push_and_drain_events(b"hello");
        assert_eq!(events2.len(), 0);

        let events3 = parser.push_and_drain_events(b"\n\n");
        assert_eq!(events3.len(), 1);
        assert_eq!(events3[0].data, "hello");
    }

    #[test]
    fn test_sse_parser_ignores_non_data_lines() {
        let mut parser = SseEventParser::new();
        let events = parser.push_and_drain_events(b"event: message\nid: 123\ndata: payload\n\n");

        assert_eq!(events.len(), 1);
        assert_eq!(events[0].data, "payload");
    }

    #[test]
    fn test_sse_parser_empty_data() {
        let mut parser = SseEventParser::new();
        let events = parser.push_and_drain_events(b"data: \n\n");

        assert_eq!(events.len(), 1);
        assert_eq!(events[0].data, "");
    }

    #[test]
    fn test_sse_parser_multiple_blank_lines() {
        let mut parser = SseEventParser::new();
        let events = parser.push_and_drain_events(b"data: test\n\n\n\ndata: next\n\n");

        assert_eq!(events.len(), 2);
        assert_eq!(events[0].data, "test");
        assert_eq!(events[1].data, "next");
    }

    #[test]
    fn test_sse_parser_carriage_return() {
        let mut parser = SseEventParser::new();
        let events = parser.push_and_drain_events(b"data: test\r\n\r\n");

        assert_eq!(events.len(), 1);
        assert_eq!(events[0].data, "test");
    }

    #[test]
    fn test_sse_parser_done_message() {
        let mut parser = SseEventParser::new();
        let events = parser.push_and_drain_events(b"data: [DONE]\n\n");

        assert_eq!(events.len(), 1);
        assert_eq!(events[0].data, "[DONE]");
    }

    #[test]
    fn test_sse_parser_json_payload() {
        let mut parser = SseEventParser::new();
        let events = parser.push_and_drain_events(b"data: {\"key\":\"value\"}\n\n");

        assert_eq!(events.len(), 1);
        assert_eq!(events[0].data, r#"{"key":"value"}"#);
    }

    #[test]
    fn test_sse_parser_whitespace_in_data() {
        let mut parser = SseEventParser::new();
        let events = parser.push_and_drain_events(b"data:   spaced content  \n\n");

        assert_eq!(events.len(), 1);
        // Leading space after colon is stripped
        assert_eq!(events[0].data, "spaced content  ");
    }

    #[test]
    fn test_sse_parser_empty_input() {
        let mut parser = SseEventParser::new();
        let events = parser.push_and_drain_events(b"");

        assert_eq!(events.len(), 0);
    }

    #[test]
    fn test_sse_parser_flush_with_incomplete_line() {
        let mut parser = SseEventParser::new();
        // Push data with newline but no blank terminator
        let _ = parser.push_and_drain_events(b"data: incomplete\n");

        // flush() consumes the parser and returns accumulated data lines
        let flushed = parser.flush();
        // The "data: incomplete\n" was parsed, data line was accumulated
        assert_eq!(data(flushed), vec!["incomplete"]);
    }

    #[test]
    fn test_sse_parser_flush_with_partial_line() {
        let mut parser = SseEventParser::new();
        // Push incomplete data (no newline at all)
        let _ = parser.push_and_drain_events(b"data: partial");

        // flush() handles the remaining bytes
        let flushed = parser.flush();
        assert_eq!(data(flushed), vec!["partial"]);
    }

    #[test]
    fn test_sse_parser_flush_empty() {
        let parser = SseEventParser::new();

        let flushed = parser.flush();
        assert!(flushed.is_empty());
    }

    #[test]
    fn test_sse_parser_flush_after_complete_event() {
        let mut parser = SseEventParser::new();
        let _events = parser.push_and_drain_events(b"data: complete\n\n");

        let flushed = parser.flush();
        assert!(flushed.is_empty());
    }

    #[test]
    fn test_sse_parser_large_chunk() {
        let mut parser = SseEventParser::new();

        // Create a large but valid event
        let large_data = "x".repeat(1000);
        let input = format!("data: {}\n\n", large_data);

        let events = parser.push_and_drain_events(input.as_bytes());
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].data.len(), 1000);
    }

    #[test]
    fn test_sse_parser_buffer_limit_exceeded() {
        let mut parser = SseEventParser::new();

        // Create a chunk that exceeds MAX_BUFFER_SIZE (1MB)
        let huge_data = vec![b'x'; MAX_BUFFER_SIZE + 1000];

        // This should trigger the buffer clear warning
        let events = parser.push_and_drain_events(&huge_data);

        // Buffer should be cleared and start fresh
        // Since there's no newline, no events returned
        assert_eq!(events.len(), 0);
    }

    #[test]
    fn test_sse_parser_real_world_openai_chunk() {
        let mut parser = SseEventParser::new();
        let chunk = b"data: {\"id\":\"chatcmpl-123\",\"object\":\"chat.completion.chunk\",\"choices\":[{\"delta\":{\"content\":\"Hello\"},\"index\":0}]}\n\n";

        let events = parser.push_and_drain_events(chunk);
        assert_eq!(events.len(), 1);
        assert!(events[0].data.contains("chatcmpl-123"));
        assert!(events[0].data.contains("Hello"));
    }

    #[test]
    fn test_sse_parser_real_world_anthropic_chunk() {
        let mut parser = SseEventParser::new();
        let chunk = b"data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"Hello\"}}\n\n";

        let events = parser.push_and_drain_events(chunk);
        assert_eq!(events.len(), 1);
        assert!(events[0].data.contains("content_block_delta"));
        assert!(events[0].data.contains("Hello"));
    }

    #[test]
    fn test_sse_parser_utf8_content() {
        let mut parser = SseEventParser::new();
        let events = parser.push_and_drain_events("data: Hello 世界 🌍\n\n".as_bytes());

        assert_eq!(events.len(), 1);
        assert_eq!(events[0].data, "Hello 世界 🌍");
    }

    #[test]
    fn test_sse_parser_sequential_events_no_gap() {
        let mut parser = SseEventParser::new();

        // Three events with no gap between terminating blank line and next event
        let input = b"data: first\n\ndata: second\n\ndata: third\n\n";
        let events = parser.push_and_drain_events(input);

        assert_eq!(events.len(), 3);
        assert_eq!(events[0].data, "first");
        assert_eq!(events[1].data, "second");
        assert_eq!(events[2].data, "third");
    }

    #[test]
    fn test_sse_parser_split_utf8_character() {
        let mut parser = SseEventParser::new();

        // Euro symbol '€' is 3 bytes: [226, 130, 172]
        let euro = "€";

        // Send partial bytes
        let part1 = format!("data: price: {}", euro);
        let bytes1 = part1.as_bytes();
        // Split right in the middle of the Euro symbol
        let (chunk1, chunk2) = bytes1.split_at(bytes1.len() - 1);

        let events1 = parser.push_and_drain_events(chunk1);
        assert_eq!(events1.len(), 0);

        let chunk2_with_newline = [chunk2, b"\n\n"].concat();
        let events2 = parser.push_and_drain_events(&chunk2_with_newline);

        assert_eq!(events2.len(), 1);
        assert_eq!(events2[0].data, "price: €");
    }

    #[test]
    fn test_sse_parser_flush_returns_trailing_bare_json_object() {
        let mut parser = SseEventParser::new();
        let events = parser.push_and_drain_events(b"data: first\n\n{\"error\": \"failed\"}");
        assert_eq!(data(events), vec!["first"]);
        assert_eq!(data(parser.flush()), vec!["{\"error\": \"failed\"}"]);
    }

    #[test]
    fn test_sse_parser_flush_ignores_other_trailing_text() {
        let mut parser = SseEventParser::new();
        parser.push_and_drain_events(b"data: first\n\n: comment");
        assert!(parser.flush().is_empty());
    }

    #[test]
    fn test_sse_parser_keeps_the_event_name() {
        let mut parser = SseEventParser::new();
        let events = parser.push_and_drain_events(b"event: error\ndata: failed\n\ndata: next\n\n");
        assert_eq!(
            events,
            vec![
                SseEvent {
                    event: Some("error".into()),
                    data: "failed".into()
                },
                SseEvent {
                    event: None,
                    data: "next".into()
                },
            ]
        );
    }

    #[test]
    fn test_sse_parser_event_name_without_data_is_dropped() {
        let mut parser = SseEventParser::new();
        let events = parser.push_and_drain_events(b"event: ping\n\ndata: next\n\n");
        assert_eq!(
            events,
            vec![SseEvent {
                event: None,
                data: "next".into()
            }]
        );
    }

    #[test]
    fn test_sse_parser_returns_bare_json_lines() {
        for input in [
            &b"data: first\n\n{\"error\": \"failed\"}\n"[..],
            b"data: first\n\n{\"error\": \"failed\"}\r\n",
            b"data: first\n\n{\"error\": \"failed\"}\n\n",
            b"data: first\n\n  {\"error\": \"failed\"}\n",
            // A bare JSON line completes the event before it.
            b"data: first\n{\"error\": \"failed\"}\n",
        ] {
            let mut parser = SseEventParser::new();
            let events = parser.push_and_drain_events(input);
            assert_eq!(
                data(events),
                vec!["first", "{\"error\": \"failed\"}"],
                "{input:?}"
            );
            assert!(parser.flush().is_empty(), "{input:?}");
        }
    }

    #[test]
    fn test_sse_parser_flush_returns_an_event_and_a_trailing_bare_json_object() {
        let mut parser = SseEventParser::new();
        let events = parser.push_and_drain_events(b"data: first\n{\"error\": \"failed\"}");
        assert!(events.is_empty());
        assert_eq!(
            data(parser.flush()),
            vec!["first", "{\"error\": \"failed\"}"]
        );
    }
}
