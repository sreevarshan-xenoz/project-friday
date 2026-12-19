# Fixture apps

One tiny window per platform with fixed, documented controls, so the real
accessibility paths (AT-SPI on Linux, UI Automation on Windows) get a repeatable
test instead of a throwaway form. Window title: `FRIDAY Fixture`. No network, no
files other than the log. Every button click appends one line (`click <id>`) to
the file named by `FIXTURE_LOG` and sets the label to `last: <id>`; once, when the
window is shown, one `geometry {...}` line says where each control is (the ground
truth a test compares the accessibility answer to).

| Control | Role | Id | What it is for |
|---|---|---|---|
| Save, Open, Export as PDF | Button | `save`, `open`, `export` | `friday where` by name and bounds; a point ask on Save; a click that must arrive in the log |
| Send | Button | `send` | a label that means "send": the exact-label fast path asks first and never clicks it by itself |
| Disabled action | Button, disabled | `disabled` | a disabled control must not be offered or clicked |
| Credit card number | Button | `card` | a button with a card field's name: the control list offers it, and the exact-label fast path's own secret filter must keep it from being matched |
| (an icon button, no name) | Button | `nameless` | a control with no name is never listed |
| Apply (twice, in "Left panel" and "Right panel") | Button | `apply-left`, `apply-right` | the same label twice is not guessed; a click on "Apply" is refused as ambiguous |
| Dark mode | CheckBox | `dark-mode` | a toggle through the accessibility action (GTK 3 only: a GTK 4 check box has none, and FRIDAY says "I can't press this kind of box from here; click it yourself") |
| Search | text entry | `search` | text fields are never listed to the model |
| Master passphrase | password entry | `master-passphrase` | never listed, named, read or sent; a point at it is refused |
| `last: ...` | Label | | shows the last action |
| Show dialog | Button | `show-dialog` | opens a modal dialog ("FRIDAY Fixture dialog") with OK and Cancel (`ok`, `cancel`): the stale-plan guard's modal rule |
| Change title | Button | `change-title` | renames the window ("FRIDAY Fixture (renamed)"): the stale-plan guard's window-changed rule |

## Linux

- `friday-fixture-gtk/friday_fixture_gtk.py`: GTK 4 (PyGObject), the full set above. App id `org.example.FridayFixture`, accessibility name `friday-fixture`.
- `friday-fixture-gtk/friday_fixture_gtk3.py`: GTK 3, the buttons only (`org.example.FridayFixture3`, `friday-fixture-3`). It was written when a GTK 4 app exposed no button actions; GTK 4.2x exposes a `click` action (a label's actions are copy and select, a window's is close, which FRIDAY does not count as a press), so both fixtures are clicked by the script, and the GTK 3 one covers the older toolkit.
- Used by `tests/e2e/fixture-linux.sh`, which also runs the stale-plan guard for real: the fake model (`tests/e2e/fake_model.py`, a request holding `stale-e2e`, held until `FAKE_MODEL_HOLD` exists) chooses a click on Save, and while it "thinks" the script presses "Show dialog", "Change title" or "Open" through AT-SPI; at the default level, at `ask-all` and in private mode. Run by hand only inside a private session; the script starts one (headless sway, its own D-Bus and AT-SPI buses) and removes it. Never run a fixture or this script on your own desktop session.

## Windows

- `friday-fixture-win/FridayFixture.cs`: WinForms, the full set, C# 5 so the inbox compiler builds it with no SDK (`csc /target:winexe`); `FridayFixture.csproj` builds the same file as `net8.0-windows` (`dotnet build`). Places in `geometry` are screen pixels (DPI aware).
- Used by `tests/e2e/fixture-windows.ps1`, which runs only inside the Windows test VM, in the desktop session: the real `friday-windows-host` over its pipe (`windows.ui_controls`, `windows.ui_locate`, `windows.ui_at_point`) and real mouse clicks where the host says a control is. Like the Linux script, a known failure of FRIDAY itself (not of the test) prints as a `GAP` line, is counted, and never fails the run. The host also lists the title bar's `System`, `Minimize`, `Maximize` and `Close`.

## Not in CI

Both scripts are local: CI runners and a headless accessibility bus are fragile, and the Windows one moves the mouse. They are the check to run before changing `ui.where`, point asks, the stale-plan guard or pause-on-touch.
