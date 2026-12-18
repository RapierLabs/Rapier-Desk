# Architecture Decision Records (ADR) — Rapier Desk

## ADR-001: Native UI Framework Selection (GPUI)
- **Status**: Accepted
- **Context**: The goal is to build a cross-platform desktop futures trading terminal (targeting macOS first) with 120Hz responsiveness and a tactile feel aligned with Q7.
- **Decision**: Use **GPUI** together with **`gpui-kit`** (bundling `gpui`, `gpui-base`, `gpui-component`, and `gpui-kit-assets`, Apache-2.0) for all standard desktop controls (`Input`, `Select`, `Button`, `TabBar`, modals, virtualized lists), while reserving custom low-level `Element`/`canvas` drawing strictly for high-frequency charts and order books.
- **Consequences**:
  - *Pros*: Native GPU-accelerated 120 FPS rendering, low memory footprint, pure Rust toolchain.
  - *Cons*: Smaller ecosystem and training corpus for AI-assisted coding compared to web stacks; custom candlestick viewport/crosshair interactions require manual implementation.

## ADR-002: Local In-Process CTP Integration (No Remote Gateway)
- **Status**: Accepted
- **Context**: Users want a standalone desktop application without deploying or maintaining a separate remote Linux/Windows gateway server.
- **Decision**: Each platform (macOS, Windows, Linux) directly loads and links its official SFIT CTP dynamic libraries (`.framework`, `.dll`, `.so`) inside the application process via a dedicated `ctp-bridge` crate.
- **Consequences**:
  - *Pros*: Simpler deployment for end users; lowest possible local hop latency.
  - *Cons*: Requires per-platform packaging (`rpath`, DLL copying, macOS `@rpath` & `codesign` handling) and strict FFI crash isolation (`catch_unwind`).

## ADR-003: C ABI Shim + `bindgen` for Rust ↔ C++ CTP Communication
- **Status**: Accepted
- **Context**: SFIT CTP exposes C++ classes with virtual callback tables (`CThostFtdcTraderSpi` / `CThostFtdcMdSpi`). Direct `bindgen` binding to C++ virtual tables is fragile across MSVC/Itanium ABIs, and in-process Protobuf adds unnecessary serialization overhead for high-frequency ticks.
- **Decision**: Implement a minimal `extern "C"` C++ wrapper (`shim.h` / `shim.cpp`) that translates virtual callbacks into C function pointers passing raw structs, and run `bindgen` exclusively against the pure C header surface.
- **Consequences**:
  - *Pros*: Zero serialization overhead, stable cross-platform ABI, narrow and auditable FFI boundary.
  - *Cons*: Requires writing and maintaining a thin C++ shim for the subset of CTP APIs actually used by the terminal.

## ADR-004: Source-Available Licensing (BSL 1.1)
- **Status**: Accepted
- **Context**: Rapier Lab wants the source code to be public for inspection, learning, and personal compilation, while retaining exclusive rights to commercial distribution and hosted/paid releases.
- **Decision**: License the repository under **Business Source License 1.1 (BSL 1.1)** via a root `LICENSE` file and `license-file = "LICENSE"` in `Cargo.toml`, explicitly reserving brand/trademark rights for `Rapier Lab`.
- **Consequences**:
  - *Pros*: Clear protection of commercial distribution rights while keeping code readable and auditable.
  - *Cons*: GitHub displays the license as "Other" / "View license" instead of an OSI badge; requires explicit README badge and licensing notice.