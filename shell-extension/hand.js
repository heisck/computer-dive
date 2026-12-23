// The agent's own hand: it presses where the agent points while the user's pointer stays where they have it. GNOME has one
// pointer, so it is taken to the place and back again within one turn of the compositor, which draws nothing in between.
// To have it stay somewhere, a copy of the motion that took it there is handed to GNOME once more after it is back: GNOME and the
// app then go by the copy, while the pointer itself is at the user's place, and whatever the user does with it happens there.
// Only while a button is held down does it really have to stay away; a picture of it (picture.js) stands in for that long.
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
/** The user has let go of the mouse, more or less, once it has been still for this long. */
const STILL_MS = 80;
/** No trip there and back takes this long, unless the screen was just locked or the like. */
const LOST_MS = 300;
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
    /** Where it is to stay for the agent. @type {[number, number] | null} */
    _held = null;
    _until = 0;
    _timer = 0;
    /** Our button is down there, and the pointer with it. */
    _down = false;
    /** When the user last moved it. */
    _userAt = 0;
    /** @type {number[]} */
    _last = [0, 0];
    /** The trip that is under way. @type {{to: number[], from: number[], there: any, done: (there: any) => void} | null} */
    _trip = null;
    _watch = 0;
    /** Presses of the user's that came where the pointer was for the agent. They get them back where they made them. @type {number[]} */
    _stray = [];
    /** The button that we press. */
    _ours = 0;
    _grabbed = 0;
    /** @type {any} */
    _grab = null;

    /** @param {import('./takeover.js').Takeover} takeover is told which motions are ours */
    constructor(takeover) {
        this._takeover = takeover;
        this._picture = new Picture(() => this._place());
        this._tracker = global.backend.get_cursor_tracker();
        this._idle = global.backend.get_core_idle_monitor();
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
        const home = homes.reduce((best, h) => far(h) < far(best) ? h : best);
        // Pushed against an edge, it stays there, however far away the pointer itself could still go.
        const [w, h] = global.display.get_size();
        const inside = [Math.max(0, Math.min(home[0], w - 1)), Math.max(0, Math.min(home[1], h - 1))];
        this._off = [this._off[0] + home[0] - inside[0], this._off[1] + home[1] - inside[1]];
        return this._home = inside;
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

    /** From where a button was held down. */
    _back() {
        if (this._down)
            this._press(BUTTONS.left, RELEASED);
        this._down = false;
        const [dx, dy] = this._off;
        if (dx || dy)
            this._by(-dx, -dy);
        this._off = [0, 0];
        this._watching(false);
        this._picture.back();
    }

    /** The pointer has moved. */
    _seen() {
        const [x, y] = this._place();
        if (!this._trip && Math.hypot(x - this._last[0], y - this._last[1]) > 0.5) {
            this._last = [x, y];
            this._userAt = now();
            // GNOME has gone with it, so the app under it gives it the picture.
            if (this._held && !this._busy && !this._down)
                this._picture.back();
        }
        this._picture.follow();
    }

    /**
     * There, `what`, and back, all in one go. Comes with a copy of the motion that led there, once GNOME has been through all of it.
     * @param {number} x @param {number} y @param {() => void} [what] @returns {Promise<any>}
     */
    _go(x, y, what) {
        const from = this._at();
        const over = new Promise(done => (this._trip = {to: [x, y], from, there: null, done}));
        this._watching(true);
        this._takeover.expect(x, y);
        this._takeover.expect(from[0], from[1]);
        // From a place it already takes the pointer to be at, GNOME tells X11 apps of the distance alone, and they go that much too far.
        const [atX, atY] = this._taken();
        if (Math.hypot(atX - from[0], atY - from[1]) > 0.5)
            this._wake();
        const scale = St.ThemeContext.get_for_stage(global.stage).scale_factor, dx = (x - from[0]) / scale, dy = (y - from[1]) / scale;
        this._device.notify_relative_motion(now(), dx, dy);
        what?.();
        this._device.notify_relative_motion(now(), -dx, -dy);
        const late = GLib.timeout_add(GLib.PRIORITY_DEFAULT, LOST_MS, () => (this._arrived(), GLib.SOURCE_REMOVE));
        return over.finally(() => GLib.source_remove(late));
    }

    _arrived() {
        const trip = this._trip;
        this._trip = null;
        if (!this._down && !this._busy)
            this._watching(false);
        trip?.done(trip.there);
    }

    /** GNOME takes the pointer to be there from now on, though it is with the user, until they do something with it. @param {number} x @param {number} y */
    async _stand(x, y) {
        const there = await this._go(x, y);
        there?.put();
        return there;
    }

    /** GNOME learns again where the pointer is. */
    _wake() {
        this._device?.notify_relative_motion(now(), 0, 0);
    }

    /**
     * Has us see each event just before GNOME hands it on. An extension can't have that any other way for those that go to apps, but the
     * one that tells of the user being back at the computer comes at the right moment, and once each time.
     * @param {boolean} on
     */
    _watching(on) {
        if (!on) {
            if (this._watch)
                this._idle.remove_watch(this._watch);
            this._watch = 0;
            this._free();
        } else if (!this._watch) {
            this._watch = this._idle.add_user_active_watch(() => {
                this._watch = 0;
                this._watching(true);
                this._free();
                const event = Clutter.get_current_event();
                if (event)
                    this._event(event);
            });
        }
    }

    /** @param {any} event */
    _event(event) {
        const type = event.type(), trip = this._trip;
        if (type === Clutter.EventType.MOTION && trip) {
            const [x, y] = event.get_coords();
            const away = Math.hypot(x - trip.from[0], y - trip.from[1]), off = Math.hypot(x - trip.to[0], y - trip.to[1]);
            if (!trip.there && off <= away)
                trip.there = event.copy();
            else if (trip.there && away <= off)
                this._arrived();
            return;
        }
        const press = type === Clutter.EventType.BUTTON_PRESS;
        // A button that isn't ours, while the pointer isn't where the user has it.
        if (!press && type !== Clutter.EventType.BUTTON_RELEASE || !(this._down || trip?.there) || event.get_button() === this._ours)
            return;
        if (press)
            this._stray.push(event.get_button());
        // This keeps this one event from the app. It is over with the next one, or in a moment.
        this._grab = global.stage.grab(this._picture.actor);
        this._grabbed = GLib.timeout_add(GLib.PRIORITY_HIGH, 20, () => (this._grabbed = 0, this._free(), GLib.SOURCE_REMOVE));
    }

    _free() {
        if (this._grabbed)
            GLib.source_remove(this._grabbed);
        this._grabbed = 0;
        this._grab?.dismiss();
        this._grab = null;
    }

    /** What the user pressed meanwhile, where they have the pointer. */
    async _giveBack() {
        const buttons = this._stray.splice(0);
        if (!buttons.length)
            return;
        while (this._device && global.get_pointer()[2] & HELD)
            await sleep(5);
        for (const button of this._device ? buttons : []) {
            this._press(button, PRESSED);
            this._press(button, RELEASED);
        }
    }

    /** Our button goes up. The user's own finger may have come down on it meanwhile, which GNOME tells nobody: then it isn't up before they lift it. */
    async _letUp(x, y) {
        this._press(BUTTONS.left, RELEASED);
        this._down = false;
        await sleep(2);
        if (this._device && global.get_pointer()[2] & Clutter.ModifierType.BUTTON1_MASK) {
            this._stray.push(BUTTONS.left);
            while (this._device && global.get_pointer()[2] & Clutter.ModifierType.BUTTON1_MASK) {
                this._to(x, y);
                await sleep(5);
            }
        }
    }

    /** @param {number} button @param {any} state */
    _press(button, state) {
        this._device.notify_button(now(), button, state);
    }

    /**
     * For how many ms GNOME has to take the pointer to be there for the click to be taken. Most apps get all of it as one; an open menu
     * closes instead if the pointer is gone too soon, X11 apps look where it is only when they get to the click, and so does GNOME's own top bar.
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
     * @param {number} x @param {number} y @param {number} ours @param {() => void} what
     */
    async _there(x, y, ours, what) {
        if (!this._mayI())
            return false;
        this._busy = true;
        this._ours = ours;
        const stay = this._stay(x, y);
        this._drop();
        this._picture.keep();
        try {
            const there = await this._go(x, y, what);
            if (stay && this._device) {
                there?.put();
                await sleep(stay);
                this._wake();
            }
        } finally {
            this._busy = false;
            this._watching(false);
        }
        this._giveBack();
        return true;
    }

    /** @param {number} x @param {number} y @param {keyof typeof BUTTONS} button @param {number} count */
    tap(x, y, button, count) {
        const which = BUTTONS[button] ?? BUTTONS.left;
        return this._there(x, y, which, () => {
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
        return this._there(x, y, 0, () => {
            for (let i = 0; i < Math.min(Math.abs(steps), 200); i++)
                this._device.notify_discrete_scroll(now(), way, Clutter.ScrollSource.WHEEL);
        });
    }

    /** Along the way at a speed that apps can follow. @param {[number, number][]} path */
    async drag(path) {
        if (!this._mayI())
            return false;
        this._busy = true;
        this._drop();
        const last = path[path.length - 1];
        try {
            this._start(...path[0]);
            for (const place of path.slice(1)) {
                await sleep(5);
                if (!this._device)
                    return true;
                this._to(...place);
            }
            await sleep(5);
            // The user may have moved it meanwhile, and it is to be let go at the very place.
            if (this._device) {
                this._to(...last);
                await this._letUp(...last);
            }
        } finally {
            this._busy = false;
            if (this._device)
                this._back();
        }
        this._giveBack();
        return true;
    }

    /** Our button goes down there, and the pointer stays with it. @param {number} x @param {number} y */
    _start(x, y) {
        this._ours = BUTTONS.left;
        this._picture.keep();
        this._picture.stand();
        this._watching(true);
        this._to(x, y);
        this._down = true;
        this._press(BUTTONS.left, PRESSED);
    }

    /**
     * It stays there, for what shows only under the pointer and for games, until `HELD_MS` have gone by or the next click. While the user
     * moves it or holds a button down it is theirs, and it goes back once they are done; false while they hold a button down.
     * @param {number} x @param {number} y
     */
    async point(x, y) {
        if (!this._mayI())
            return false;
        this._until = now() + HELD_MS * 1000;
        this._held = [x, y];
        if (this._down) {
            this._to(x, y);
            return true;
        }
        this._timer ||= GLib.timeout_add(GLib.PRIORITY_DEFAULT, 30, () => {
            if (!this._held || now() > this._until) {
                this._timer = 0;
                this.rest();
                return GLib.SOURCE_REMOVE;
            }
            if (!this._busy && !this._down && !this._isThere() && now() - this._userAt > STILL_MS * 1000 && this._mayI())
                this._hold();
            return GLib.SOURCE_CONTINUE;
        });
        if (!this._isThere())
            await this._hold();
        return true;
    }

    /** Where GNOME takes the pointer to be. */
    _taken() {
        const {x, y} = global.stage.get_context().get_backend().get_pointer_sprite(global.stage).get_coords();
        return [x, y];
    }

    /** Whether that is the agent's place. */
    _isThere() {
        const [x, y] = this._taken();
        return !!this._held && Math.hypot(x - this._held[0], y - this._held[1]) < 1.5;
    }

    async _hold() {
        if (!this._held)
            return;
        this._busy = true;
        this._ours = 0;
        this._picture.keep();
        this._picture.stand();
        try {
            await this._stand(...this._held);
        } finally {
            this._busy = false;
            this._watching(false);
        }
        this._giveBack();
    }

    /** The left button where the pointer is staying; false if it isn't. @param {boolean} down */
    async press(down) {
        if (!this._held || !down && !this._down)
            return !!this._held;
        if (down === this._down)
            return true;
        const [x, y] = this._held;
        if (down) {
            if (!this._mayI())
                return false;
            this._start(x, y);
            return true;
        }
        this._busy = true;
        try {
            this._to(x, y);
            await this._letUp(x, y);
        } finally {
            this._busy = false;
            if (this._device)
                this._back();
        }
        await this._hold();
        this._giveBack();
        return true;
    }

    _drop() {
        if (this._down)
            this._back();
        if (this._held)
            this._picture.back();
        this._held = null;
    }

    /** GNOME goes by the user's pointer again. */
    rest() {
        if (this._busy || !this._held && !this._down)
            return;
        this._drop();
        this._wake();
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
        if (this._timer)
            GLib.source_remove(this._timer);
        if (this._device && this._down)
            this._back();
        this._watching(false);
        this._arrived();
        this._picture.destroy();
        this._device?.run_dispose();
        this._device = null;
    }
}
