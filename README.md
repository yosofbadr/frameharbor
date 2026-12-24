<img src="docs/images/icon.png" width="96" align="right" alt="">

# FrameHarbor

Copies a camera card to one or more drives, checks every copy against the card,
and keeps a report. It never writes to the card.

![A card in FrameHarbor](docs/images/card.png)

One Rust engine, four ways in:

- **Mac app**: SwiftUI. Thumbnails of what's on the card, a plan before anything is copied, live progress and a report for every ingest.
- **Raycast**: ingest a card with one key, follow progress, browse and re-verify past ingests.
- **CLI**: everything the other two do, with `--json` on every command.
- **Agents**: an MCP server and a skill, so an assistant can offload a card and tell you whether it verified.

## How a copy is checked

Each file is read from the card once. While the bytes stream to a temporary
file on every destination, they are hashed with BLAKE3. Each copy is then synced
to disk, read back with the page cache bypassed, hashed again, and only renamed
into place if the hashes match. Nothing on a destination is ever overwritten.
When the copy is done the card is listed again, so a file that changed
mid-copy fails instead of passing quietly.

Every destination gets a JSON report in `.frameharbor/` and an
[ASC MHL](https://github.com/ascmitc/mhl-specification) manifest, the format
on-set offload tools read, so the drive can be checked later on any Mac.

## Install

Needs macOS 26 on Apple silicon. [Releases](https://github.com/yosofbadr/frameharbor/releases)
has the app, with the CLI inside it, and the CLI alone. The app is not
notarized yet, so the first time you open it, allow it under System Settings →
Privacy & Security.

The CLI alone also installs with Homebrew:

```sh
brew install yosofbadr/tap/frameharbor
```

To build it instead, with Xcode, Rust and [just](https://github.com/casey/just):

```sh
brew install xcodegen
just app        # app/build/Build/Products/Release/FrameHarbor.app, CLI included
just install    # the CLI alone, into ~/.cargo/bin
just raycast-dev
```

`just check` runs every test suite. `just card` mounts a fake camera card to try
it on: an exFAT disk image with JPEGs that carry real EXIF, and clips if ffmpeg
is installed.

## CLI

```console
$ frameharbor scan /Volumes/EOS_DIGITAL
EOS_DIGITAL (Canon EOS R5)
82 files, 264.2 MB, captured 2026-05-10 to 2026-05-12

  raw    40 files  251.7 MB  CR3
  photo  40 files    7.4 MB  JPG
  video   2 files    5.2 MB  MP4

  2026-05-10  29 files    92 MB
  2026-05-11  27 files    88 MB
  2026-05-12  26 files  84.2 MB

$ frameharbor ingest /Volumes/EOS_DIGITAL --to ~/Pictures/Cards --to /Volumes/Backup --layout date-camera
EOS_DIGITAL (Canon EOS R5)
82 files, 264.2 MB  job 20260513-161917-obfa

verified  82 files, 264.2 MB in 0.4s, 737.1 MB/s
  /Users/you/Pictures/Cards
    82 files, 264.2 MB copied and verified
  /Volumes/Backup
    82 files, 264.2 MB copied and verified
```

Folders come from a template: `{date}/{camera}`, `{year}/{date}/{kind}`,
`{name}/{date}`, or `{card}/{path}` to mirror the card. `frameharbor layouts` lists them. A file keeps its name unless a different file already has it, then it gets `-2`.
[docs/cli.md](docs/cli.md) has the full contract the app and the extension are
built on.

## Agents

`frameharbor mcp` is an [MCP](https://modelcontextprotocol.io) server over
stdio. Its tools return the same JSON as the CLI: list cards, plan, ingest in
the background, follow progress, read reports, verify. [docs/mcp.md](docs/mcp.md)
lists them.

```sh
claude mcp add frameharbor -- frameharbor mcp
```

[skills/frameharbor](skills/frameharbor/SKILL.md) teaches an agent the order to
do things in and when a card is safe to reuse. In Claude Code, the plugin adds
both the skill and the server, as long as `frameharbor` is on your `PATH`:

```
/plugin marketplace add yosofbadr/frameharbor
/plugin install frameharbor@frameharbor
```

For other agents, `npx skills add yosofbadr/frameharbor`.

## Speed

1.5 GB of photos and video, internal SSD to internal SSD, MacBook Pro (M4 Max),
median of three runs (`just bench`):

|               | 1 destination | 2 destinations |
| ------------- | ------------- | -------------- |
| FrameHarbor   | 1349 MB/s     | 716 MB/s       |
| `cp -R`       | 725 MB/s      | 192 MB/s       |

FrameHarbor also reads every copy back; `cp` doesn't. On a real card the
reader is the limit.

## Layout

| | |
| --- | --- |
| `crates/core` | scan, plan, copy, verify, reports, ASC MHL |
| `crates/cli` | the `frameharbor` command |
| `app/` | Mac app (XcodeGen project) |
| `raycast/` | Raycast extension |
| `skills/` | the agent skill |
| `fixtures/` | JSON every test suite decodes |
| `scripts/` | fake camera cards, the icon, the ASC MHL check |

MIT licensed.
