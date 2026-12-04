# StateForge

StateForge is a native desktop statechart editor, simulator, and code generator built in Rust with [GPUI](https://www.gpui.rs/).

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

On Arch Linux, install the GPUI system libraries before building:

```bash
sudo pacman -S --needed \
  wayland \
  libxkbcommon \
  libxkbcommon-x11 \
  libxcb \
  vulkan-icd-loader \
  fontconfig \
  freetype2 \
  pkgconf
```

### macOS & Windows

No extra system packages are required beyond a working Rust toolchain and platform build tools (Xcode Command Line Tools on macOS; MSVC Build Tools on Windows).

## Build, Run, and Test

```bash
# Build all targets
cargo build --all-targets

# Run StateForge
cargo run

# Run the test suite
cargo test
```

## Disclaimer

StateForge is an independent open-source project and is not affiliated with, endorsed by, or sponsored by The MathWorks, Inc. MATLAB, Simulink, and Stateflow are registered trademarks of The MathWorks, Inc.
