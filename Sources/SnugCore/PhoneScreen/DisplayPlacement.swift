import CoreGraphics

/// 手机屏在屏幕排布里的落点。
///
/// 2026-12-01 实测（日志 SnugSunlogin-22e0d725.log）：macOS 建虚拟屏时把它插到主屏左边、
/// 两块物理屏之间，左边的物理屏被顶开 540 点；它上面的窗口跟着屏一起挪，
/// Snug 再把窗口放回建屏前的全局坐标，结果窗口在屏上整体右移 540 点、左边空出一块。
/// 退出 Snug 撤掉屏后，物理屏移回去、放回也对得上，所以全恢复。
/// 所以手机屏必须摆在排布最右边，别的屏的原点才不动。
public enum DisplayPlacement {
    /// 手机屏该摆的原点：所有别的屏的最右边缘，纵向不动。
    /// 别的屏没有（只有手机屏）就保持原位。
    public static func rightEdgeOrigin(phone: CGRect, others: [CGRect]) -> CGPoint {
        guard let right = others.map(\.maxX).max() else { return phone.origin }
        return CGPoint(x: right, y: phone.origin.y)
    }
}
