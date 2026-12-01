import CoreGraphics
import Foundation
import Testing
@testable import SnugCore

// 建屏后把手机屏摆到排布最右边（2026-12-01 的故障：macOS 把它插到主屏左边、两块物理屏之间，
// 左边的物理屏被顶开 540 点，它上面的窗口跟着挪，Snug 再按建屏前的全局坐标放回，
// 结果窗口在屏上整体右移、左边空出一块；退出 Snug 撤掉屏后全恢复）

@Suite("建屏后把手机屏摆到排布最右边 PhoneDesk")
@MainActor
struct PhoneDeskPinTests {
    @Test("加屏：建好手机屏后先摆到排布最右边，再放回窗口")
    func addScreenPinsPhoneToRight() async throws {
        let rig = try Rig()
        rig.desk.setWanted(true)
        await rig.desk.idle()
        #expect(rig.journal.all == ["snapshot", "create", "pin 101", "restore"])
        #expect(rig.desk.state.screen == .ready(101))
    }

    @Test("摆过去失败：不卡住建屏，照样就绪、放回窗口")
    func pinFailureDoesNotBlockCreate() async throws {
        let rig = try Rig()
        rig.displays.pinFails = true
        rig.desk.setWanted(true)
        await rig.desk.idle()
        #expect(rig.journal.all == ["snapshot", "create", "restore"])
        #expect(rig.displays.pinAttempts == [101])
        #expect(rig.desk.state.screen == .ready(101))
    }

    @Test("配置变了：手机屏漂出最右边就摆回去，已经在最右边就不动；连着来几次只摆一回")
    func displaysChangedRepinsDriftedPhone() async throws {
        let rig = try Rig()
        await rig.ready()
        rig.displays.pinned.remove(101)   // 模拟 macOS 又把它漂回物理屏中间
        rig.displays.pinAttempts = []
        rig.journal.clear()
        rig.desk.displaysChanged()
        rig.desk.displaysChanged()
        await rig.desk.idle()
        #expect(rig.journal.all == ["pin 101"])
        #expect(rig.displays.pinAttempts == [101, 101])
    }

    @Test("没有手机屏时配置变了：不摆")
    func displaysChangedWithoutPhoneDoesNothing() async throws {
        let rig = try Rig()
        rig.desk.displaysChanged()
        await rig.desk.idle()
        #expect(rig.journal.all.isEmpty)
        #expect(rig.displays.pinAttempts.isEmpty)
    }
}
