import { describe, expect, it } from "vitest";
import { createCli } from "../src/cli/client";
import { CliError, describeError, isAbort } from "../src/cli/errors";
import { fakeCli, fixtureText } from "./support";

const printing = (text: string, exitCode = 0) =>
  fakeCli(`process.stdout.write(${JSON.stringify(text)}); process.exitCode = ${exitCode};`);

describe("one document", () => {
  it("keeps a plan that exits 1 because it has problems", async () => {
    const plan = await createCli(printing(fixtureText("plan.json"), 1)).plan("/card");
    expect(plan.ready).toBe(false);
    expect(plan.problems[0]?.code).toBe("not_enough_space");
  });

  it("turns an error document into an error that carries its problems", async () => {
    const error = await createCli(printing(fixtureText("error.json"), 1))
      .startIngest("/card")
      .catch((cause) => cause);
    expect(error).toBeInstanceOf(CliError);
    expect(error).toMatchObject({ code: "not_ready", problems: [{ code: "not_enough_space" }] });
    expect(describeError(error)).toEqual({
      title: "The ingest cannot start yet",
      message: "Backup needs 1.4 GB but has 1 MB free.",
    });
  });

  it("accepts a report whose own error field is text", async () => {
    const report = { ...JSON.parse(fixtureText("report.json")), outcome: "failed", error: "The card was removed." };
    await expect(createCli(printing(JSON.stringify(report))).report("x")).resolves.toMatchObject({ outcome: "failed" });
  });

  it.each([
    ["text", "not json"],
    ["a truncated document", '{"sources": [{"path"'],
    ["the wrong document", '{"jobs": []}'],
  ])("rejects %s", async (_, output) => {
    await expect(createCli(printing(output)).sources()).rejects.toMatchObject({ code: "bad_output" });
  });

  it("reports stderr when stdout is empty", async () => {
    const binary = fakeCli(`console.error("error: disk on fire"); process.exitCode = 1;`);
    await expect(createCli(binary).sources()).rejects.toMatchObject({ message: "disk on fire" });
  });

  it("reports a binary that is gone", async () => {
    await expect(createCli("/nowhere/frameharbor").sources()).rejects.toMatchObject({ code: "not_runnable" });
  });

  it("stops the process when aborted", async () => {
    const controller = new AbortController();
    const scan = createCli(fakeCli("setInterval(() => {}, 1000);")).scan("/card", controller.signal);
    controller.abort();
    expect(isAbort(await scan.catch((error) => error))).toBe(true);
  });
});

describe("verify events", () => {
  it("reports progress and returns the result even though problems exit 1", async () => {
    const fractions: number[] = [];
    const cli = createCli(printing(fixtureText("verify.ndjson"), 1));
    const result = await cli.verify("x", (fraction) => fractions.push(fraction));
    expect(fractions).toEqual([0.42]);
    expect(result.missing).toHaveLength(1);
  });

  it("fails when the stream ends before the result", async () => {
    const started = fixtureText("verify.ndjson").split("\n")[0] ?? "";
    await expect(createCli(printing(started)).verify("x", () => {})).rejects.toThrow("before it finished");
  });

  it("passes on an error document", async () => {
    const output = JSON.stringify({ error: { code: "report_not_found", message: "No report x" } });
    await expect(createCli(printing(output, 1)).verify("x", () => {})).rejects.toMatchObject({
      code: "report_not_found",
    });
  });

  it("fails on an unreadable line and stops the process", async () => {
    const binary = fakeCli(`console.log("oops"); setInterval(() => {}, 1000);`);
    await expect(createCli(binary).verify("x", () => {})).rejects.toMatchObject({ code: "bad_output" });
  });

  it("can be stopped", async () => {
    const controller = new AbortController();
    const line = JSON.stringify({ event: "progress", fraction: 0.1, files_done: 0, files_total: 1 });
    const binary = fakeCli(`console.log(${JSON.stringify(line)}); setInterval(() => {}, 1000);`);
    const verify = createCli(binary).verify("x", () => controller.abort(), controller.signal);
    expect(isAbort(await verify.catch((error) => error))).toBe(true);
  });
});
