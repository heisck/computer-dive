// Keys of ours that are too late: GNOME hands each to the input method first, and what comes back goes to the window that has the keyboard by then. On a busy
// computer that can be one of the user's that came to the front meanwhile, where a Backspace meant for the window before would take their text.
import Clutter from 'gi://Clutter';
import GLib from 'gi://GLib';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

/** How long a key that the input method has given back can take until it is sent on, in ms. */
const ON_ITS_WAY = 50;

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
    /** When the input method last gave one of ours back for the window in front. */
    _passedAt = 0;
    /** @type {(() => void) | null} */
    _letGo = null;
    /** The number of the window that is in front as far as those who send our keys know, or 0: they hear of a change a moment later. */
    meant = 0;

    /** @param {() => boolean} used whether anything that uses us is running @param {() => void} lost told when some may not have arrived */
    constructor(used, lost) {
        this._used = used;
        this._lost = lost;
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
            if (this._others) {
                this._leftAt = GLib.get_monotonic_time();
                if (this._leftAt - this._passedAt < ON_ITS_WAY * 1000)
                    this._catch();
            }
        }
        this._known.add(window);
        this._had = window;
    }

    /** Keys that are past the input method would still go to the window that has just come up: for that moment nothing gets any. Which of them had arrived isn't known. */
    _catch() {
        this._lost();
        if (this._letGo)
            return;
        const nobody = new Clutter.Actor();
        global.stage.add_child(nobody);
        const grab = global.stage.grab(nobody);
        const soon = GLib.timeout_add(GLib.PRIORITY_DEFAULT, ON_ITS_WAY, () => (this._letGo?.(), GLib.SOURCE_REMOVE));
        this._letGo = () => {
            this._letGo = null;
            GLib.source_remove(soon);
            grab.dismiss();
            nobody.destroy();
        };
    }

    /** @param {any} event */
    _ours(event) {
        return event.get_source_device()?.get_device_name() === OURS;
    }

    /** Whether it was made for the window before. Only ours: the user knows where they type. @param {any} event */
    _late(event) {
        const unaware = this._others && this.meant && this.meant !== this._had?.get_id();
        if (event.type() !== Clutter.EventType.KEY_PRESS || !this._used() || !this._ours(event))
            return false;
        const late = event.get_time_us() < this._leftAt || unaware;
        if (late) {
            console.warn('computer-dive: a key that was meant for the window before did not go to the one in front now');
            this._lost();
        } else {
            this._passedAt = GLib.get_monotonic_time();
        }
        return late;
    }

    destroy() {
        this._letGo?.();
        global.display.disconnect(this._focus);
        delete this._method.notify_key_event;
    }
}
