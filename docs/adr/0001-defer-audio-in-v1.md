# ADR-0001: Defer Audio Playback in v1

- **Status**: Accepted
- **Date**: 2026-12-15

## Context

`mivio` is built primarily for deterministic, frame-accurate visual measurement. Introducing audio playback in v1 requires audio-master clock synchronization (WASAPI latency compensation, resampling, pause-frame alignment), which adds substantial platform coupling and non-determinism.

## Decision

v1 decodes and displays only the primary video stream. Audio tracks present in input files are silently ignored (never treated as an error). Playback timing uses a monotonic `ClockSource` port.

## Consequences

- v1 contains zero audio stub traits (`NoopAudioSink`) or unused audio types (YAGNI).
- Because `AppState::advance_playback` depends only on the `ClockSource` port and uses integer `Rational` timestamps, v2 can introduce an `AudioClock` implementation behind the same port without rewriting `FrameCache`, measurement formatting, or UI state transitions.

## Revisit Trigger

Revisit when simultaneous audio-waveform + video-frame measurement or audible normal playback is explicitly requested.
