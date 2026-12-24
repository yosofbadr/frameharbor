# The MCP server

`frameharbor mcp` lets an AI agent offload and check camera cards, through the
[Model Context Protocol](https://modelcontextprotocol.io). It runs on your Mac,
speaks over stdin and stdout, and opens no network connection.

## Add it to a client

Most clients read a JSON file like this one:

```json
{
  "mcpServers": {
    "frameharbor": { "command": "frameharbor", "args": ["mcp"] }
  }
}
```

In Claude Code, run `claude mcp add frameharbor -- frameharbor mcp`.

The [skill](../skills/frameharbor/SKILL.md) teaches an agent the order to do
things in and when a card is safe to reuse. Add it with
`npx skills add yosofbadr/frameharbor`. The Claude Code plugin adds both the
skill and the server:

```
/plugin marketplace add yosofbadr/frameharbor
/plugin install frameharbor@frameharbor
```

If `frameharbor` is not on your `PATH`, use the copy inside the Mac app as the
command: `/Applications/FrameHarbor.app/Contents/Helpers/frameharbor`.

## Tools

| tool | what it does | same as |
| --- | --- | --- |
| `list_sources` | Mounted cards and drives | `sources` |
| `scan_card` | What is on a card | `scan` |
| `plan_ingest` | Where each file would go, and what is in the way | `plan` |
| `start_ingest` | Copies and verifies in the background, returns a job id | `ingest --detach` |
| `ingest_status` | Progress of running ingests, or the result of one that ended | `status`, `history` |
| `cancel_ingest` | Stops a running ingest | `cancel` |
| `list_ingests` | Past ingests, the last 20 unless `limit` says otherwise | `history` |
| `ingest_report` | One report with the files that failed, or all with `all_files` | `show` |
| `verify_copies` | Reads copies again and compares hashes, with progress | `verify` |
| `list_layouts` | Layout presets and tokens, or checks a template | `layouts` |

Only `start_ingest` and `cancel_ingest` change anything. No tool writes to the
card, replaces a file or changes your settings.

## Results

Each result is the JSON document the command prints with `--json`, described in
[cli.md](cli.md), as `structuredContent` and as text. `verify_copies` returns
the `result` of the last event. When a command fails, the result has `isError`
and the same `{"error": {"code", "message"}}`. Arguments that do not fit a tool
get the code `invalid_arguments`. Paths have to be absolute.

An ingest runs in a process of its own and carries on when the client quits.

## Protocol versions

The server accepts 2026-07-28, where each request names its version, and
2025-11-25 and 2025-06-18, which open with `initialize`. `just mcp` lists the
tools with the MCP Inspector.
