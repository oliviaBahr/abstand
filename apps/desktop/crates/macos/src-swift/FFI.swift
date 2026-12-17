import AppKit
import SwiftRs

@_cdecl("abstand_macos_apply_window_liquid_glass")
public func abstandMacosApplyWindowLiquidGlass(windowPtr: Int) -> Bool {
    return WindowLiquidGlass.apply(windowPtr: windowPtr)
}

@_cdecl("abstand_macos_apply_window_opaque_background")
public func abstandMacosApplyWindowOpaqueBackground(windowPtr: Int) -> Bool {
    return WindowOverlay.applyOpaqueBackground(windowPtr: windowPtr)
}

@_cdecl("abstand_macos_apply_window_normal_level")
public func abstandMacosApplyWindowNormalLevel(
    windowPtr: Int,
    orderFront: Bool
) -> Bool {
    return WindowLevel.applyWindowNormalLevel(
        windowPtr: windowPtr,
        orderFront: orderFront
    )
}

@_cdecl("abstand_macos_apply_window_floating_level")
public func abstandMacosApplyWindowFloatingLevel(
    windowPtr: Int,
    orderFront: Bool
) -> Bool {
    return WindowLevel.applyWindowFloatingLevel(
        windowPtr: windowPtr,
        orderFront: orderFront
    )
}

@_cdecl("abstand_macos_apply_window_screen_saver_level")
public func abstandMacosApplyWindowScreenSaverLevel(
    windowPtr: Int,
    orderFront: Bool
) -> Bool {
    return WindowLevel.applyWindowScreenSaverLevel(
        windowPtr: windowPtr,
        orderFront: orderFront
    )
}

@_cdecl("abstand_macos_apply_window_normal_overlay_behavior")
public func abstandMacosApplyWindowNormalOverlayBehavior(
    windowPtr: Int,
    orderFront: Bool
) -> Bool {
    return WindowOverlay.applyWindowNormalOverlayBehavior(
        windowPtr: windowPtr,
        orderFront: orderFront
    )
}

@_cdecl("abstand_macos_apply_window_floating_overlay_behavior")
public func abstandMacosApplyWindowFloatingOverlayBehavior(
    windowPtr: Int,
    orderFront: Bool
) -> Bool {
    return WindowOverlay.applyWindowFloatingOverlayBehavior(
        windowPtr: windowPtr,
        orderFront: orderFront
    )
}

@_cdecl("abstand_macos_apply_window_screen_overlay_behavior")
public func abstandMacosApplyWindowScreenOverlayBehavior(windowPtr: Int) -> Bool
{
    return WindowOverlay.applyWindowScreenOverlayBehavior(windowPtr: windowPtr)
}

@_cdecl("abstand_macos_activate_app_by_pid")
public func abstandMacosActivateAppByPid(pid: Int32) -> Bool {
    return FfiMainActorBridge.run {
        let app = NSRunningApplication(processIdentifier: pid_t(pid))
        return app?.activate(options: [
            .activateAllWindows, .activateIgnoringOtherApps,
        ]) ?? false
    }
}

@_cdecl("abstand_macos_get_system_font_size")
public func abstandMacosGetSystemFontSize() -> Double {
    return Double(NSFont.systemFontSize)
}

@_cdecl("abstand_macos_get_small_system_font_size")
public func abstandMacosGetSmallSystemFontSize() -> Double {
    return Double(NSFont.smallSystemFontSize)
}

@_cdecl("abstand_macos_is_app_running")
public func abstandMacosIsAppRunning(
    bundleIdentifier: SRString,
    excludedPid: Int32
) -> Bool {
    let bundleIdentifier = bundleIdentifier.toString()
    return bundleTreeApps(bundleIdentifier).contains { app in
        app.processIdentifier != pid_t(excludedPid)
    }
}

