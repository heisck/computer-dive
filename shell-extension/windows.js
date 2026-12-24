// Window boxes for the agent, focusing by id, and keeping Computer Dive's own windows on top and out of the way.
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

import {act, cancel} from './actions.js';

const OURS = /^(computer-dive|org\.computerdive\.app)$/i;
const LISTED = [Meta.WindowType.NORMAL, Meta.WindowType.DIALOG, Meta.WindowType.MODAL_DIALOG, Meta.WindowType.UTILITY];

const ours = window => OURS.test(window.get_wm_class() ?? '') || OURS.test(window.get_gtk_application_id() ?? '');
const all = () => global.get_window_actors().map(actor => actor.meta_window).filter(Boolean); // bottom to top

// The tracker names a window after whatever started it (our browser would be "Terminal"), so its own class goes first.
function appName(window) {
    const known = window.get_wm_class() ?? '';
    const apps = Shell.AppSystem.get_default();
    const app = apps.lookup_desktop_wmclass(known) ?? apps.lookup_startup_wmclass(known);
    return app?.get_name() || known || (Shell.WindowTracker.get_default().get_window_app(window)?.get_name() ?? '');
}

export class Windows {
    constructor() {
        this._watched = new Map(); // window → signal ids
        this._signals = [
            [global.display, global.display.connect('window-created', (_d, window) => this._watch(window))],
        ];
        all().forEach(window => this._watch(window));
    }

    list() {
        const windows = all().filter(w => LISTED.includes(w.get_window_type()) && !w.is_override_redirect() && !ours(w));
        return windows.map((window, z) => {
            const {x, y, width, height} = window.get_frame_rect();
            return {
                id: window.get_id(), title: window.get_title() ?? '',
                app: appName(window),
                pid: window.get_pid(), x, y, w: width, h: height,
                focused: global.display.focus_window === window, minimized: window.minimized,
                workspace: window.get_workspace()?.index() ?? -1, z,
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
            window.connect('unmanaged', () => this._unwatch(window)),
        ]);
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
        this._signals.forEach(([object, id]) => object.disconnect(id));
        [...this._watched.keys()].forEach(window => this._unwatch(window));
    }
}
