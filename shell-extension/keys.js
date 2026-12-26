// Keys of ours that are too late: GNOME hands each to the input method first, and what comes back goes to the window that has the keyboard by then. On a busy
// computer that can be one of the user's that came to the front meanwhile, where a Backspace meant for the window before would take their text.
import Clutter from 'gi://Clutter';
import GLib from 'gi://GLib';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

/** What Mutter calls the keyboard that keys sent over the bus come from. */
const OURS = 'Virtual keyboard device for seat';

export class Keys {
    /** When the keyboard last went to another program's window that was there before. */
    _leftAt = 0;
    /** Windows that have had it: others are new, and what is typed may well be meant for them. */
    _known = new WeakSet();
    /** @type {any} */
    _had = null;
    /** Whether the one that has it is another program's and was there before the last one got it. */
    _others = false;
    /** The number of the window that is in front as far as those who send our keys know, or 0: they hear of a change a moment later. */
    meant = 0;

    /** @param {() => boolean} used whether anything that uses us is running */
    constructor(used) {
        this._used = used;
        global.get_window_actors().forEach((/** @type {any} */ a) => this._known.add(a.meta_window));
        this._had = global.display.focus_window;
        this._focus = global.display.connect('notify::focus-window', () => this._went(global.display.focus_window));
        const method = this._method = /** @type {any} */ (Main).inputMethod;
        const pass = method.notify_key_event;
        method.notify_key_event = (/** @type {any} */ event, /** @type {boolean} */ taken) => pass.call(method, event, taken || this._late(event));
    }

    /** @param {any} window */
    _went(window) {
        // For a moment nothing has it, on the way from one to the next.
        if (!window)
            return;
        if (this._had !== window) {
            this._others = !!this._had && this._known.has(window) && this._had.get_pid() !== window.get_pid();
            if (this._others)
                this._leftAt = GLib.get_monotonic_time();
        }
        this._known.add(window);
        this._had = window;
    }

    /** Whether it was made for the window before. Only ours: the user knows where they type. @param {any} event */
    _late(event) {
        const unaware = this._others && this.meant && this.meant !== this._had?.get_id();
        const late = event.type() === Clutter.EventType.KEY_PRESS && (event.get_time_us() < this._leftAt || unaware) && this._used() && event.get_source_device()?.get_device_name() === OURS;
        if (late)
            console.warn('computer-dive: a key that was meant for the window before did not go to the one in front now');
        return late;
    }

    destroy() {
        global.display.disconnect(this._focus);
        delete this._method.notify_key_event;
    }
}
