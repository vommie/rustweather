// RustWeather's KDE helper, loaded into KWin by the app and removed when it quits. Wayland lets a program neither see the
// pointer on the panel nor place its windows; KWin can. It tells the app only when the pointer comes to the tray icon or the
// card and when it leaves them, and whether the active window is fullscreen. Placeholders are filled in by the app.
const SERVICE = "%SERVICE%";
const PATH = "/Helper";
const IFACE = "io.github.vommie.rustweather.Helper";
const PID = %PID%;
const ICON = %ICON%;
const REACH = %REACH%;
const MANAGE_MINI = %MINI%;

let card = null;
let inside = false;
let full = false;

function tell(method, ...args) {
    callDBus(SERVICE, PATH, IFACE, method, ...args);
}

function calm(w) {
    w.skipTaskbar = true;
    w.skipPager = true;
    w.skipSwitcher = true;
    w.keepAbove = true;
}

// KWin places a new window itself once more after it appeared, so the wanted place is held through the first changes;
// a move by the user ends that.
function place(w, which) {
    callDBus(SERVICE, PATH, IFACE, "Place", which, function (x, y, known) {
        if (!known) {
            return;
        }
        let left = 8;
        const apply = function () {
            const g = w.frameGeometry;
            if (Math.round(g.x) !== x || Math.round(g.y) !== y) {
                w.frameGeometry = { x: x, y: y, width: g.width, height: g.height };
            }
        };
        w.frameGeometryChanged.connect(function () {
            if (left > 0 && !w.move) {
                left -= 1;
                apply();
            }
        });
        w.interactiveMoveResizeStarted.connect(function () {
            left = 0;
        });
        apply();
    });
}

function within(p) {
    if (ICON && Math.abs(p.x - ICON.x) <= REACH && Math.abs(p.y - ICON.y) <= REACH) {
        return true;
    }
    if (card) {
        const g = card.frameGeometry;
        return p.x >= g.x && p.y >= g.y && p.x < g.x + g.width && p.y < g.y + g.height;
    }
    return false;
}

function pointerMoved() {
    const now = within(workspace.cursorPos);
    if (now !== inside) {
        inside = now;
        tell("Hover", now);
    }
}

function reportFullscreen() {
    const a = workspace.activeWindow;
    const now = !!(a && a.fullScreen && a.pid !== PID);
    if (now !== full) {
        full = now;
        tell("Fullscreen", now);
    }
}

function adopt(w) {
    w.fullScreenChanged.connect(reportFullscreen);
    if (w.pid !== PID) {
        return;
    }
    if (w.caption === "RustWeather") {
        // Wayland does not tell a program that its window was minimized; a click on the tray icon needs to know.
        tell("Minimized", w.minimized);
        w.minimizedChanged.connect(function () {
            tell("Minimized", w.minimized);
        });
    } else if (w.caption === "RustWeather Card") {
        card = w;
        calm(w);
        place(w, "card");
        w.closed.connect(function () {
            if (card === w) {
                card = null;
            }
        });
    } else if (w.caption === "RustWeather Radar" && MANAGE_MINI) {
        calm(w);
        place(w, "mini");
        w.interactiveMoveResizeFinished.connect(function () {
            const g = w.frameGeometry;
            tell("Moved", "mini", Math.round(g.x), Math.round(g.y));
        });
    }
}

workspace.windowAdded.connect(adopt);
workspace.windowList().forEach(adopt);
workspace.windowActivated.connect(reportFullscreen);
workspace.cursorPosChanged.connect(pointerMoved);
reportFullscreen();
tell("Hello");
