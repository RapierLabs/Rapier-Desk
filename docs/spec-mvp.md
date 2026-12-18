# Rapier Desk — Technical Specification (MVP)

## 1. Overview
**Rapier Desk** is a native, cross-platform futures market data and trading terminal built by **Rapier Lab** using Rust, GPUI, and direct SFIT CTP integration. The MVP focuses on matching the core daily trading workflow of Q7 (快期): fast broker login, contract dictionary sync, low-latency quote board, precision order ticket, real-time positions/orders/trades, and multi-caliber account metrics.

## 2. System Architecture & Threading Model
- **UI Thread (GPUI)**: Renders views, handles keyboard/mouse events, submits user commands to the engine channel, and applies batched state snapshots on a fixed refresh tick (16ms–33ms).
- **Engine Thread (`tokio` / dedicated worker)**:
  - Maintains authoritative local state: `InstrumentMap`, `QuoteTable`, `OrderBook`, `PositionSummary`, `PositionDetail`, `AccountSnapshot`.
  - Runs the outbound CTP query rate limiter (token bucket).
  - Coalesces incoming ticks and marks dirty rows for the next UI frame flush.
- **CTP Callback Threads (C++ SDK internal)**:
  - Invoke `extern "C"` callbacks inside `ctp-bridge`.
  - Perform GBK→UTF-8 conversion inside `catch_unwind`.
  - Non-blocking push into bounded `crossbeam-channel` toward the Engine Thread.

## 3. Functional Modules (MVP)

### 3.1 Broker Configuration & Authentication
- Parse user-supplied `brokers.xml` (compatible with Q7 schema, UTF-8 / GB2312 / GB18030) using `quick-xml` to populate `BrokerID`, trade front addresses, and market data front addresses.
- **TODO (Cloud Broker Config Service)**: Replace temporary local `assets/broker.xml` with a self-hosted Rapier Lab cloud service that generates, signs, and pushes `broker.xml` updates automatically to clients.
- **Login Flow**:
  1. Connect to CTP Trade & MD fronts.
  2. Look-through authentication (`ReqAuthenticate`) using user-provided `AppID` and `AuthCode`.
  3. User login (`ReqUserLogin`).
  4. Prompt password change if required by broker.
  5. Fetch and confirm settlement info (`ReqQrySettlementInfo` → `ReqSettlementInfoConfirm`) before enabling order entry.

### 3.2 Contract Dictionary & Local State
- On login (after settlement confirmation), query all active instruments (`ReqQryInstrument`) and store:
  - `InstrumentID`, `ExchangeID`, `ProductID`
  - `VolumeMultiple` (contract multiplier), `PriceTick`
  - Margin rates, commission rates, upper/lower limit prices.

### 3.3 Market Data & Quote Board
- Virtualized table displaying flat `Vec<QuoteRow>` for subscribed contracts without frame drops during bursts.
- Essential fields: Last Price, Bid/Ask 1 (and 5-level depth panel), Change/Change%, Volume, Open Interest, Upper/Lower Limit.

### 3.4 Order Ticket (下单板)
- **Pricing Modes**: Counterparty price (对手价), Queue price (排队价), Market price (exchange-safe limit simulation where required), and Limit price with configurable ±N tick slippage (超价).
- **Offset Logic**:
  - Explicit support for `Open`, `Close`, `CloseToday`, and `CloseYesterday`.
  - Automatic offset mode for SHFE/INE contracts (configurable priority: close yesterday first vs. close today first).
- **Quick Actions**: Single cancel, cancel by contract, cancel all, reverse position (反手), close all, with optional double-confirmation and max-volume guardrail.

### 3.5 Positions, Orders, Trades & Account Metrics
- **Account Strip**: Trust CTP `TradingAccount` pushes as source of truth (Dynamic Equity, Available Margin, Occupied Margin, Frozen Margin/Commission, Realized PnL, Unrealized PnL), with optional local tick-driven floating PnL delta updates.
- **Positions**: Provide both **Summary** and **Detail** (Today vs. Yesterday) views, explicitly computing `AvailableVolume = TotalVolume - FrozenVolume`.
- **Orders & Trades**: Tabs for Active Working Orders (with one-click cancel), All Orders, and Executed Trades.

## 4. Non-Functional Requirements
- **Frame Rate**: Sustain 60–120 FPS on macOS Apple Silicon under active tick updates.
- **Logging**: Asynchronous structured logging via `tracing` + `tracing-appender` capturing every order insert, cancel, return, and rejection reason.
- **Persistence**: Store user preferences, watchlists, default ticket volumes, and layout settings in TOML/JSON under the OS standard app data directory (e.g., `~/Library/Application Support/Rapier Desk/`).