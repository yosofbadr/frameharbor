import { chmodSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { onTestFinished } from "vitest";
import type { Decoder } from "../src/cli/decode";

const FIXTURES = join(__dirname, "../../fixtures");

export const fixtureText = (name: string): string => readFileSync(join(FIXTURES, name), "utf8");

export const fixture = <T>(name: string, decoder: Decoder<T>): T => decoder(JSON.parse(fixtureText(name)), "");

/** Writes an executable Node script that stands in for the frameharbor binary. */
export function fakeCli(script: string): string {
  const folder = mkdtempSync(join(tmpdir(), "frameharbor-raycast-"));
  onTestFinished(() => rmSync(folder, { recursive: true, force: true }));
  const path = join(folder, "frameharbor");
  writeFileSync(path, `#!${process.execPath}\n${script}\n`);
  chmodSync(path, 0o755);
  return path;
}
