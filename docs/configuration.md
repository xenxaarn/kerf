# Configuration

Kerf reads `$XDG_CONFIG_HOME/kerf/config.toml`, or `~/.config/kerf/config.toml`
when `XDG_CONFIG_HOME` is unset or relative. `--config FILE` overrides discovery.
A missing default file uses built-in defaults; an explicitly missing file fails.

```sh
./target/debug/kerf --print-default-config
./target/debug/kerf --config config/example.toml --check-config
```

See the [example](../config/example.toml). Files must resolve to regular files and
be at most 64 KiB. Unknown fields, invalid values and duplicate bindings fail.
Terminal commands are argv arrays, executed without shell interpolation.

Super+Shift+R reloads the configuration atomically. Invalid reloads retain the
previous settings. An explicit binding list replaces the defaults and must
include an exit action. Modifiers match exactly; use unshifted key names with an
explicit `Shift` modifier.

## Default controls

| Control | Action |
|---|---|
| Super+Enter | Launch the first spawnable configured terminal |
| Super+Q | Close focused window |
| Super+Shift+E | Exit |
| Super+Shift+R | Reload configuration |
| Super+Tab | Cycle focus |
| Super+M / Super+F | Maximize / fullscreen |
| Super+1…9 | Switch workspace |
| Super+Shift+1…9 | Move window to workspace |
| Super+left drag | Move window |
| Super+right drag | Resize window |
| Ctrl+Alt+F1…F12 | Switch VT, native backend only |

## Desktop policy

Nine workspaces are fixed for the session. Layer-shell panels are global across
workspaces; top/overlay layers remain above fullscreen windows. Client-side
window decorations are supported; Kerf does not draw server-side decorations.
Clipboard/primary selection ownership is client-managed, without persistence.
Workspace changes are ignored during active pointer grabs.

## Optional services

All are disabled by default:

| Setting | Behavior |
|---|---|
| `xwayland` | Starts rootless Xwayland; requires the build feature; startup-only |
| `allow_screencopy` | Allows connected clients to capture packed-SHM output/regions |
| `allow_ipc` | Enables same-UID status/workspace IPC at `$XDG_RUNTIME_DIR/<socket>.kerf-ipc` |
| `allow_session_lock` | Enables experimental nested locking; startup-only; rejected in native mode |

Reload can revoke capture and IPC. IPC startup is required to enable its socket;
reload does not create a previously disabled service. IPC uses one newline-ended
JSON request per connection: `{"command":"status"}` or
`{"command":"workspace","number":2}`. Capture has no per-application consent;
read the [security boundaries](../SECURITY.md) before enabling it.
