import XCTest
@testable import UsageCore

final class LoginItemTests: XCTestCase {
    func testOnlyARealInstalledCopyCanBeRegistered() {
        XCTAssertNil(loginItemBlocker(bundlePath: "/Applications/ClaudeUsageWidget.app"))
        XCTAssertNotNil(loginItemBlocker(bundlePath: "/private/var/folders/x/T/AppTranslocation/ABC/d/ClaudeUsageWidget.app"))
        XCTAssertNotNil(loginItemBlocker(bundlePath: "/Users/someone/project/.build/debug"))
    }

    func testTheNoteSaysWhatToDo() {
        XCTAssertNil(loginItemNote(.off, blocker: nil))
        XCTAssertNil(loginItemNote(.on, blocker: nil))
        XCTAssertEqual(loginItemNote(.needsApproval, blocker: nil), "Allow it in System Settings → Login Items")
        XCTAssertEqual(loginItemNote(.off, blocker: "Move it"), "Move it")
    }
}

final class CompactCardTests: XCTestCase {
    func testCompactOnlyWhenTheCardWouldNotFit() {
        XCTAssertFalse(CompactCard.isCompact(screenHeight: 875, override: nil))
        XCTAssertTrue(CompactCard.isCompact(screenHeight: 700, override: nil))
        XCTAssertFalse(CompactCard.isCompact(screenHeight: nil, override: nil))
    }

    func testSettingsRowsAreCappedOnlyOnASmallScreen() {
        XCTAssertNil(CompactCard.settingsRowsHeight(screenHeight: 875, override: nil))
        XCTAssertNil(CompactCard.settingsRowsHeight(screenHeight: nil, override: nil))
        XCTAssertEqual(CompactCard.settingsRowsHeight(screenHeight: 875, override: "700"), 525)
        XCTAssertEqual(CompactCard.settingsRowsHeight(screenHeight: 200, override: nil), 160)
    }

    func testTheTestSwitchStandsInForTheScreen() {
        XCTAssertTrue(CompactCard.isCompact(screenHeight: 875, override: "600"))
        XCTAssertFalse(CompactCard.isCompact(screenHeight: 600, override: "900"))
        for junk in ["", "tall", "-5", "0"] {
            XCTAssertFalse(CompactCard.isCompact(screenHeight: 875, override: junk), junk)
        }
    }
}
