import { readdirSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import type { Decoder } from "../src/cli/decode";
import * as documents from "../src/cli/documents";
import { fixture, fixtureText } from "./support";

const DECODERS: Record<string, Decoder<unknown>> = {
  "config.json": documents.configDocument,
  "error.json": documents.errorDocument,
  "history.json": documents.historyDocument,
  "layouts.json": documents.layoutsDocument,
  "plan.json": documents.planDocument,
  "report.json": documents.reportDocument,
  "scan.json": documents.scanDocument,
  "sources.json": documents.sourcesDocument,
  "status.json": documents.statusDocument,
};

describe("fixtures", () => {
  it("has a decoder for every JSON document", () => {
    const names = readdirSync(join(__dirname, "../../fixtures")).filter((name) => name.endsWith(".json"));
    expect(names.sort()).toEqual(Object.keys(DECODERS).sort());
  });

  it.each(Object.entries(DECODERS))("accepts %s", (name, decoder) => {
    expect(() => fixture(name, decoder)).not.toThrow();
  });

  it("reads every verify event", () => {
    const events = fixtureText("verify.ndjson")
      .trim()
      .split("\n")
      .map((line) => documents.verifyEvent(JSON.parse(line), ""));
    expect(events.map(({ event }) => event)).toEqual(["other", "progress", "finished"]);
    expect(events.at(-1)).toMatchObject({
      result: { checked: 4, ok: 3, missing: [{ destination: "/Volumes/Photos SSD/Ingest" }] },
    });
  });

  it("reads the report carried by the last ingest event", () => {
    const last = JSON.parse(fixtureText("ingest.ndjson").trim().split("\n").at(-1) ?? "");
    expect(documents.historyDocument({ reports: [last.report] }, "").reports[0]?.outcome).toBe("incomplete");
  });
});

describe("malformed documents", () => {
  const [validJob] = JSON.parse(fixtureText("status.json")).jobs;

  it.each([
    ["null", null],
    ["a list", []],
    ["a missing list", {}],
    ["an object where the list belongs", { jobs: {} }],
    ["a number sent as text", { jobs: [{ ...validJob, progress: { ...validJob.progress, fraction: "0.3" } }] }],
    ["an unknown phase", { jobs: [{ ...validJob, progress: { ...validJob.progress, phase: "erasing" } }] }],
    ["a date that is not a date", { jobs: [{ ...validJob, started_at: "yesterday" }] }],
    ["a source without a path", { jobs: [{ ...validJob, source: { ...validJob.source, path: undefined } }] }],
  ])("rejects %s", (_, value) => {
    expect(() => documents.statusDocument(value, "")).toThrow(/should be/);
  });

  it("names the field that is wrong", () => {
    const value = { jobs: [validJob, { ...validJob, job_id: 7 }] };
    expect(() => documents.statusDocument(value, "")).toThrow("jobs[1].job_id should be a string");
  });

  it("does not take fields from the prototype", () => {
    expect(() => documents.versionDocument(Object.create({ version: "1", contract: 1 }), "")).toThrow();
  });
});
