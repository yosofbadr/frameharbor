import { describe, expect, it } from "vitest";
import { cliCandidates, findCli } from "../src/cli/discovery";
import { fakeCli } from "./support";

const answering = (document: object) => fakeCli(`console.log(${JSON.stringify(JSON.stringify(document))});`);

describe("CLI discovery", () => {
  it("looks in the order the contract gives", () => {
    const discovered = [
      "/Applications/FrameHarbor.app/Contents/Helpers/frameharbor",
      "/Users/user/Applications/FrameHarbor.app/Contents/Helpers/frameharbor",
      "/opt/homebrew/bin/frameharbor",
      "/usr/local/bin/frameharbor",
      "/Users/user/.cargo/bin/frameharbor",
      "/Users/user/.local/bin/frameharbor",
    ];
    expect(cliCandidates(undefined, "/Users/user")).toEqual(discovered);
    expect(cliCandidates("/custom/frameharbor", "/Users/user")).toEqual(["/custom/frameharbor", ...discovered]);
  });

  it("skips missing, outdated and unusable binaries", async () => {
    const outdated = fakeCli(`console.error("unknown command"); process.exitCode = 64;`);
    const newer = answering({ version: "9.0.0", contract: 2 });
    const talkative = fakeCli(`console.log("frameharbor 0.0.3");`);
    const compatible = answering({ version: "0.1.0", contract: 1 });
    const candidates = ["/nowhere/frameharbor", outdated, newer, talkative, compatible];
    await expect(findCli(candidates)).resolves.toBe(compatible);
    await expect(findCli(candidates.slice(0, -1))).resolves.toBeNull();
  });

  it("stops at the first compatible binary", async () => {
    const probed: string[] = [];
    const probe = async (path: string) => probed.push(path) === 2;
    await expect(findCli(["a", "b", "c"], probe)).resolves.toBe("b");
    expect(probed).toEqual(["a", "b"]);
  });
});
