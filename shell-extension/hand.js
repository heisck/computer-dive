// The agent's own hand: it presses where the agent points while the user's pointer stays where they have it. GNOME has one
// pointer, so it is taken to the place and back again within one turn of the compositor, which draws nothing in between. Where it
// has to stay longer, a picture of it (picture.js) stands in, and goes where the user moves it.
import Clutter from 'gi://Clutter';
import GLib from 'gi://GLib';
import Meta from 'gi://Meta';
import St from 'gi://St';

import {Picture} from './picture.js';

const BUTTONS = {left: Clutter.BUTTON_PRIMARY, middle: Clutter.BUTTON_MIDDLE, right: Clutter.BUTTON_SECONDARY};
const HELD = Clutter.ModifierType.BUTTON1_MASK | Clutter.ModifierType.BUTTON2_MASK | Clutter.ModifierType.BUTTON3_MASK;
const {PRESSED, RELEASED} = Clutter.ButtonState;
/** How long the pointer stays at a place at most when nothing more is asked for. */
const HELD_MS = 5000;
/** By then the compositor's input thread has done a move that we asked for, however busy the computer is. */
const LANDS_US = 100000;
const now = () => GLib.get_monotonic_time();
/** @param {number} ms @returns {Promise<void>} */
const sleep = ms => new Promise(done => GLib.timeout_add(GLib.PRIORITY_HIGH, ms, () => (done(), GLib.SOURCE_REMOVE)));

export class Hand {
    /** @type {any} */
    _device = null;
    _busy = false;
    /** How far we have moved the pointer away from where the user has it. @type {[number, number]} */
    _off = [0, 0];
    /** @type {number[]} */
    _home = [0, 0];
    /** How far it was a moment ago. @type {{off: [number, number], until: number}[]} */
    _were = [];
    /** While it is staying somewhere for the agent, where the user had it then. @type {number[] | null} */
    _held = null;
    _down = false;
    _until = 0;
    _timer = 0;

    /** @param {import('./takeover.js').Takeover} takeover is told which motions are ours */
    constructor(takeover) {
        this._takeover = takeover;
        this._picture = new Picture(() => this._place());
        this._tracker = global.backend.get_cursor_tracker();
        this._motion = this._tracker.connect('position-invalidated', () => this._seen());
    }

    // Apps need a moment to learn of a new pointer, so it is made before it is first used.
    ready() {
        this._seat = global.stage.get_context().get_backend().get_default_seat();
        this._device ??= this._seat.create_virtual_device(Clutter.InputDeviceType.POINTER_DEVICE);
    }

    _at() {
        const [{x, y}] = this._tracker.get_pointer();
        return [x, y];
    }

    /**
     * Where the user has the pointer. The compositor's input thread moves it some time after we ask, so what is read may be from
     * before that: of the ways it could have been away by then, it is the one that has the user nearest to where they just were.
     */
    _place() {
        const [x, y] = this._at(), [wasX, wasY] = this._home;
        this._were = this._were.filter(w => w.until > now());
        const homes = [this._off, ...this._were.map(w => w.off)].map(([dx, dy]) => [x - dx, y - dy]);
        const far = (/** @type {number[]} */ h) => Math.hypot(h[0] - wasX, h[1] - wasY);
        return this._home = homes.reduce((best, h) => far(h) < far(best) ? h : best);
    }

    /**
     * Always by a distance and never to a place, so that what the user moves it meanwhile stays in.
     * @param {number} dx @param {number} dy
     */
    _by(dx, dy) {
        const [x, y] = this._place();
        this._takeover.expect(x + this._off[0] + dx, y + this._off[1] + dy);
        this._were.push({off: this._off, until: now() + LANDS_US});
        this._off = [this._off[0] + dx, this._off[1] + dy];
        // Where GNOME counts in the screen's own pixels, it makes a distance longer by the scale.
        const scale = St.ThemeContext.get_for_stage(global.stage).scale_factor;
        this._device.notify_relative_motion(now(), dx / scale, dy / scale);
    }

    /** @param {number} x @param {number} y */
    _to(x, y) {
        const [homeX, homeY] = this._place();
        this._by(x - homeX - this._off[0], y - homeY - this._off[1]);
    }

