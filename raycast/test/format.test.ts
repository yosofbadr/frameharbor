import { describe, expect, it } from "vitest";
import * as format from "../src/lib/format";

describe("sizes", () => {
  it.each([
    [0, "0 bytes"],
    [1, "1 byte"],
    [999, "999 bytes"],
    [4096, "4 KB"],
    [999_600, "1 MB"],
    [1_048_576, "1 MB"],
    [57_671_680, "57.7 MB"],
    [999_960_000, "1 GB"],
    [1_396_703_232, "1.4 GB"],
    [1_000_204_886_016, "1 TB"],
  ])("shows %d as %s", (bytes, text) => expect(format.formatBytes(bytes)).toBe(text));
});

describe("progress", () => {
  it("never shows 100% early or leaves the 0 to 100 range", () => {
    expect([0.999, 1, 1.2, -1].map(format.formatPercent)).toEqual(["99%", "100%", "100%", "0%"]);
  });

  it.each([
    [0.2, "under 1 s"],
    [7.4, "7 s"],
    [59.7, "1 min"],
    [322.1, "5 min 22 s"],
    [3599.6, "1 h"],
    [7170, "2 h"],
    [3840, "1 h 4 min"],
  ])("shows %d seconds as %s", (seconds, text) => expect(format.formatDuration(seconds)).toBe(text));
});

describe("dates", () => {
  const now = new Date(2026, 4, 13, 0, 30);

  it("names recent days", () => {
    expect(format.formatDayHeading(new Date(2026, 4, 13, 0, 5), now)).toBe("Today");
    expect(format.formatDayHeading(new Date(2026, 4, 12, 23, 55), now)).toBe("Yesterday");
    expect(format.formatDayHeading(new Date(2026, 4, 9, 12), now)).toBe("Saturday, May 9, 2026");
  });

  it("collapses a range within one day", () => {
    const noon = new Date(2026, 4, 10, 12);
    expect(format.formatDateRange(noon, new Date(2026, 4, 10, 18))).toBe("May 10, 2026");
    expect(format.formatDateRange(noon, new Date(2026, 4, 11, 9))).toMatch(/^May 10\s*–\s*11, 2026$/);
  });
});

describe("places", () => {
  it("calls a destination by its drive, or its folder on the boot drive", () => {
    expect(format.placeName("/Volumes/Photos SSD/Ingest/2026")).toBe("Photos SSD");
    expect(format.placeName("/Users/user/Pictures")).toBe("Pictures");
    expect(format.placeNames(["/Volumes/A/x", "/Volumes/B/y"])).toBe("A and B");
  });

  it("shortens only the home folder itself", () => {
    expect(format.shortPath("/Users/user/Pictures", "/Users/user")).toBe("~/Pictures");
    expect(format.shortPath("/Users/username/Pictures", "/Users/user")).toBe("/Users/username/Pictures");
  });
});

describe("untrusted names", () => {
  it.each([
    ["![x](https://evil.example/p.png)", "\\!\\[x\\]\\(https\\:\\/\\/evil\\.example\\/p\\.png\\)"],
    ["<img src=x>", "\\<img src\\=x\\>"],
    ["A_B*C*`d`", "A\\_B\\*C\\*\\`d\\`"],
    ["a\\*b", "a\\\\\\*b"],
    ["Card\n# Title", "Card \\# Title"],
    ["Été 日本", "Été 日本"],
  ])("escapes %j", (name, escaped) => expect(format.escapeMarkdown(name)).toBe(escaped));

  it("flattens line breaks and direction overrides", () => {
    expect(format.oneLine("IMG\u202Egpj.exe\r\n\u0007x")).toBe("IMG gpj.exe x");
  });
});
