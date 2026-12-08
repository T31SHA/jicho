# Hook protocol v2

The relay reads one JSON object from the agent, normalizes known event and field names, adds terminal context, removes `tool_response`, `tool_output` and `transcript_path`, caps long strings, and sends one JSON line over the local pipe (Windows) or socket (Linux). The hook line is the agent payload with `hook_event_name` canonicalized. The relay adds `jichobot_agent` when needed, and tags Antigravity or Cursor pre-tool requests with `jichobot_kind`.

V2 is opt-in: set `JICHOBOT_HOOK_V2=1`. It adds `v: 2` and `pid` (the relay process id); Linux also adds `ppid` when available. `exe` is accepted as an optional v2 source field, but the current hook does not populate it. These fields identify the relay process, not a verified agent executable.

The app sends the relay a bare `allow` or `deny` line. For Claude Code AskUserQuestion only, it sends `{"answers":{...}}`. The relay converts this to each agent's stdout contract. Claude Code, Claude Desktop, Codex, Copilot CLI, Muse Code and OpenCode may answer `PermissionRequest` approvals. Other agents cannot answer through that event. Antigravity and Cursor can answer their `PreToolUse` requests when the matching approval setting is enabled. No decision produces no approval: agents receive silence, a no-op JSON object, or `ask`, according to their contract.

The hook never blocks an agent when the app is absent. It exits if it cannot connect, and its bounded waits end without an approval if the app does not answer. Its source comment describes a 300 ms connection deadline and a 2 s budget for events that do not wait for decisions.

## Version handling

| Line version | App behavior |
|---|---|
| No `v`, or `v: 1` | The app passes the payload through unchanged. It does not add `jicho_phase`. |
| `v: 2` | The pipe server passes it to `jicho-core` ingest. Ingest retains numeric `pid`/`ppid` and string `exe`, drops malformed values, advances the session phase for recognized events, and adds `jicho_phase`. Other payload fields are retained. |
| Unknown numeric `v` | `jicho-core` returns `Ignore`; the pipe server leaves the line as received. |

The reducer's phase is currently not used to drive the pill's existing state. See [the implementation](../windows/hook/src/main.rs), [reply rules](../windows/hook/src/reply.rs), [normalization](../windows/hook/src/normalize.rs), [pipe server](../windows/src-tauri/src/pipe.rs), and [ingest](../windows/core/src/ingest.rs).