    _back() {
        if (this._timer)
            GLib.source_remove(this._timer);
        this._timer = 0;
        if (this._down)
            this._press(BUTTONS.left, RELEASED);
        this._down = false;
        this._held = null;
        const [dx, dy] = this._off;
        if (dx || dy)
            this._by(-dx, -dy);
        this._off = [0, 0];
        this._picture.back();
    }

    /** The pointer has moved. If it was the user, they get it back where it stays for the agent. */
    _seen() {
        if (this._held && !this._busy) {
            const [x, y] = this._place();
            if (Math.hypot(x - this._held[0], y - this._held[1]) > 0.5)
                this._back();
        }
        this._picture.follow();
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
     * @param {number} x @param {number} y @param {() => void} what
     */
    async _there(x, y, what) {
        if (!this._mayI())
            return false;
        this._busy = true;
        const stay = this._stay(x, y);
        this._picture.keep();
        try {
            if (stay)
                this._picture.stand();
            this._to(x, y);
            what();
            if (stay)
                await sleep(stay);
        } finally {
            this._busy = false;
            if (this._device)
                this._back();
        }
        return true;
    }

    /** @param {number} x @param {number} y @param {keyof typeof BUTTONS} button @param {number} count */
    tap(x, y, button, count) {
        const which = BUTTONS[button] ?? BUTTONS.left;
        return this._there(x, y, () => {
            for (let i = 0; i < count; i++) {
                this._press(which, PRESSED);
                this._press(which, RELEASED);
            }
        });
    }

    /** Turns the wheel there: down or to the right, or the other way below zero. @param {number} x @param {number} y @param {number} steps @param {boolean} across */
    scroll(x, y, steps, across) {
        const {UP, DOWN, LEFT, RIGHT} = Clutter.ScrollDirection;
        const way = across ? steps < 0 ? LEFT : RIGHT : steps < 0 ? UP : DOWN;
        return this._there(x, y, () => {
            for (let i = 0; i < Math.min(Math.abs(steps), 200); i++)
                this._device.notify_discrete_scroll(now(), way, Clutter.ScrollSource.WHEEL);
        });
    }

    /** Along the way at a speed that apps can follow. @param {[number, number][]} path */
    async drag(path) {
        if (!this._mayI())
            return false;
        this._busy = true;
        this._picture.keep();
        this._picture.stand();
        try {
            this._to(...path[0]);
            this._press(BUTTONS.left, PRESSED);
            this._down = true;
            for (const place of path.slice(1)) {
                await sleep(5);
                if (!this._device)
                    return true;
                this._to(...place);
            }
            await sleep(5);
            // The user may have moved it meanwhile, and it is to be let go at the very place.
            if (this._device)
                this._to(...path[path.length - 1]);
        } finally {
            this._busy = false;
            if (this._device)
                this._back();
        }
        return true;
    }

    /**
     * Stays there, for what shows only under the pointer and for games, until the user moves it, `HELD_MS` have gone by or the next click.
     * False while the user is moving it.
     * @param {number} x @param {number} y
     */
    point(x, y) {
        if (!this._mayI() || !this._held && this._takeover.moving())
            return false;
        if (!this._held) {
            this._picture.keep();
            this._picture.stand();
        }
        this._to(x, y);
        this._held = this._home;
        this._until = now() + HELD_MS * 1000;
        this._timer ||= GLib.timeout_add(GLib.PRIORITY_DEFAULT, 250, () => {
            if (now() < this._until)
                return GLib.SOURCE_CONTINUE;
            this._timer = 0;
            this._back();
            return GLib.SOURCE_REMOVE;
        });
        return true;
    }

    /** The left button where the pointer is staying; false if the user has it back. @param {boolean} down */
    press(down) {
        if (!this._held || down === this._down)
            return !!this._held;
        this._down = down;
        this._press(BUTTONS.left, down ? PRESSED : RELEASED);
        return true;
    }

    /** The user gets the pointer back. */
    rest() {
        if (this._held && !this._busy)
            this._back();
    }

    /** What is about to be done may change the pointer's picture, though the user does nothing. */
    keep() {
        if (!this._busy)
            this._picture.keep();
    }

    _mayI() {
        this.ready();
        return !this._busy && (this._down || !(global.get_pointer()[2] & HELD));
    }

    destroy() {
        this._tracker.disconnect(this._motion);
        if (this._device)
            this._back();
        this._picture.destroy();
        this._device?.run_dispose();
        this._device = null;
    }
}
