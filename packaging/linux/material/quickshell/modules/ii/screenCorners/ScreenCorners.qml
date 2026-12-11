import qs
import qs.modules.common
import qs.modules.common.widgets
import qs.modules.friday
import qs.services
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Quickshell
import Quickshell.Wayland
import Quickshell.Hyprland

Scope {
    id: screenCorners
    readonly property Toplevel activeWindow: ToplevelManager.activeToplevel
    property var actionForCorner: ({
            [RoundCorner.CornerEnum.TopLeft]: () => GlobalStates.sidebarLeftOpen = !GlobalStates.sidebarLeftOpen,
            [RoundCorner.CornerEnum.BottomLeft]: () => GlobalStates.sidebarLeftOpen = !GlobalStates.sidebarLeftOpen,
            [RoundCorner.CornerEnum.TopRight]: () => GlobalStates.sidebarRightOpen = !GlobalStates.sidebarRightOpen,
            [RoundCorner.CornerEnum.BottomRight]: () => GlobalStates.sidebarRightOpen = !GlobalStates.sidebarRightOpen
        })
    property var openActionForCorner: ({
            [RoundCorner.CornerEnum.TopLeft]: () => GlobalStates.sidebarLeftOpen = true,
            [RoundCorner.CornerEnum.BottomLeft]: () => GlobalStates.sidebarLeftOpen = true,
            [RoundCorner.CornerEnum.TopRight]: () => GlobalStates.sidebarRightOpen = true,
            [RoundCorner.CornerEnum.BottomRight]: () => GlobalStates.sidebarRightOpen = true
        })

    component CornerPanelWindow: PanelWindow {
        id: cornerPanelWindow
        property var brightnessMonitor: Brightness.getMonitorForScreen(screen)
        property bool fullscreen
        // FRIDAY: these four windows only while the corner-open hot corners are on (they need a
        // window of their own each, for the input region). Otherwise AllCornersWindow below draws
        // the four rounded corners in one: every window costs a render context, ~60 MB in the
        // test VM's software renderer and ~6 MB on a real GPU, so 4 -> 1 per screen.
        visible: Config.ready && Config.options.sidebar.cornerOpen.enable
        property var corner

        readonly property bool isTopLeft: corner === RoundCorner.CornerEnum.TopLeft
        readonly property bool isBottomLeft: corner === RoundCorner.CornerEnum.BottomLeft
        readonly property bool isTopRight: corner === RoundCorner.CornerEnum.TopRight
        readonly property bool isBottomRight: corner === RoundCorner.CornerEnum.BottomRight
        readonly property bool isTop: isTopLeft || isTopRight
        readonly property bool isBottom: isBottomLeft || isBottomRight
        readonly property bool isLeft: isTopLeft || isBottomLeft
        readonly property bool isRight: isTopRight || isBottomRight

        readonly property bool isCornerOpenActive: Config.ready && Config.options.sidebar.cornerOpen.enable && (Config.options.sidebar.cornerOpen.bottom == cornerPanelWindow.isBottom)

        exclusionMode: ExclusionMode.Ignore
        Component.onCompleted: {
            console.info("[ScreenCorners] CornerPanelWindow completed. Corner:", corner, "Visible:", visible, "Enable option:", Config.options.sidebar.cornerOpen.enable, "Fake rounding:", Config.options.appearance.fakeScreenRounding);
        }
        mask: Region {
            item: cornerPanelWindow.isCornerOpenActive ? sidebarCornerOpenInteractionLoader : null
        }
        WlrLayershell.namespace: "quickshell:screenCorners"
        WlrLayershell.layer: WlrLayer.Overlay
        color: "transparent"

        anchors {
            top: cornerPanelWindow.isTop
            left: cornerPanelWindow.isLeft
            bottom: cornerPanelWindow.isBottom
            right: cornerPanelWindow.isRight
        }
        margins {
            right: (Config.options.interactions.deadPixelWorkaround.enable && cornerPanelWindow.anchors.right) * -1
            bottom: (Config.options.interactions.deadPixelWorkaround.enable && cornerPanelWindow.anchors.bottom) * -1
        }

        implicitWidth: isCornerOpenActive ? Math.max(Appearance.rounding.screenRounding, Config.options.sidebar.cornerOpen.cornerRegionWidth) : Appearance.rounding.screenRounding
        implicitHeight: isCornerOpenActive ? Math.max(Appearance.rounding.screenRounding, Config.options.sidebar.cornerOpen.cornerRegionHeight) : Appearance.rounding.screenRounding

        RoundCorner {
            id: cornerWidget
            visible: true
            opacity: (Config.options.appearance.fakeScreenRounding === 1 || (Config.options.appearance.fakeScreenRounding === 2 && !cornerPanelWindow.fullscreen)) ? 1.0 : 0.0
            corner: cornerPanelWindow.corner
            rightVisualMargin: (Config.options.interactions.deadPixelWorkaround.enable && cornerPanelWindow.anchors.right) * 1
            bottomVisualMargin: (Config.options.interactions.deadPixelWorkaround.enable && cornerPanelWindow.anchors.bottom) * 1

            implicitSize: Appearance.rounding.screenRounding
            anchors {
                top: cornerPanelWindow.isTop ? parent.top : undefined
                bottom: cornerPanelWindow.isBottom ? parent.bottom : undefined
                left: cornerPanelWindow.isLeft ? parent.left : undefined
                right: cornerPanelWindow.isRight ? parent.right : undefined
            }
        }

        Loader {
            id: sidebarCornerOpenInteractionLoader
            active: cornerPanelWindow.isCornerOpenActive
            visible: !cornerPanelWindow.fullscreen
            width: active ? Config.options.sidebar.cornerOpen.cornerRegionWidth : 0
            height: active ? Config.options.sidebar.cornerOpen.cornerRegionHeight : 0
            anchors {
                top: cornerPanelWindow.isTop ? parent.top : undefined
                bottom: cornerPanelWindow.isBottom ? parent.bottom : undefined
                left: cornerPanelWindow.isLeft ? parent.left : undefined
                right: cornerPanelWindow.isRight ? parent.right : undefined
            }

            sourceComponent: FocusedScrollMouseArea {
                id: mouseArea
                enabled: !cornerPanelWindow.fullscreen
                anchors.fill: parent
                hoverEnabled: true
                onPositionChanged: {
                    if (Config.options.sidebar.cornerOpen.clickless || !Config.options.sidebar.cornerOpen.clicklessCornerEnd)
                        return;
                    const verticalOffset = Config.options.sidebar.cornerOpen.clicklessCornerVerticalOffset;
                    const correctX = (cornerPanelWindow.isRight && mouseArea.mouseX >= mouseArea.width - 2) || (cornerPanelWindow.isLeft && mouseArea.mouseX <= 2);
                    const correctY = (cornerPanelWindow.isTop && mouseArea.mouseY > verticalOffset || cornerPanelWindow.isBottom && mouseArea.mouseY < mouseArea.height - verticalOffset);
                    if (correctX && correctY)
                        screenCorners.openActionForCorner[cornerPanelWindow.corner]();
                }
                onEntered: {
                    console.info("[ScreenCorners] Mouse entered corner:", cornerPanelWindow.corner, "clickless:", Config.options.sidebar.cornerOpen.clickless);
                    if (Config.options.sidebar.cornerOpen.clickless)
                        screenCorners.openActionForCorner[cornerPanelWindow.corner]();
                }
                onPressed: {
                    console.info("[ScreenCorners] Mouse pressed corner:", cornerPanelWindow.corner);
                    screenCorners.actionForCorner[cornerPanelWindow.corner]();
                }
                onScrollDown: {
                    if (!Config.options.sidebar.cornerOpen.valueScroll)
                        return;
                    if (cornerPanelWindow.isLeft)
                        Brightness.decreaseBrightness();
                    else {
                        const currentVolume = Audio.value;
                        const step = currentVolume < 0.1 ? 0.01 : 0.02 || 0.2;
                        Audio.sink.audio.volume -= step;
                    }
                }
                onScrollUp: {
                    if (!Config.options.sidebar.cornerOpen.valueScroll)
                        return;
                    if (cornerPanelWindow.isLeft)
                        Brightness.increaseBrightness();
                    else {
                        const currentVolume = Audio.value;
                        const step = currentVolume < 0.1 ? 0.01 : 0.02 || 0.2;
                        Audio.sink.audio.volume = Math.min(1, Audio.sink.audio.volume + step);
                    }
                }
                onMovedAway: {
                    if (!Config.options.sidebar.cornerOpen.valueScroll)
                        return;
                    if (cornerPanelWindow.isLeft)
                        GlobalStates.osdBrightnessOpen = false;
                    else if (!GlobalStates.osdInteractiveActive)
                        GlobalStates.osdVolumeOpen = false;
                }

                Loader {
                    active: Config.options.sidebar.cornerOpen.visualize
                    anchors.fill: parent
                    sourceComponent: Rectangle {
                        color: Appearance.colors.colPrimary
                    }
                }
            }
        }
    }

    // FRIDAY: the four screen corners drawn in a single click-through window (see CornerPanelWindow).
    component AllCornersWindow: PanelWindow {
        id: allCorners
        property bool fullscreen
        readonly property bool dead: Config.ready && Config.options.interactions.deadPixelWorkaround.enable
        visible: Config.ready && !Config.options.sidebar.cornerOpen.enable
            && (Config.options.appearance.fakeScreenRounding === 1 || Config.options.appearance.fakeScreenRounding === 2)

        exclusionMode: ExclusionMode.Ignore
        // Nothing in it takes the mouse (everything goes through to what is below), except
        // FRIDAY's desktop pet's square, bubble and den while they show (see petLoader).
        mask: Region {
            item: petLoader.item ? petLoader.item.maskHit : null
            Region { item: petLoader.item ? petLoader.item.maskBubble : null }
            Region { item: petLoader.item ? petLoader.item.maskDen : null }
        }
        WlrLayershell.namespace: "quickshell:screenCorners"
        WlrLayershell.layer: WlrLayer.Overlay
        color: "transparent"

        anchors {
            top: true
            left: true
            bottom: true
            right: true
        }
        margins {
            right: allCorners.dead * -1
            bottom: allCorners.dead * -1
        }

        // FRIDAY: the desktop pet lives in this window (on the first screen) instead of in
        // a window of its own: a window is ~60 MB in the test VM's software renderer.
        // FridayHost.qml makes it a window of its own again only while this one is not there.
        readonly property bool petScreen: allCorners.screen === Quickshell.screens[0]
        Binding { target: FridayPetPick; property: "hosted"; value: allCorners.visible; when: allCorners.petScreen }
        Loader {
            id: petLoader
            anchors.fill: parent
            active: allCorners.petScreen && FridayPetPick.shown
            sourceComponent: FridayPet {
                screenName: allCorners.screen?.name ?? ""
                fullscreen: allCorners.fullscreen
                insetRight: marginRight
                insetBottom: marginBottom
            }
        }

        Repeater {
            model: [RoundCorner.CornerEnum.TopLeft, RoundCorner.CornerEnum.TopRight, RoundCorner.CornerEnum.BottomLeft, RoundCorner.CornerEnum.BottomRight]
            RoundCorner {
                required property int modelData
                corner: modelData
                opacity: (Config.options.appearance.fakeScreenRounding === 1 || (Config.options.appearance.fakeScreenRounding === 2 && !allCorners.fullscreen)) ? 1.0 : 0.0
                rightVisualMargin: (allCorners.dead && (modelData === RoundCorner.CornerEnum.TopRight || modelData === RoundCorner.CornerEnum.BottomRight)) * 1
                bottomVisualMargin: (allCorners.dead && (modelData === RoundCorner.CornerEnum.BottomLeft || modelData === RoundCorner.CornerEnum.BottomRight)) * 1
                implicitSize: Appearance.rounding.screenRounding
                anchors {
                    top: (modelData === RoundCorner.CornerEnum.TopLeft || modelData === RoundCorner.CornerEnum.TopRight) ? parent.top : undefined
                    bottom: (modelData === RoundCorner.CornerEnum.BottomLeft || modelData === RoundCorner.CornerEnum.BottomRight) ? parent.bottom : undefined
                    left: (modelData === RoundCorner.CornerEnum.TopLeft || modelData === RoundCorner.CornerEnum.BottomLeft) ? parent.left : undefined
                    right: (modelData === RoundCorner.CornerEnum.TopRight || modelData === RoundCorner.CornerEnum.BottomRight) ? parent.right : undefined
                }
            }
        }
    }

    Variants {
        model: Quickshell.screens

        Scope {
            id: monitorScope
            required property var modelData
            property HyprlandMonitor monitor: Hyprland.monitorFor(modelData)

            // Hide when fullscreen
            property bool fullscreen: HyprlandData.monitorHasFullscreenWindow(monitorScope.monitor?.name ?? "")
            // Deferred to avoid Wayland dispatch reentrancy crash in PanelWindow visibility
            property bool deferredFullscreen: false
            Timer {
                id: fullscreenDeferTimer
                interval: 50
                repeat: false
                onTriggered: monitorScope.deferredFullscreen = monitorScope.fullscreen
            }
            onFullscreenChanged: fullscreenDeferTimer.restart()

            AllCornersWindow {
                screen: modelData
                fullscreen: monitorScope.deferredFullscreen
            }
            CornerPanelWindow {
                screen: modelData
                corner: RoundCorner.CornerEnum.TopLeft
                fullscreen: monitorScope.deferredFullscreen
            }
            CornerPanelWindow {
                screen: modelData
                corner: RoundCorner.CornerEnum.TopRight
                fullscreen: monitorScope.deferredFullscreen
            }
            CornerPanelWindow {
                screen: modelData
                corner: RoundCorner.CornerEnum.BottomLeft
                fullscreen: monitorScope.deferredFullscreen
            }
            CornerPanelWindow {
                screen: modelData
                corner: RoundCorner.CornerEnum.BottomRight
                fullscreen: monitorScope.deferredFullscreen
            }
        }
    }
}