@_cdecl("abstand_macos_app_is_hosted_by")
public func abstandMacosAppIsHostedBy(
    bundleIdentifier: SRString,
    hostBundleIdentifier: SRString
) -> Bool {
    let bundleIdentifier = bundleIdentifier.toString()
    let hostBundleIdentifier = hostBundleIdentifier.toString()
    if bundleIdentifier.isEmpty
        || hostBundleIdentifier.isEmpty
        || bundleIdentifier == hostBundleIdentifier
    {
        return false
    }

    let hostRoots = runningApps(hostBundleIdentifier).compactMap {
        $0.bundleURL?.standardizedFileURL
    }
    if hostRoots.isEmpty {
        return false
    }

    return runningApps(bundleIdentifier).contains { app in
        guard let url = app.bundleURL?.standardizedFileURL else {
            return false
        }
        return hostRoots.contains { root in
            url.path.hasPrefix(root.path + "/")
        }
    }
}

@_cdecl("abstand_macos_request_app_quit")
public func abstandMacosRequestAppQuit(
    bundleIdentifier: SRString
) -> Int32 {
    return quitApps(bundleTreeApps(bundleIdentifier.toString())) { app in
        app.terminate()
    }
}

@_cdecl("abstand_macos_force_app_quit")
public func abstandMacosForceAppQuit(
    bundleIdentifier: SRString
) -> Int32 {
    return quitApps(bundleTreeApps(bundleIdentifier.toString())) { app in
        app.forceTerminate()
    }
}

private func runningApps(_ bundleIdentifier: String) -> [NSRunningApplication] {
    return NSRunningApplication
        .runningApplications(withBundleIdentifier: bundleIdentifier)
        .filter { app in !app.isTerminated }
}

/// The app plus helpers whose bundles live inside it, such as Steam Helper.
private func bundleTreeApps(_ bundleIdentifier: String) -> [NSRunningApplication] {
    let roots = runningApps(bundleIdentifier)
    let rootURLs = roots.compactMap { $0.bundleURL?.standardizedFileURL }
    if rootURLs.isEmpty {
        return roots
    }

    let nested = NSWorkspace.shared.runningApplications.filter { app in
        guard !app.isTerminated, let url = app.bundleURL?.standardizedFileURL else {
            return false
        }
        if roots.contains(where: { $0.processIdentifier == app.processIdentifier }) {
            return false
        }
        return rootURLs.contains { root in
            url.path.hasPrefix(root.path + "/")
        }
    }
    return roots + nested
}

private func quitApps(
    _ apps: [NSRunningApplication],
    _ quit: (NSRunningApplication) -> Bool
) -> Int32 {
    if apps.isEmpty {
        return 0
    }

    var quitCount: Int32 = 0
    for app in apps {
        if quit(app) {
            quitCount += 1
        }
    }

    if quitCount == 0 {
        return -1
    }

    return quitCount
}

@_cdecl("abstand_macos_apply_status_item_appearance")
public func abstandMacosApplyStatusItemAppearance(
    statusItemPtr: Int,
    activeDotVisible: Bool
) -> Bool {
    return TrayStatusItemAppearance.apply(
        statusItemPtr: statusItemPtr,
        activeDotVisible: activeDotVisible
    )
}

@_cdecl("abstand_macos_order_overlay_above_target")
public func abstandMacosOrderOverlayAboveTarget(
    windowPtr: Int,
    targetWindowId: UInt32,
    targetProcessId: Int32,
    top: Double,
    left: Double,
    bottom: Double,
    right: Double
) -> Bool {
    return WindowOverlay.orderAboveTarget(
        windowPtr: windowPtr,
        targetWindowId: targetWindowId,
        targetProcessId: targetProcessId,
        inset: NSEdgeInsets(top: top, left: left, bottom: bottom, right: right)
    )
}

@_cdecl("abstand_macos_detach_overlay")
public func abstandMacosDetachOverlay(windowPtr: Int) -> Bool {
    return WindowOverlay.detach(windowPtr: windowPtr)
}
