// Window boxes for the agent, focusing by id, and keeping Computer Dive's own windows on top and out of the way.
import GLib from 'gi://GLib';
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

import {act, cancel} from './actions.js';

const OURS = /^(computer-dive|org\.computerdive\.app)$/i;
const LISTED = [Meta.WindowType.NORMAL, Meta.WindowType.DIALOG, Meta.WindowType.MODAL_DIALOG, Meta.WindowType.UTILITY];

export const ours = window => OURS.test(window.get_wm_class() ?? '') || OURS.test(window.get_gtk_application_id() ?? '');
const all = () => global.get_window_actors().map(actor => actor.meta_window).filter(Boolean); // bottom to top

// The tracker names a window after whatever started it (our browser would be "Terminal"), so its own class goes first.
function appName(window) {
    const known = window.get_wm_class() ?? '';
    const apps = Shell.AppSystem.get_default();
    const app = apps.lookup_desktop_wmclass(known) ?? apps.lookup_startup_wmclass(known);
    return app?.get_name() || known || (Shell.WindowTracker.get_default().get_window_app(window)?.get_name() ?? '');
}

export class Windows {
    /** The list as it was last told, and how many times it has changed. */
    text = '';
    n = Math.floor(GLib.get_monotonic_time() / 1000); // not from 0 again after the screen was locked, which would make the first lists older than the last one
    _soon = 0;

    /** @param {() => void} tell called when the list may have changed, once for all that changes in one go */
    constructor(tell) {
        this._watched = new Map(); // window → signal ids
        this._soonTell = () => (this._soon ||= GLib.idle_add(GLib.PRIORITY_HIGH, () => (this._soon = 0, tell(), GLib.SOURCE_REMOVE)));
        this._signals = [
            [global.display, global.display.connect('window-created', (_d, window) => this._watch(window))],
            [global.display, global.display.connect('notify::focus-window', this._soonTell)],
            [global.display, global.display.connect('restacked', this._soonTell)],
            [global.stage, global.stage.connect('notify::is-grabbed', this._soonTell)], // a view of the desktop's own has opened or closed
            [global.workspace_manager, global.workspace_manager.connect('active-workspace-changed', this._soonTell)],
        ];
        all().forEach(window => this._watch(window));
    }

    /** Takes the list anew; whether it is another than before. */
    changed() {
        const text = JSON.stringify(this.list());
        if (text === this.text)
            return false;
        this.text = text;
        this.n++;
        return true;
    }

    list() {
        const here = global.workspace_manager.get_active_workspace();
        // One that has just been made isn't on the screen until its app has drawn it, and gets the keyboard only then.
        const coming = w => !w.minimized && w.located_on_workspace(here) && !w.get_compositor_private()?.visible;
        const windows = all().filter(w => LISTED.includes(w.get_window_type()) && !w.is_override_redirect() && !ours(w));
        return windows.map((window, z) => {
            const {x, y, width, height} = window.get_frame_rect();
            return {
                id: window.get_id(), title: window.get_title() ?? '',
                app: appName(window),
                pid: window.get_pid(), x, y, w: width, h: height,
                focused: global.display.focus_window === window, minimized: window.minimized,
                workspace: window.get_workspace()?.index() ?? -1, z, coming: coming(window) || undefined,
                held: Main.modalCount > 0 || undefined, // the overview, a menu, a dialog or the like of the desktop itself has the keyboard
            };
        });
    }

    focus(id) {
        const window = all().find(w => w.get_id() === id && !ours(w));
        if (window)
            Main.activateWindow(window);
        return !!window;
    }

    // As a click in the dock does it: GNOME then knows that the user's own request is behind the window and lets it come to
    // the front, where one started by another program only gets an "… is ready" message.
    /** @param {string} id of its .desktop file @param {boolean} another window */
    open(id, another) {
        const app = Shell.AppSystem.get_default().lookup_app(id);
        if (!app)
            return false;
        Main.overview.hide();
        if (another && app.can_open_new_window())
            app.open_new_window(-1);
        else
            app.activate();
        return true;
    }

    // id 0 is the focused window; when the focus is on our own panel, the one the user used last.
    /** @param {number} id @param {string} what */
    act(id, what) {
        const window = id ? all().find(w => w.get_id() === id && !ours(w)) : this._current();
        return !!window && act(window, what);
    }

    _current() {
        const usable = w => w && !ours(w) && !w.is_override_redirect() && LISTED.includes(w.get_window_type());
        const focused = global.display.focus_window;
        if (usable(focused))
            return focused;
        return global.display.get_tab_list(Meta.TabList.NORMAL, global.workspace_manager.get_active_workspace()).find(usable);
    }

    _watch(window) {
        if (this._watched.has(window))
            return;
        this._watched.set(window, [
            // The class of a new window can arrive after the window itself.
            window.connect('notify::wm-class', () => this._keepAbove(window)),
            window.connect('unmanaged', () => (this._unwatch(window), this._soonTell())),
            ...['notify::title', 'notify::minimized', 'notify::wm-class', 'position-changed', 'size-changed', 'workspace-changed'].map(what => window.connect(what, this._soonTell)),
        ]);
        this._soonTell();
        this._keepAbove(window);
    }

    _keepAbove(window) {
        if (!ours(window) || window.is_override_redirect())
            return;
        window.make_above();
        window.stick();
        window.hide_from_window_list?.(); // overview and Alt-Tab; our X11 windows also ask for this themselves
    }

    _unwatch(window) {
        this._watched.get(window)?.forEach(id => window.disconnect(id));
        this._watched.delete(window);
    }

    destroy() {
        cancel();
        if (this._soon)
            GLib.source_remove(this._soon);
        this._signals.forEach(([object, id]) => object.disconnect(id));
        [...this._watched.keys()].forEach(window => this._unwatch(window));
    }
}
