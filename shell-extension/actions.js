// What WindowAction can do to a window (docs/PROTOCOL.md). Geometry is always the work area of the window's monitor.
import Clutter from 'gi://Clutter';
import GLib from 'gi://GLib';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

const EASE_MS = 200;
const GROW = 1.18;

/** Fractions of the work area: x, y, width, height. @type {Record<string, number[]>} */
const TILES = {
    left: [0, 0, 0.5, 1], right: [0.5, 0, 0.5, 1], top: [0, 0, 1, 0.5], bottom: [0, 0.5, 1, 0.5],
    'top-left': [0, 0, 0.5, 0.5], 'top-right': [0.5, 0, 0.5, 0.5],
    'bottom-left': [0, 0.5, 0.5, 0.5], 'bottom-right': [0.5, 0.5, 0.5, 0.5],
};

/**
 * @param {any} window a Meta.Window
 * @param {string} what
 * @returns {boolean} false when the window can't do that, or `what` is unknown
 */
export function act(window, what) {
    const now = global.get_current_time();
    switch (what) {
    case 'minimize':
        if (!window.can_minimize())
            return false;
        window.minimize();
        return true;
    case 'maximize':
        if (!window.can_maximize())
            return false;
        show(window);
        if (window.is_fullscreen())
            window.unmake_fullscreen();
        window.maximize();
        return true;
    case 'restore':
        show(window);
        if (window.is_fullscreen())
            window.unmake_fullscreen();
        else if (window.is_maximized())
            window.unmaximize();
        return true;
    case 'close':
        window.delete(now);
        return true;
    case 'fullscreen':
        show(window);
        window.make_fullscreen();
        return true;
    case 'raise':
        Main.activateWindow(window);
        return true;
    case 'next-workspace':
    case 'previous-workspace':
        return toWorkspace(window, what === 'next-workspace' ? 1 : -1);
    default:
        return place(window, what);
    }
}

// A minimised window that is acted on comes back to the front.
function show(window) {
    if (window.minimized) {
        window.unminimize();
        Main.activateWindow(window);
    }
}

function toWorkspace(window, step) {
    const index = (window.get_workspace()?.index() ?? 0) + step;
    if (index < 0 || window.is_on_all_workspaces())
        return false;
    show(window);
    window.change_workspace_by_index(index, true);
    // Go with it, as GNOME's own shortcut does.
    window.get_workspace()?.activate_with_focus(window, global.get_current_time());
    return true;
}

/** center, half, quarter, larger, smaller or move:x,y,w,h. */
function place(window, what) {
    const move = /^move:(-?\d+),(-?\d+),(\d+),(\d+)$/.exec(what);
    const tile = Object.hasOwn(TILES, what) ? TILES[what] : null;
    if (!move && !tile && !['center', 'larger', 'smaller'].includes(what))
        return false;
    show(window);
    const actor = window.get_compositor_private();
    const before = window.get_frame_rect();
    if (window.is_fullscreen())
        window.unmake_fullscreen();
    if (window.is_maximized() || window.maximized_horizontally || window.maximized_vertically)
        window.unmaximize();
    const area = window.get_work_area_current_monitor();
    const frame = window.get_frame_rect();
    let x, y, w, h;
    if (move) {
        [x, y, w, h] = move.slice(1).map(Number);
        if (w < 1 || h < 1)
            return false;
    } else if (tile) {
        [x, y, w, h] = [area.x + tile[0] * area.width, area.y + tile[1] * area.height, tile[2] * area.width, tile[3] * area.height];
    } else {
        const by = what === 'larger' ? GROW : what === 'smaller' ? 1 / GROW : 1;
        w = Math.min(frame.width * by, area.width);
        h = Math.min(frame.height * by, area.height);
        // center puts it in the middle of the screen; larger and smaller grow about the window's own middle.
        const cx = what === 'center' ? area.x + area.width / 2 : frame.x + frame.width / 2;
        const cy = what === 'center' ? area.y + area.height / 2 : frame.y + frame.height / 2;
        x = clamp(cx - w / 2, area.x, area.x + area.width - w);
        y = clamp(cy - h / 2, area.y, area.y + area.height - h);
    }
    [x, y, w, h] = [x, y, w, h].map(Math.round);
    if (window.allows_resize())
        window.move_resize_frame(true, x, y, w, h);
    else if (window.allows_move())
        window.move_frame(true, x, y);
    else
        return false;
    glide(window, actor, before);
    return true;
}

const clamp = (value, low, high) => Math.max(low, Math.min(value, high));

/**
 * Mutter moves a window in one jump. Once its new frame has arrived (a client resizes in its own time), play the actor
 * from where it was to where it is.
 */
function glide(window, actor, from) {
    if (!actor)
        return;
    let tries = 0;
    const start = () => {
        const to = window.get_frame_rect();
        const moved = to.x !== from.x || to.y !== from.y || to.width !== from.width || to.height !== from.height;
        if (!moved)
            return ++tries < 12 ? GLib.SOURCE_CONTINUE : GLib.SOURCE_REMOVE;
        if (!window.get_compositor_private())
            return GLib.SOURCE_REMOVE; // closed meanwhile
        actor.remove_all_transitions();
        actor.set_pivot_point(0, 0);
        const sx = from.width / to.width, sy = from.height / to.height;
        // The actor is larger than the frame by the window's shadow, so scale about the frame's corner.
        const dx = to.x - actor.x, dy = to.y - actor.y;
        actor.translation_x = from.x - to.x + dx * (1 - sx);
        actor.translation_y = from.y - to.y + dy * (1 - sy);
        actor.scale_x = sx;
        actor.scale_y = sy;
        actor.ease({translation_x: 0, translation_y: 0, scale_x: 1, scale_y: 1, duration: EASE_MS,
            mode: Clutter.AnimationMode.EASE_OUT_QUAD});
        return GLib.SOURCE_REMOVE;
    };
    if (start() !== GLib.SOURCE_CONTINUE)
        return;
    const id = GLib.timeout_add(GLib.PRIORITY_DEFAULT, 16, () => {
        const again = start();
        if (again === GLib.SOURCE_REMOVE)
            waiting.delete(id);
        return again;
    });
    waiting.add(id);
}

/** @type {Set<number>} */
const waiting = new Set();

export function cancel() {
    waiting.forEach(id => GLib.source_remove(id));
    waiting.clear();
}
