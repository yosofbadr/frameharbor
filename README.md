<img src="docs/images/icon.png" width="96" alt="FrameHarbor logo">

# FrameHarbor

Copy a camera card to one or more drives and know every copy is good. FrameHarbor checks each file against the card, keeps a report, and never writes to the card. See more on the [FrameHarbor website](https://frameharbor.yosofbadr.com).

![A card in FrameHarbor](docs/images/card.png)

## How to use it

Put a card in, pick where it goes, and start the ingest. When it says verified, the card is safe to reuse.

- **The Mac app** shows what's on the card, the plan before anything is copied, live progress and a report for every ingest.
- **The [Raycast extension](raycast)** ingests a card with one key and lets you browse and re-check past ingests.
- **The `frameharbor` command** does everything the app does. Run `frameharbor --help` to see it all.
- **Your coding agent** can offload a card for you, with the [MCP server](docs/mcp.md) or the [skill](skills/frameharbor).

## Install

You need macOS 26 on Apple silicon.

**Mac app:** download from [Releases](https://github.com/yosofbadr/frameharbor/releases/latest) or install with [Homebrew](https://brew.sh):

```sh
brew install --cask yosofbadr/tap/frameharbor
```

It isn't notarized yet, so the first time you open it, allow it under System Settings → Privacy & Security.

**CLI and MCP server:**

```sh
brew install yosofbadr/tap/frameharbor
npx skills add yosofbadr/frameharbor   # optional: agent skill
frameharbor ingest /Volumes/EOS_DIGITAL --to ~/Pictures/Cards --to /Volumes/Backup
```

The Raycast extension isn't in the Store yet. Clone this repo and run `just raycast-dev` to load it.

## Good to know

- A copy counts only after it is read back from the drive and matches the card.
- Nothing on a drive is ever overwritten. A file whose name is taken gets `-2`.
- Every drive gets a report and an [ASC MHL](https://github.com/ascmitc/mhl-specification) manifest, so you can check it again later on any Mac.
- An ingest keeps running when you close the app or Raycast.
- Optional anonymous usage and error stats are off by default (Settings → General). You can send feedback anytime from Help → Send Feedback.
- FrameHarbor is new and has mostly been tested on simulated cards. Read the report before you format one.

## Develop

You need Xcode, Rust and [just](https://just.systems). Run `just setup` once. `just dev` builds the app and opens it, `just card` mounts a fake camera card to try it on, and `just check` runs every check.

[How it works](docs/how-it-works.md) · [MCP server](docs/mcp.md) · More tools by [Yosof Badr](https://yosofbadr.com).
