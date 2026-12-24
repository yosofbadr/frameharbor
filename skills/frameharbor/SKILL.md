---
name: frameharbor
description: Offload a camera card with FrameHarbor, which copies it to one or more drives, verifies every copy and keeps a report. Use when the user wants to import, ingest or back up photos or video from a card, or to check that an earlier copy is still intact.
---

# Offloading a card with FrameHarbor

FrameHarbor reads a card and never writes to it. On a destination it never
replaces a file. Running the same ingest twice is safe: the second run skips
what is already there and copies the rest.

Every command takes `--json`. `frameharbor <command> --help` lists the options.
If FrameHarbor's MCP tools are connected, use them instead: they return the
same documents.

## 1. Find the tool

Use `frameharbor` from `PATH`, or the copy inside the Mac app at
`/Applications/FrameHarbor.app/Contents/Helpers/frameharbor`.

Done when `frameharbor version --json` prints `"contract": 1`.

## 2. Find the card

`frameharbor sources --json` lists mounted volumes. A card has `is_card: true`.
A folder path works as a source too.

When `last_ingest.outcome` is `verified`, the card was already copied. Tell the
user before copying it again.

Done when you have one source path, and the user has chosen between them if
there was more than one card.

## 3. Plan

```sh
frameharbor plan /Volumes/EOS_DIGITAL --to ~/Pictures/Cards --to /Volumes/Backup --json
```

Leave out `--to` and `--layout` to use the user's saved defaults. The
destination is the user's decision: when the plan reports `no_destination`, ask
where the files should go.

Done when `ready` is `true` and you have told the user where the files will go
(`destinations` and `folders`). Otherwise report each entry of `problems` and
stop.

## 4. Copy

```sh
frameharbor ingest /Volumes/EOS_DIGITAL --to ~/Pictures/Cards --to /Volumes/Backup --json
```

It prints one event per line and ends with `finished`, which carries the
report. For a large card, add `--detach` to get a job id back at once, then
poll `frameharbor status --json` until the job is gone and read the report with
`frameharbor show <job_id> --json`.

Done when you have the report.

## 5. Report the outcome

| `outcome` | what to tell the user |
| --- | --- |
| `verified` | Every file is on every destination and matches the card. |
| `incomplete` | Some files failed. List them (`files` with status `failed`) and ingest again. |
| `cancelled` | It was stopped. Ingest again to continue. |
| `failed` | It could not finish. Give `error`. |

Only `verified` means the card is safe to reuse, and erasing it is for the user
to do. If `added_files` is above zero, the camera wrote new files during the
copy: ingest again.

## Checking a copy later

`frameharbor verify <job_id> --json` reads the copies again and compares them
with the report. `frameharbor verify /Volumes/Backup` checks every ingest on a
drive, on any Mac, since each destination carries its own reports.
