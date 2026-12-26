# How it works

One Rust engine does the work. The Mac app, the Raycast extension and the MCP server all run the `frameharbor` command and read its JSON, so they cannot disagree about what was copied. [The CLI contract](cli.md) describes that JSON.

## How a copy is checked

1. Each file is read from the card once. The bytes stream to a temporary file on every drive and are hashed with BLAKE3 on the way.
2. Each copy is synced to disk, then read back with the page cache bypassed and hashed again.
3. A copy is renamed into place only if the two hashes match.
4. When the copy is done the card is listed again, so a file that changed mid-copy fails instead of passing quietly.

Every drive gets a JSON report in `.frameharbor/` and an [ASC MHL](https://github.com/ascmitc/mhl-specification) manifest, the format on-set offload tools read.

## Folders

Folders come from a template: `{date}/{camera}`, `{year}/{date}/{kind}`, `{name}/{date}`, or `{card}/{path}` to mirror the card. `frameharbor layouts` lists them.

## Speed

1.5 GB of photos and video, internal SSD to internal SSD, Apple silicon MacBook Pro, median of three runs (`just bench`):

|               | 1 drive   | 2 drives |
| ------------- | --------- | -------- |
| FrameHarbor   | 1349 MB/s | 716 MB/s |
| `cp -R`       | 725 MB/s  | 192 MB/s |

FrameHarbor also reads every copy back and `cp` doesn't. On a real card the reader is the limit.

## The code

| | |
| --- | --- |
| `crates/core` | scan, plan, copy, verify, reports, ASC MHL |
| `crates/cli` | the `frameharbor` command and the MCP server |
| `app/` | Mac app (XcodeGen project) |
| `raycast/` | Raycast extension |
| `skills/` | the agent skill |
| `fixtures/` | JSON every test suite decodes |
| `scripts/` | fake camera cards, the icon, the ASC MHL check |
