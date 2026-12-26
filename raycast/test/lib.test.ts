import { describe, expect, it, vi } from "vitest";
import * as documents from "../src/cli/documents";
import type { Job, ReportFile, Source } from "../src/cli/documents";
import { failuresFirst, fileStatus, groupByDay, searchFiles } from "../src/lib/history";
import { defaultsToValues, valuesToDefaults } from "../src/lib/ingest-form";
import { outcomeSentence, summaryText } from "../src/lib/outcomes";
import { decideQuickIngest } from "../src/lib/quick-ingest";
import { buildSections, endedJobs, progressParts, trackJob } from "../src/lib/rows";
import { ejectFailureReason } from "../src/lib/volumes";
import { fixture } from "./support";

vi.mock("@raycast/api", () => ({ Color: {}, Icon: {} }));

const { sources } = fixture("sources.json", documents.sourcesDocument);
const { jobs } = fixture("status.json", documents.statusDocument);
const { reports } = fixture("history.json", documents.historyDocument);
const { layouts } = fixture("layouts.json", documents.layoutsDocument);
const config = fixture("config.json", documents.configDocument);
const report = fixture("report.json", documents.reportDocument);

const card = sources[0] as Source;
const ssd = sources[1] as Source;
const job = jobs[0] as Job;
const at = (source: Source, path: string): Source => ({ ...source, path });

describe("source rows", () => {
  it("attaches a job to the source it reads", () => {
    const sections = buildSections(sources, jobs);
    expect(sections.cards).toEqual([{ source: card, job }]);
    expect(sections.volumes).toEqual([{ source: ssd, job: null }]);
    expect(sections.folders).toEqual([]);
  });

  it("lists a job whose source is not a mounted volume", () => {
    const folderJob = { ...job, source: { ...at(card, "/Users/user/Card"), is_volume: false } };
    const sections = buildSections(sources, [folderJob]);
    expect(sections.cards[0]?.job).toBeNull();
    expect(sections.folders).toEqual([{ source: folderJob.source, job: folderJob }]);
  });

  it("shows percentage, speed and time left once they are known", () => {
    expect(progressParts(job)).toEqual(["31%", "183.5 MB/s", "6 s left"]);
    const early = { ...job, progress: { ...job.progress, fraction: 0, bytes_per_sec: null, eta_secs: null } };
    expect(progressParts(early)).toEqual(["0%"]);
    expect(progressParts({ ...job, progress: { ...job.progress, phase: "finishing", fraction: 1 } })).toEqual(["100%"]);
  });

  it("notices which jobs ended between two polls", () => {
    const other = { ...job, job_id: "other" };
    expect(endedJobs([job, other].map(trackJob), [other])).toEqual([{ jobId: job.job_id, sourceName: "EOS_DIGITAL" }]);
    expect(endedJobs([], [job])).toEqual([]);
  });
});

describe("quick ingest", () => {
  it("starts with exactly one card and a destination", () => {
    expect(decideQuickIngest(sources, [], config)).toEqual({ action: "start", source: card });
  });

  it("lets the user choose otherwise", () => {
    const choose = { action: "choose" };
    expect(decideQuickIngest([ssd], [], config)).toEqual(choose);
    expect(decideQuickIngest([...sources, at(card, "/Volumes/A7IV")], [], config)).toEqual(choose);
    expect(decideQuickIngest(sources, [], { ...config, destinations: [] })).toEqual(choose);
  });

  it("does not start the same card twice", () => {
    expect(decideQuickIngest(sources, jobs, config)).toEqual({ action: "already-running", job });
  });
});

describe("saved defaults", () => {
  it("survive a trip through the form, including a third destination", () => {
    const saved = { destinations: ["/a", "/b", "/c"], layout: "{card}/{day}", eject: true };
    expect(valuesToDefaults(defaultsToValues(saved, layouts))).toEqual(saved);
  });

  it("recognise a preset stored as its template", () => {
    expect(defaultsToValues(config, layouts)).toMatchObject({ layout: "date-camera", template: "" });
  });
});

describe("reports", () => {
  it("are grouped by the day they started", () => {
    const now = new Date(reports[0]?.started_at ?? 0);
    const days = groupByDay([...reports.slice(0, 1), ...reports], now);
    expect(days.map(({ reports: ofDay }) => ofDay.length)).toEqual([2, 1]);
    expect(days[0]?.heading).toBe("Today");
  });

  it("say what happened without promising anything about the card", () => {
    const sentences = (["verified", "incomplete", "cancelled", "failed"] as const).map((outcome) =>
      outcomeSentence({ ...report, outcome }),
    );
    expect(sentences[0]).toBe("3 files copied and verified, 2 already there");
    expect(sentences[1]).toBe("1 file of 6 failed");
    expect([...sentences, summaryText(report)].join(" ")).not.toMatch(/safe|erase|format/i);
  });

  it("say so when nothing had to be copied", () => {
    const totals = { ...report.totals, verified: 0, existing: report.totals.files, failed: 0 };
    expect(outcomeSentence({ ...report, outcome: "verified", totals })).toBe("Every file was already there");
  });

  it("copy as a summary that names every destination", () => {
    const text = summaryText(reports[1] ?? report);
    expect(text).toContain("Untitled (Sony ILCE-7M4): Verified");
    expect(text).toContain("To /Volumes/Photos SSD/Ingest\nTo /Volumes/Backup/Ingest");
  });

  it("list failures first and keep the rest in order", () => {
    const names = failuresFirst(report.files).map(({ path }) => path.split("/").at(-1));
    expect(names.slice(0, 3)).toEqual(["IMG_0002.JPG", "IMG_0001.CR3", "IMG_0001.JPG"]);
  });

  it("treat a file as failed when any copy failed", () => {
    const [copy] = report.files[0]?.copies ?? [];
    const file = { ...report.files[0], copies: [copy, { ...copy, status: "failed" }] } as ReportFile;
    expect(fileStatus(file)).toBe("failed");
  });

  it("can be searched by name, kind and status together", () => {
    expect(searchFiles(report.files, "0002 failed").map(({ path }) => path)).toEqual(["DCIM/100CANON/IMG_0002.JPG"]);
    expect(searchFiles(report.files, "VIDEO")).toHaveLength(1);
    expect(searchFiles(report.files, "  ")).toHaveLength(6);
  });
});

describe("eject failures", () => {
  it("explain a busy volume and pass anything else on", () => {
    const busy = { stderr: "Volume EOS on disk4 failed to eject: dissented by PID 312 (/usr/bin/x)" };
    expect(ejectFailureReason(busy)).toMatch(/Another app is using it/);
    expect(ejectFailureReason({ stderr: "Unable to find disk\n" })).toBe("Unable to find disk");
    expect(ejectFailureReason(undefined)).toBe("macOS did not give a reason.");
  });
});
