import Foundation
import Testing

@Suite("Links")
struct DeepLinkTests {
    @Test func sourceLinkDecodesItsPath() throws {
        let url = try #require(URL(string: "frameharbor://source?path=%2FVolumes%2FEOS%20DIGITAL%20%26%201"))
        #expect(DeepLink(url) == .source(path: "/Volumes/EOS DIGITAL & 1"))
    }

    @Test func reportLink() throws {
        let url = try #require(URL(string: "frameharbor://report/20260513-141502-x7k2"))
        #expect(DeepLink(url) == .report(jobID: "20260513-141502-x7k2"))
    }

    @Test(arguments: [
        "frameharbor://source", "frameharbor://source?path=relative", "frameharbor://report/",
        "frameharbor://report/../../etc", "frameharbor://other/1", "https://report/20260513-141502-x7k2",
    ])
    func malformedLinksAreRefused(_ text: String) throws {
        #expect(DeepLink(try #require(URL(string: text))) == nil)
    }

    @Test(arguments: [DeepLink.source(path: "/Volumes/A+B é/#1"), .report(jobID: "20260513-141502-x7k2")])
    func linksRoundTrip(_ link: DeepLink) {
        #expect(DeepLink(link.url) == link)
    }

    @Test(arguments: [SidebarItem.source("/Volumes/A:B"), .job("x"), .report("y")])
    func sidebarSelectionRoundTrips(_ item: SidebarItem) {
        #expect(SidebarItem(rawValue: item.rawValue) == item)
    }
}
