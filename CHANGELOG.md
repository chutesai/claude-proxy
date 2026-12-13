# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.16] - 2026-12-13

### Fixed
- **Errors after the stream starts are `error` events** - A backend error during a stream (an `{"error": ...}` chunk, an `event: error`, or a bare JSON error object at the end of the stream) was written as an assistant text block, and the message still ended with `message_delta` and `message_stop`. It is now an Anthropic `event: error` with `{"type":"error","error":{"type","message"}}`, and the stream ends there, as from the Anthropic API. The error type comes from the first HTTP error status in the error's `code` or `status` (503 and 529 are `overloaded_error`), then from an Anthropic error type in its `type`, otherwise `api_error`. A backend connection that fails mid-stream is reported the same way, instead of ending as a normal reply.
- **More failures are detected** - An `event: error` with any payload, an error object without an `error` field (`"object": "error"`), a bare JSON error line with a line ending, `finish_reason: "error"`, and a stream that ends without `[DONE]` or a finish reason are reported as errors instead of ending with `end_turn`. A non-streaming response with `finish_reason: "error"` returns a 502 `api_error`.
- **Backend timeouts end the stream** - After a backend timeout mid-stream the streaming task kept polling the timed-out body and the client's stream never ended. The client's stream now ends after the error event, and also ends before the proxy reads the rest of a finished backend response.
- **409** maps to `conflict_error`, and **529** to `overloaded_error`.

## [0.1.15] - 2026-12-11

### Fixed
- **Errors use the Anthropic format and status** - Failures before the stream starts (bad or missing key, unknown model, balance, rate limits, backend errors, validation) now return the HTTP status with `{"type":"error","error":{...}}` for streaming requests too, instead of HTTP 200 with the error as assistant text or a plain-text body. An unknown model is a 404 `not_found_error` whose message lists the available models. 402 maps to `billing_error` and 504 to `timeout_error`.
- **`x-api-key`** - A key sent only as `x-api-key` is now forwarded to the backend as `Authorization: Bearer`; the client's `authorization` and `x-api-key` headers are no longer copied as is.
- **Health while serving** - Only connection errors and 5xx answers count towards the circuit breaker, and a disabled breaker never opens, so `/health` no longer reports `unhealthy` after a run of client errors.
- **Streamed usage** - Streaming requests ask the backend for `stream_options.include_usage`, and usage in the final chunk with empty `choices` is read, so `message_delta` reports the backend's output tokens.

## [0.1.10] - 2025-11-19

### Changed
- **Message limit increased** - Now supports up to 100,000 messages per request, matching Anthropic's full specification (was 10,000).

## [0.1.9] - 2025-11-19

### Fixed
- **Metadata forwarding** - Now forwards `metadata` field to backend (both Anthropic and OpenAI support same schema). Removes noisy warnings from logs.

### Changed
- **Log level** - Downgraded `service_tier` parameter message from warn to debug.

## [0.1.8] - 2025-11-19

### Fixed
- **Streaming parser UTF-8 safety** - Reworked `SseEventParser` to buffer raw bytes, preventing corrupted characters when SSE chunks split multi-byte sequences.
- **SSE chunk parsing overhead** - Removed double JSON parsing per chunk, reducing CPU usage under heavy streaming loads.

### Changed
- **Version bump** - Updated crate metadata to `0.1.8` for release tagging.

## [0.1.7] - 2025-11-19

### Fixed
- **Parallel Tool Use** - Mapped `disable_parallel_tool_use: true` in `tool_choice` to `parallel_tool_calls: false` in OpenAI request.
- **Stop Sequences** - Truncated `stop_sequences` to 4 items to prevent OpenAI backend errors.
- **API Compatibility** - Added `parallel_tool_calls` support to `OAIChatReq` model.

### Changed
- **Refactoring** - Updated `convert_tool_choice` to extract parallel tool use settings.

## [0.1.6] - 2025-11-10

### Fixed
- **Token counting accuracy** - Fixed token counting in `/v1/messages` endpoint
- **Output token tracking** - Improved output token tracking for synthetic responses
- **Usage reporting** - Fixed unused fields warning in OpenAI usage struct

### Changed
- **Install script** - Improved model selection in installation script

## [0.1.5] - 2025-11-08

### Added
- **`tool_choice` parameter support** - Can now force model to use specific tools or disable tool usage
- **`top_k` sampling parameter support** - Advanced sampling control now available
- **Validation warnings** - Warns when `metadata` or `service_tier` parameters are used (accepted but not forwarded to backend)

### Changed
- **Increased message limit from 1,000 to 10,000** - 10x capacity increase for long conversations
- **Improved API compatibility** - Now at ~95% compatibility (up from ~90%)

### Documentation
- Created comprehensive API specification analysis
  - `docs/API_COMPARISON.md` - Detailed Anthropic vs OpenAI spec comparison
  - `docs/SPEC_ANALYSIS_SUMMARY.md` - Executive summary of compatibility
  - `SPEC_SOURCES.md` - Information about cloned API specs
- Added 81 unit tests with 90%+ coverage of critical utilities
  - Content extraction tests (32)
  - Authentication tests (24)
  - SSE streaming tests (25)
- Created test coverage documentation
  - `docs/TEST_COVERAGE_ANALYSIS.md` - Planning and analysis
  - `docs/TEST_COVERAGE_REPORT.md` - Detailed results
  - `TEST_COVERAGE_SUMMARY.md` - Executive summary

### Fixed
- Better error messaging for unsupported parameters

## [0.1.4] - Previous Release

(Previous changes not documented in this changelog)

