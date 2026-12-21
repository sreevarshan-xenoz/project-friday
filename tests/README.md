# tests/

Cross-crate integration and system-test notes. Most automated tests live **next
to the crates they cover** (Rust convention).

## Where tests actually are

| Suite | Location |
| ----- | -------- |
| Core bus / plugins / memory | `core/tests/` |
| Planner pipeline + MCP integration | `planner/tests/` |
| AgentKernel / adapters / kernel | `services/action-runtime/tests/` |
| Capabilities / orchestrator | `services/capabilities/tests/` |
| Simulation | `services/simulation/tests/` |
| Skill Engine | `services/skills/tests/` + `services/skill-forge/tests/` |
| Goal Execution (evidence, workflows, admission, executive) | `services/goal-execution/tests/` |
| Investigation / Agent Runtime / Persona / Knowledge / Project Cognition | `services/*/tests/` |
| Mobile protocol / transport / auth | `services/mobile/` (in-crate tests) |
| ReadModelBridge | `services/bridge/tests/` |
| Context / intelligence / recovery | `services/*/tests/` |
| MCP transports | `mcp/tests/` |
| Windows bridge | `plugins/windows/tests/` |
| End-to-end harness (incl. live local-model + skill-planning suites) | `e2e/` (`friday-e2e`) |
| Qualification evidence (not unit tests) | `benchmarks/` |

```powershell
cargo test -p friday-core
cargo test -p friday-planner
cargo test -p friday-actions
cargo test -p friday-mcp
# broader workspace (can take a while):
cargo test --workspace
```

Real Windows host tests are opt-in (`FRIDAY_WINDOWS_HOST_TEST`); CI uses mocks.

## End-to-end hotkey & integration tests

- `tests/e2e/hotkeys.sh`: Linux hotkey tests without a GPU. Parses shipped keymaps for both Hyprland (`Super+Y`, `Super+Alt+Y`, `Super+Ctrl+Y` via `hypr_binds.lua`) and niri (`Mod+Y`, `Mod+Alt+Y`, `Mod+Ctrl+Y` via `niri_binds.lua`), validating that all required keys bind to their expected commands and driving each command to its answer through the real daemon and `fake_model.py`.
- `tests/e2e/ask.sh`: End-to-end CLI ask through daemon and fake model.
- `tests/e2e/hotkeys.ps1`: Windows tray hotkey end-to-end test (`Win+Y`, `Win+Alt+Y`, `Win+Ctrl+Y`).
- `tests/e2e/fixture-linux.sh` and `tests/e2e/fixture-windows.ps1`: show me where, point asks and clicks through the real accessibility paths (AT-SPI, UI Automation) on the permanent test windows in `tests/fixtures/`. Local scripts, not in CI: the first runs only in a private headless sway it starts itself, the second only inside the Windows test VM.
- `tests/hardware/` (the Live roadmap's H1): `measure.sh` / `measure.ps1` sample the running FRIDAY process tree for one wake-standby state, and `livebench.sh` / `livebench.ps1` fill the hardware rows of the LiveBench target table. They are run by hand on a real laptop (`docs/HARDWARE-PASS-2026-12-15.md`, section E); CI runs only their `--selftest` / `-SelfTest` against a stand-in process.
