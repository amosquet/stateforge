# Stateflow

Stateflow Studio is a native desktop statechart editor, simulator, and code generator built in Rust with [GPUI](https://www.gpui.rs/).

A few years ago at an internship I was asked to recreate MathWorks Stateflow, I had two weeks and I used Python. It was a little janky and was only meant to view and create flows, it couldn't simulate. So I decided to remake it but also have it be capable of simulations, and of course make it open source.

## Features

- **Hierarchical Statecharts**: OR (exclusive) and AND (parallel) states with nested subcharts.
- **Junctions & Transitions**: Shallow history (`H`) and deep history (`H*`) junctions, inner transitions, and guarded/actioned transitions.
- **Temporal Logic**: Built-in temporal operators for tick- and time-based state transitions.
- **Directed Broadcasts**: Scoped event sending to target states alongside standard chart-wide event dispatch.
- **Truth Tables**: Integrated truth table authoring and evaluation.
- **Test Harness**: Interactive simulation and automated test case execution.
- **Code Generation**: C99 and Rust code generation from statechart models.
- **Import & Export**:
  - Export to **SVG**, **Mermaid**, **SCXML**, and Simulink **SLX**.
  - Import from Simulink **SLX** archives.
- **Multi-Window Settings & Keymaps**: Dedicated settings window supporting **Default**, **MathWorks Stateflow**, and **Custom** keymap presets.

## Prerequisites

- [Rust](https://www.rust-lang.org/tools/install) (stable toolchain, edition 2024)

### Linux System Dependencies

On Debian/Ubuntu-based distributions, install the GPUI system libraries before building:

```bash
sudo apt-get update && sudo apt-get install -y \
  libwayland-dev \
  libxkbcommon-dev \
  libxkbcommon-x11-dev \
  libxcb1-dev \
  libvulkan-dev \
  libfontconfig1-dev \
  libasound2-dev \
  pkg-config
```

### macOS & Windows

No extra system packages are required beyond a working Rust toolchain and platform build tools (Xcode Command Line Tools on macOS; MSVC Build Tools on Windows).

## Build, Run, and Test

```bash
# Build all targets
cargo build --all-targets

# Run Stateflow Studio
cargo run

# Run the test suite
cargo test
```
