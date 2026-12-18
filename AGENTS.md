# AGENTS.md — Rapier Desk (Rapier Lab)

This file defines the architecture rules, coding conventions, and safety guardrails for AI coding agents working on **Rapier Desk**, a native cross-platform futures trading terminal built with **Rust**, **GPUI**, and **direct CTP C++ bindings**.

## 1. Project Identity & Licensing
- **Organization**: Rapier Lab
- **Product**: Rapier Desk
- **License**: BSL 1.1 (`license-file = "LICENSE"` in `Cargo.toml`). Do **not** replace or add OSI license headers that conflict with BSL 1.1.
- **Compliance**: Never commit proprietary `brokers.xml` files from third-party vendors (e.g., Q7/Shinnytech), live `AppID`/`AuthCode` credentials, or real trading accounts to the repository.

## 2. Core Architecture Rules
1. **Strict UI / Engine Separation**:
   - The GPUI main thread is strictly for rendering and user interaction.
   - **NEVER** perform blocking I/O, heavy computation, lock contention, or `await` calls inside GPUI render callbacks (`Render::render`) or event handlers.
   - Use `crossbeam-channel` (bounded channels) or `tokio::sync::watch` to pass snapshots/deltas from the background engine thread to the UI thread.
2. **Throttled UI Updates**:
   - High-frequency market data (Ticks) must be coalesced/merged in a background state machine and flushed to GPUI on a fixed cadence (e.g., 16ms–33ms / 30–60Hz), rather than calling `cx.notify()` on every incoming tick.
3. **Direct In-Process CTP Isolation**:
   - All platform-specific CTP libraries (`.so`, `.dll`, `.framework`) and C++ APIs live strictly inside the `ctp-bridge` crate.
   - **NEVER** bind CTP C++ virtual classes (`CThostFtdcTraderSpi` / `CThostFtdcMdSpi`) directly with `bindgen`. Use the thin `extern "C"` C++ shim (`shim.h` / `shim.cpp`) + `bindgen` over pure C structs.
   - Wrap all `extern "C"` callback entry points with `std::panic::catch_unwind`. Panics must **never** unwind across the FFI boundary.
4. **Encoding & Timezone Hygiene**:
   - Convert all CTP `GBK` / `GB18030` strings (e.g., `ErrorMsg`, `InstrumentName`, settlement info) to UTF-8 at the `ctp-bridge` boundary using `encoding_rs`. Upper crates only handle UTF-8.
   - Explicitly lock trading dates and session timestamps to `Asia/Shanghai` (`+08:00`). Never rely on the host OS timezone or conflate calendar day with `TradingDay`.

## 3. Financial Precision & Trading Safety
- **Price Precision**: Use integer ticks (`price_ticks: i64`) or explicit `round_to_tick(price, price_tick)` for order prices and comparisons. Avoid raw `f64` equality checks.
- **SHFE / INE Offset Logic**: Always distinguish `CloseToday` (`CLOSETODAY`) vs `CloseYesterday` (`CLOSEYESTERDAY`) for SHFE and INE contracts. Never assume a generic `CLOSE` flag works on all exchanges.
- **Rate Limiting**: Enforce a token-bucket rate limiter on all outbound CTP query requests (`ReqQry*`), respecting SFIT's typical ~1 req/sec limit.
- **Idempotent Orders**: Maintain a strictly monotonically increasing `OrderRef` generator and a local `Pending` state on the order ticket to prevent duplicate orders from double-clicks.

## 4. Workspace Layout
```text
.
├── Cargo.toml              # Cargo workspace manifest
├── LICENSE                 # Business Source License 1.1
├── README.md
├── AGENTS.md               # AI agent architecture rules & guardrails
├── crates/
│   ├── app/                # GPUI frontend: quotes, order ticket, positions, charts
│   ├── core/               # Domain models: Instrument, Tick, Order, Position, Account
│   └── ctp-bridge/         # Thin extern "C" C++ shim + Rust FFI + GBK conversion
├── docs/
│   ├── adr.md              # Architecture Decision Records
│   └── spec-mvp.md         # Technical Specification (MVP)
└── vendor/                 # Platform-specific SFIT CTP headers & binaries
    ├── linux-x86_64/
    ├── windows-x86_64/
    └── macos/              # Universal frameworks (arm64 + x86_64)
```

## 5. Build & Verification Guidelines
- Before modifying `ctp-bridge`, ensure C++ changes remain compatible with MSVC (Windows), GCC/Clang (Linux), and Clang (macOS).
- When writing GPUI views, prefer flat data structures (`Vec<QuoteRow>`) with virtual scrolling over deeply nested `Entity<Row>` maps.