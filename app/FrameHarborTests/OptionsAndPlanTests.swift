import Foundation
import Testing

@Suite("Options and plan")
struct OptionsAndPlanTests {
    private let catalog: LayoutCatalog
    private let source: Source

    init() throws {
        catalog = try FixtureEngine().layouts()
        source = try #require(try FixtureEngine().sources().first)
    }

    @Test func storedTemplateMapsToItsPreset() throws {
        let options = IngestOptions(try FixtureEngine().configuration(), catalog: catalog)
        #expect(options.layout == "date-camera")
        #expect(options.destinations.count == 2)
    }

    @Test func nameIsSentOnlyWhenTheLayoutUsesIt() {
        var options = IngestOptions(destinations: ["/a"], layout: "date", name: " Lisbon ")
        #expect(options.request(for: source, catalog: catalog).name == nil)
        options.layout = "name-date"
        #expect(options.request(for: source, catalog: catalog).name == "Lisbon")
        options.name = "  "
        #expect(options.request(for: source, catalog: catalog).name == nil)
    }

    @Test func onlyVolumesAreEjected() {
        let options = IngestOptions(destinations: ["/a"], eject: true)
        #expect(options.request(for: source, catalog: catalog).eject)
        #expect(!options.request(for: Source(folder: "/tmp/x"), catalog: catalog).eject)
    }

    @Test func shootNameIsNotADefault() {
        #expect(!IngestOptions(name: "Lisbon").differs(from: IngestOptions()))
        #expect(IngestOptions(eject: true).differs(from: IngestOptions()))
    }

    @Test func savingOptionsKeepsTheManifestSetting() throws {
        var configuration = try FixtureEngine().configuration()
        configuration.mhl = false
        let saved = configuration.adopting(IngestOptions(destinations: ["/a"], layout: "date", eject: true))
        #expect(saved == Configuration(destinations: ["/a"], layout: "date", eject: true, mhl: false))
    }

    @Test func summaryUsesTheLargestDestination() throws {
        let plan: Plan = try FixtureEngine.decode("plan.json")
        let summary = PlanSummary(plan)
        #expect(summary.newFiles == 6)
        #expect(summary.existingFiles == 0)
        #expect(summary.bytesToCopy == 1_396_703_232)
        #expect(summary.breakdown.count == 2)
    }

    @Test func summaryHasNoBreakdownWhenDestinationsAgree() throws {
        var plan: Plan = try FixtureEngine.decode("plan.json")
        plan.destinations.removeLast()
        let summary = PlanSummary(plan)
        #expect(summary.newFiles == 4)
        #expect(summary.existingFiles == 2)
        #expect(summary.breakdown.isEmpty)
    }

    @Test func problemsGoToTheirDestination() throws {
        var plan: Plan = try FixtureEngine.decode("plan.json")
        plan.problems.append(Problem(code: "source_empty", message: "Empty.", destination: nil))
        #expect(plan.problems(at: "/Volumes/Backup/Ingest").map(\.code) == ["not_enough_space"])
        #expect(plan.problems(at: "/Volumes/Photos SSD/Ingest").isEmpty)
        #expect(plan.generalProblems.map(\.code) == ["source_empty"])
    }
}
