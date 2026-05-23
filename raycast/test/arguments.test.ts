import { describe, expect, it } from "vitest";
import * as args from "../src/cli/arguments";
import { createCli } from "../src/cli/client";
import { fakeCli } from "./support";

const AWKWARD = [`/Volumes/My "Card" 1`, "/Volumes/it's; rm -rf $HOME", "-rf", "--to=/etc", "a\nb", "日本 🎞"];

describe("arguments", () => {
  it.each(AWKWARD)("passes %j as one positional after --", (value) => {
    for (const list of [
      args.scanArguments(value),
      args.planArguments(value),
      args.ingestArguments(value),
      args.showArguments(value),
      args.verifyArguments(value),
      args.cancelArguments(value),
      args.configSetArguments("destinations", [value]),
    ]) {
      expect(list.slice(list.indexOf("--"))).toEqual(["--", value]);
    }
  });

  it.each(AWKWARD)("attaches the option value %j to its flag", (value) => {
    const options = { destinations: [value, "/b"], layout: value, name: value };
    const expected = [`--to=${value}`, "--to=/b", `--layout=${value}`, `--name=${value}`];
    expect(args.planArguments("/card", options)).toEqual(["plan", "--json", ...expected, "--", "/card"]);
    expect(args.layoutCheckArguments(value)).toContain(`--check=${value}`);
  });

  it("starts a detached ingest that notifies, and overrides the saved eject setting", () => {
    expect(args.ingestArguments("/card")).toEqual(["ingest", "--json", "--detach", "--notify", "--", "/card"]);
    expect(args.ingestArguments("/card", { eject: true })).toContain("--eject=true");
    expect(args.ingestArguments("/card", { eject: false })).toContain("--eject=false");
  });

  it("clears destinations with no values", () => {
    expect(args.configSetArguments("destinations", [])).toEqual(["config", "set", "--json", "destinations"]);
  });

  it("reaches the process unchanged, without a shell", async () => {
    const binary = fakeCli(`
      const template = JSON.stringify(process.argv.slice(2));
      console.log(JSON.stringify({ template, valid: true, example: null, error: null }));
    `);
    const check = await createCli(binary).checkLayout(`{date}/$(id) "x" 'y' \\ *`);
    expect(JSON.parse(check.template)).toEqual(["layouts", "--json", `--check={date}/$(id) "x" 'y' \\ *`]);
  });
});
