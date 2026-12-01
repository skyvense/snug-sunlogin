import CoreGraphics
import Testing
@testable import SnugCore

// 手机屏在屏幕排布里的落点。2026-12-01 实测（日志 SnugSunlogin-22e0d725.log）：
// macOS 建虚拟屏时把它插到主屏左边、两块物理屏之间，左边的物理屏被顶开 540 点；
// 它上面的窗口跟着屏一起挪，Snug 再把窗口放回建屏前的全局坐标，结果窗口在屏上整体右移 540 点、左边空出一块。

@Suite("手机屏摆在排布最右边 DisplayPlacement")
struct DisplayPlacementTests {
    /// 报告人那台机器的真实排布：G27M7Pro 在 [-2560, 0]，DELL 主屏在 [0, 1440]，
    /// 手机屏被 macOS 插到 [-540, 0]：该摆到所有屏的最右边缘 (1440, 0)，纵向不动
    @Test("手机屏被插到两块物理屏之间：摆到最右边")
    func phoneBetweenPhysicalScreensGoesRight() {
        let phone = CGRect(x: -540, y: 0, width: 540, height: 950)
        let others = [
            CGRect(x: -2560, y: 0, width: 2560, height: 1440),
            CGRect(x: 0, y: 0, width: 1440, height: 2560),
        ]
        #expect(DisplayPlacement.rightEdgeOrigin(phone: phone, others: others) == CGPoint(x: 1440, y: 0))
    }

    /// 已经在最右边就保持原位（不动就是对的）
    @Test("手机屏已经在最右边：不动")
    func alreadyRightmostStays() {
        let phone = CGRect(x: 1440, y: 0, width: 540, height: 950)
        let others = [
            CGRect(x: -2560, y: 0, width: 2560, height: 1440),
            CGRect(x: 0, y: 0, width: 1440, height: 2560),
        ]
        #expect(DisplayPlacement.rightEdgeOrigin(phone: phone, others: others) == CGPoint(x: 1440, y: 0))
    }

    /// 纵向位置不动：只改横向
    @Test("只挪横向，纵向保持原位")
    func keepsVerticalPosition() {
        let phone = CGRect(x: -540, y: 100, width: 540, height: 950)
        let others = [CGRect(x: 0, y: 0, width: 1440, height: 2560)]
        #expect(DisplayPlacement.rightEdgeOrigin(phone: phone, others: others) == CGPoint(x: 1440, y: 100))
    }

    /// 多块手机屏：新的一块摆到之前那块的右边
    @Test("多块手机屏：新的摆到旧的右边")
    func secondPhoneGoesFurtherRight() {
        let phone = CGRect(x: -540, y: 0, width: 540, height: 950)
        let others = [
            CGRect(x: 0, y: 0, width: 1440, height: 2560),
            CGRect(x: 1440, y: 0, width: 540, height: 950),
        ]
        #expect(DisplayPlacement.rightEdgeOrigin(phone: phone, others: others) == CGPoint(x: 1980, y: 0))
    }

    /// 只有手机屏一块：没有别的屏可参照，保持原位
    @Test("没有别的屏：保持原位")
    func noOtherDisplaysStays() {
        let phone = CGRect(x: 0, y: 0, width: 540, height: 950)
        #expect(DisplayPlacement.rightEdgeOrigin(phone: phone, others: []) == CGPoint(x: 0, y: 0))
    }
}
