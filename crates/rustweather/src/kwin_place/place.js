// RustWeather's place helper, loaded into KWin by RustWeather on native Wayland and removed when it quits. Wayland tells
// no program where its window is; KWin knows. The script reports every place RustWeather's main window gets while it is a
// normal window (dragged, moved by a key, tiled, sent to another output), and for a maximized window sent to another
// output its normal place moved along, so RustWeather can open it there next time (through a KWin window rule). A window
// that opens maximized never had a normal place in KWin, so its first restore would land in the corner: the script puts
// it at PLACE (the place the rule opens it at) instead. Placeholders are filled in by the app.
const SERVICE = "%SERVICE%";
const PID = %PID%;
// The main window's titles ("RustWeather"; the card and the small radar are "RustWeather Card" and "RustWeather Radar").
const MATCH = new RegExp(%MATCH%);
// The saved place, then every place reported in this run (a window shown again from the tray restores there).
let PLACE = %PLACE%;
const IFACE = "%IFACE%";
// The app maximizes a window that was maximized at quit right as it appears.
const OPENING_MS = 3000;

// The place reported last and the one before (frame position and size, and the area of the output it was on, KWin's logical
// coordinates).
let last = null;
let prev = null;
// The normal place as it was while the window was maximized: where the first restore of a window that opened maximized goes.
let whileMaximized = null;

function sendPlace(w, x, y) {
    const g = w.frameGeometry;
    const place = { x: Math.round(x), y: Math.round(y), width: Math.round(g.width), height: Math.round(g.height),
                    area: w.output ? w.output.geometry : null };
    if (last && last.x === place.x && last.y === place.y) {
        last = place;
        return;
    }
    prev = last;
    last = place;
    PLACE = { x: place.x, y: place.y };
    callDBus(SERVICE, "/Place", IFACE, "Moved", place.x, place.y);
}

function report(w) {
    const g = w.frameGeometry;
    sendPlace(w, g.x, g.y);
}

// Every change of a normal window's place counts, however it came about: a drag (reported when it ends), a key, a tile, a move
// to another output, a script.
function onGeometry(w) {
    if (w.move || w.resize || w.fullScreen || w.minimized || w.maximizeMode !== 0) {
        return;
    }
    report(w);
}

// The window was just maximized or made fullscreen: when its geometry reached the new state a moment before the state itself (a
// report of the maximized frame as a place), the place before it counts again.
function onState(w) {
    if (w.maximizeMode === 0 && !w.fullScreen) {
        onGeometry(w);
        return;
    }
    const g = w.frameGeometry;
    if (last && prev && last.x === Math.round(g.x) && last.y === Math.round(g.y) && last.width === Math.round(g.width)
        && last.height === Math.round(g.height)) {
        last = prev;
        prev = null;
        PLACE = { x: last.x, y: last.y };
        callDBus(SERVICE, "/Place", IFACE, "Moved", last.x, last.y);
    }
    whileMaximized = last;
}

// A maximized (or fullscreen) window went to another output (Window to Next Screen and the like): its last normal place moves
// along to the new output, which is where KWin puts it when it is restored there, so the next start opens it on that output.
function followOutput(w) {
    if (w.maximizeMode === 0 && !w.fullScreen) {
        onGeometry(w);
        return;
    }
    if (!last || !last.area || !w.output) {
        return;
    }
    const from = last.area;
    const to = w.output.geometry;
    if (from.x === to.x && from.y === to.y) {
        return;
    }
    const x = Math.max(to.x, Math.min(last.x - from.x + to.x, to.x + to.width - Math.min(last.width, to.width)));
    const y = Math.max(to.y, Math.min(last.y - from.y + to.y, to.y + to.height - Math.min(last.height, to.height)));
    prev = last;
    last = { x: Math.round(x), y: Math.round(y), width: last.width, height: last.height, area: to };
    whileMaximized = last;
    PLACE = { x: last.x, y: last.y };
    callDBus(SERVICE, "/Place", IFACE, "Moved", last.x, last.y);
}

function restoreToPlace(w) {
    const opened = Date.now();
    let armed = w.maximizeMode !== 0;
    w.maximizedChanged.connect(function () {
        if (w.maximizeMode !== 0) {
            armed = armed || Date.now() - opened < OPENING_MS;
            return;
        }
        if (!armed) {
            return;
        }
        armed = false;
        if (w.move) {
            return; // dragged out of the maximized state: the user places it
        }
        const g = w.frameGeometry;
        const to = whileMaximized || PLACE; // PLACE, or where it went since (another output)
        w.frameGeometry = { x: to.x, y: to.y, width: g.width, height: g.height };
    });
    w.interactiveMoveResizeStarted.connect(function () {
        armed = false;
    });
}

function own(w) {
    return w && w.pid === PID && !w.deleted;
}

let adopted = [];
let waiting = [];

function adopt(w) {
    if (!own(w) || adopted.indexOf(w) >= 0) {
        return;
    }
    if (!MATCH.test(w.caption)) {
        // A title may come after the window.
        if (waiting.indexOf(w) < 0) {
            waiting.push(w);
            w.captionChanged.connect(function () { adopt(w); });
        }
        return;
    }
    adopted.push(w);
    w.closed.connect(function () {
        adopted = adopted.filter(function (o) { return o !== w; });
        waiting = waiting.filter(function (o) { return o !== w; });
    });
    if (PLACE) {
        const g = w.frameGeometry;
        last = { x: PLACE.x, y: PLACE.y, width: Math.round(g.width), height: Math.round(g.height),
                 area: w.output ? w.output.geometry : null };
        whileMaximized = last;
    }
    w.interactiveMoveResizeFinished.connect(function () {
        onGeometry(w);
    });
    w.frameGeometryChanged.connect(function () {
        onGeometry(w);
    });
    w.maximizedChanged.connect(function () {
        onState(w);
    });
    w.fullScreenChanged.connect(function () {
        onState(w);
    });
    w.outputChanged.connect(function () {
        followOutput(w);
    });
    if (PLACE) {
        restoreToPlace(w);
    }
    // Where the window really opened (the rule's place, which may be newer than the saved one after a killed run).
    onGeometry(w);
}

workspace.windowAdded.connect(adopt);
workspace.windowList().forEach(adopt);
// RustWeather waits for this: the proof that KWin runs the script (a loaded script KWin never ran sends nothing).
callDBus(SERVICE, "/Place", IFACE, "Hello");
