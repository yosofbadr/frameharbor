# The CLI contract

The Mac app and the Raycast extension never link the engine. They run the
`frameharbor` binary with `--json` and read what it prints. This page is that
contract. The files in [`fixtures/`](../fixtures) are the reference for every
JSON shape, and the Rust, Swift and TypeScript test suites all decode them.

## Rules

- `--json` works on every command except `mcp`, which speaks its own protocol.
  Output is one JSON document, or one event per line for `ingest` and `verify`.
- Exit codes: `0` success, `1` failure (including an ingest that did not verify
  every file), `2` usage, `130` cancelled.
- Errors go to stderr as `error: ...`. With `--json`, stdout also gets
  `{"error": {"code": "...", "message": "..."}}`.
- `frameharbor version --json` prints `{"version": "0.1.1", "contract": 1}`.
  Clients refuse a binary whose `contract` they do not know.
- Sizes are bytes. Timestamps are RFC 3339 with the local offset.

## Commands

| command | what it does | fixture |
| --- | --- | --- |
| `sources` | Mounted volumes that could be a card, with each one's last ingest | `sources.json` |
| `scan <source>` | Inventory: counts by kind, capture dates, skipped entries | `scan.json` |
| `plan <source>` | Dry run: where each file would go, space check, problems | `plan.json` |
| `ingest <source>` | Copy and verify | `ingest.ndjson` |
| `status` | Running ingests | `status.json` |
| `cancel <job>` | Stop a running ingest | |
| `history` | Past reports, newest first | `history.json` |
| `show <job>` | One report with every file and hash | `report.json` |
| `verify <job or dir>` | Re-read the copies and compare hashes | `verify.ndjson` |
| `config show\|set\|path` | Default destinations, layout, eject, ASC MHL | `config.json` |
| `layouts` | Layout presets, or `--check` a template | `layouts.json` |
| `mcp` | Serve the commands to AI agents, see [mcp.md](mcp.md) | |

`plan` and `ingest` take the same options:

```
--to <dir>            destination, repeatable
--layout <id|template>
--name <text>         value for {name}
--camera <text>       override the detected camera
--only <kinds>        photo,raw,video,audio,sidecar,other
--rehash-existing     hash files that already exist instead of trusting size and time
--no-mhl              skip the ASC MHL manifest for this job
```

`ingest` adds `--notify`, `--detach` and `--eject[=true|false]`. Without a value,
`--eject` means true. Left out, the `eject` setting from the config applies.

Error codes: `source_not_found`, `source_not_readable`, `source_busy`,
`no_destination`, `not_ready` (the error also carries the plan's `problems`),
`report_not_found`, `job_not_found`, `invalid_layout`, `invalid_config`,
`cancelled`, `io`.

## Ingest events

```
started   job id, source, destinations, totals
progress  phase, fraction, bytes copied and verified, speed, eta   (at most 10 per second)
file      one per source file once every copy of it is settled
finished  the report summary
```

`fraction` is the engine's own overall progress. Clients show it as is and do
not compute their own.

`verify` sends `started`, `progress` and `finished` the same way. It counts
copies, not files: 82 files on two destinations is 164 checks.

## After the copy

When every copy is in place, the engine lists the card again. A file that
changed or disappeared since it was planned fails, and its copy stays on disk.
Files that appeared during the job are counted in the report's `added_files`,
so a client can offer to ingest again. `added_files` is `null` when the card
could not be listed.

`sources` gives each card a `last_ingest` (job id, time, outcome), matched by
volume name and size, so clients can say a card was already copied.

## ASC MHL

Each destination also gets an [ASC MHL](https://github.com/ascmitc/mhl-specification)
manifest, the format offload tools on film sets read and write. FrameHarbor
computes xxh64 in the same pass as BLAKE3, since the standard has no BLAKE3.

- The `ascmhl` folder goes in the deepest folder that holds every file of the
  job: `<card>/` with the `mirror` layout, `<name>/` with `{name}/{date}`,
  and the destination root with `{date}`. An existing history at or above
  that folder is continued, including one started by another tool.
- Files that were already on the destination are listed only with
  `--rehash-existing`, because otherwise this job never read them.
- A manifest problem goes in the report's `mhl_error` and never changes the
  outcome.
- `scripts/check-mhl.sh` runs the ASC's reference tool over our histories.

## Layout templates

A template names the folder under the destination. File names never change.

| token | value |
| --- | --- |
| `{year}` `{month}` `{day}` `{date}` | from the capture time |
| `{camera}` | EXIF make and model, or the card's folder structure |
| `{kind}` | `Photos`, `Video`, `Audio`, `Other` |
| `{card}` | volume or folder name |
| `{name}` | the job name |
| `{path}` | the file's folder on the card |

Sidecars follow the file they belong to.

## State

```
~/Library/Application Support/FrameHarbor/
  config.json
  reports/<job_id>.json
  last-ingests.json         cache for sources' last_ingest
  jobs/<job_id>.json        only while an ingest runs
<destination>/.frameharbor/<job_id>.json
<destination>/.../ascmhl/          ASC MHL manifests and chain
```

`FRAMEHARBOR_HOME` moves the first directory. Every destination carries its own
copy of the report, so a drive can be verified on another machine with
`frameharbor verify /Volumes/Drive`.
