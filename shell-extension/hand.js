// The agent's own hand: it presses where the agent points while the user's pointer stays where they left it. GNOME has one
// pointer, so it is taken to the place and back again within one turn of the compositor, which draws nothing in between.
import Clutter from 'gi://Clutter';
import GLib from 'gi://GLib';
import Meta from 'gi://Meta';

const BUTTONS = {left: Clutter.BUTTON_PRIMARY, middle: Clutter.BUTTON_MIDDLE, right: Clutter.BUTTON_SECONDARY};
const HELD = Clutter.ModifierType.BUTTON1_MASK | Clutter.ModifierType.BUTTON2_MASK | Clutter.ModifierType.BUTTON3_MASK;
const {PRESSED, RELEASED} = Clutter.ButtonState;
const now = () => GLib.get_monotonic_time();
/** @param {number} ms @returns {Promise<void>} */
const sleep = ms => new Promise(done => GLib.timeout_add(GLib.PRIORITY_HIGH, ms, () => (done(), GLib.SOURCE_REMOVE)));

export class Hand {
    /** @type {any} */
    _device = null;
    _busy = false;

    /** @param {(x: number, y: number) => void} expect tells the takeover watch that a motion is ours */
    constructor(expect) {
        this._expect = expect;
    }

    // Apps need a moment to learn of a new pointer, so it is made before it is first used.
    ready() {
        this._seat = global.stage.get_context().get_backend().get_default_seat();
        this._device ??= this._seat.create_virtual_device(Clutter.InputDeviceType.POINTER_DEVICE);
    }

    /** @param {number} x @param {number} y */
    _to(x, y) {
        this._expect(x, y);
        this._device.notify_absolute_motion(now(), x, y);
    }

    /** @param {number} button @param {any} state */
    _press(button, state) {
        this._device.notify_button(now(), button, state);
    }

    /**
     * How many ms the pointer has to stay for the click to be taken. Most apps get all of it as one; an open menu closes instead if the
     * pointer is gone too soon, X11 apps look where it is only when they get to the click, and so does GNOME's own top bar.
     * @param {number} x @param {number} y
     */
    _stay(x, y) {
        const under = global.get_window_actors().map((/** @type {any} */ a) => a.meta_window).reverse().find((/** @type {any} */ w) => {
            const r = w.get_buffer_rect();
            return !w.minimized && x >= r.x && y >= r.y && x < r.x + r.width && y < r.y + r.height;
        });
        if (!under)
            return 30;
        if (under.get_client_type() === Meta.WindowClientType.X11)
            return 16;
        return [Meta.WindowType.DROPDOWN_MENU, Meta.WindowType.POPUP_MENU, Meta.WindowType.COMBO].includes(under.get_window_type()) ? 3 : 0;
    }

    /**
     * False: not now, the user is holding a button down.
     * @param {number} x @param {number} y @param {keyof typeof BUTTONS} button @param {number} count
     */
    async tap(x, y, button, count) {
        if (!this._mayI())
            return false;
        this._busy = true;
        const [homeX, homeY] = global.get_pointer(), which = BUTTONS[button] ?? BUTTONS.left, stay = this._stay(x, y);
        const show = stay ? this._hide() : () => {};
        try {
            this._to(x, y);
            for (let i = 0; i < count; i++) {
                this._press(which, PRESSED);
                this._press(which, RELEASED);
            }
            if (stay)
                await sleep(stay);
            this._to(homeX, homeY);
        } finally {
            show();
            this._busy = false;
        }
        return true;
    }

    /** Along the way at a speed that apps can follow, out of sight. @param {[number, number][]} path */
    async drag(path) {
        if (!this._mayI())
            return false;
        this._busy = true;
        const [homeX, homeY] = global.get_pointer(), show = this._hide();
        try {
            this._to(...path[0]);
            this._press(BUTTONS.left, PRESSED);
            for (const place of path.slice(1)) {
                await sleep(5);
                if (!this._device)
                    return true;
                this._to(...place);
            }
            await sleep(5);
            this._press(BUTTONS.left, RELEASED);
            this._to(homeX, homeY);
        } finally {
            show();
            this._busy = false;
        }
        return true;
    }

    /** Nobody is to see the pointer away from its place. Returns what shows it again. */
    _hide() {
        const tracker = global.backend.get_cursor_tracker(), seat = this._seat;
        // Without this apps would lose the pointer while it is hidden.
        seat.inhibit_unfocus();
        tracker.inhibit_cursor_visibility();
        return () => {
            tracker.uninhibit_cursor_visibility();
            seat.uninhibit_unfocus();
        };
    }

    _mayI() {
        this.ready();
        return !this._busy && !(global.get_pointer()[2] & HELD);
    }

    destroy() {
        this._device?.run_dispose();
        this._device = null;
    }
}
