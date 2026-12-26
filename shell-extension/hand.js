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
import {ours} from './windows.js';

const BUTTONS = {left: Clutter.BUTTON_PRIMARY, middle: Clutter.BUTTON_MIDDLE, right: Clutter.BUTTON_SECONDARY};
const HELD = Clutter.ModifierType.BUTTON1_MASK | Clutter.ModifierType.BUTTON2_MASK | Clutter.ModifierType.BUTTON3_MASK;
const {PRESSED, RELEASED} = Clutter.ButtonState;
/** How long the pointer stays at a place at most when nothing more is asked for. */
const HELD_MS = 5000;
const DRAG_MS = 60;
/** From one place to the next along a drawn line, which has many. */
const STEP_MS = 6;
/** At a corner it stays for longer than a frame: apps only hear where the pointer is once in each, and would cut the corner. */
const CORNER_MS = 24;
/** Whether the way turns there by more than some 20°. @param {[number, number][]} path @param {number} i */
const corner = (path, i) => {
    const [[ax, ay], [bx, by], [cx, cy]] = [path[i - 1], path[i], path[i + 1]];
    const long = Math.hypot(bx - ax, by - ay) * Math.hypot(cx - bx, cy - by);
    return long > 0 && ((bx - ax) * (cx - bx) + (by - ay) * (cy - by)) / long < 0.94;
};
/** The user has let go of the mouse, more or less, once it has been still for this long. */
const STILL_MS = 80;
/** No trip there and back takes this long, unless the screen was just locked or the like. */
const LOST_MS = 300;
/** How long an X11 app may take to look where the pointer is when it is clicked. */
const X11_MS = 16;
const now = () => GLib.get_monotonic_time();
/** @param {number} ms @returns {Promise<void>} */
const sleep = ms => new Promise(done => GLib.timeout_add(GLib.PRIORITY_HIGH, ms, () => (done(), GLib.SOURCE_REMOVE)));

/** Tells an event from all others, but not from its own copy. @param {any} event */
const name = event => `${event.type()} ${event.get_time_us()} ${event.type() === Clutter.EventType.SCROLL ? '' : event.get_button()}`;

export class Hand {
    /** @type {any} */
    _device = null;
    _busy = false;
    /** Goes up when a long drag is to be let go where it has got to. */
    _cuts = 0;
    /** When what is under way is done. @type {Promise<void> | null} */
    _over = null;
    /** How far we have moved the pointer away from where the user has it. @type {[number, number]} */
    _off = [0, 0];
    /** @type {number[]} */
    _home = [0, 0];
    /** The same as far as GNOME has got, and what it still has to do. @type {number[]} */
    _seenOff = [0, 0];
    /** @type {number[][]} */
    _ways = [];
    /** @type {number[]} */
    _now = [0, 0];
    /** Where it is to stay for the agent. @type {[number, number] | null} */
    _held = null;
    _until = 0;
    _timer = 0;
    /** Our button is down there, and the pointer with it. */
    _down = false;
    /** It is on its way up. */
    _lifting = false;
    /** The user has pressed theirs at that very moment. */
    _caught = false;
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
    /** How many presses of it are still to come by. */
    _due = 0;
    _gone = false;
    /** The user has pressed theirs right before ours. */
    _spoilt = false;
    _grabbed = 0;
    /** @type {any} */
    _grab = null;
    /** GNOME takes the pointer to be at the agent's place. */
    _posed = false;
    /** What the user did in that time: kept until GNOME has the pointer where it is, and then on its way once more. @type {any[]} */
    _kept = [];
    /** @type {string[]} */
    _late = [];
    /** The time that the motion bears which `_pose` last put there. */
    _stood = 0;
    /** Until GNOME has been through that motion, and what says so; when it was put there. @type {Promise<any> | null} */
    _landing = null;
    /** @type {(() => void) | null} */
    _landed = null;
    _putAt = 0;
    /** When we last pressed one. @type {number[]} */
    _pressed = [];
    /** When we last let go of a button. */
    _upAt = 0;
    /** What waits for a motion of ours to have come. @type {{at: number, done: () => void} | null} */
    _through = null;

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
        if (this._gone)
            return;
        this._seat = global.stage.get_context().get_backend().get_default_seat();
        this._device ??= this._seat.create_virtual_device(Clutter.InputDeviceType.POINTER_DEVICE);
    }

    _at() {
        const [{x, y}] = this._tracker.get_pointer();
        return [x, y];
    }

    /** Where the user has the pointer. While it is away for the agent that is what its motions add up to without ours. */
    _place() {
        return this._down || this._lifting ? this._home : this._home = this._at();
    }

    /** It has moved while it is away; by us, if by just as much as is next. @param {number[]} at */
    _counted([x, y]) {
        const [dx, dy] = [x - this._now[0], y - this._now[1]], next = this._ways[0];
        this._now = [x, y];
        if (next && Math.abs(next[0] - dx) < 0.1 && Math.abs(next[1] - dy) < 0.1) {
            this._ways.shift();
            this._seenOff = [this._seenOff[0] + next[0], this._seenOff[1] + next[1]];
        }
        const home = [x - this._seenOff[0], y - this._seenOff[1]];
        // Pushed against an edge, it stays there, however far away the pointer itself could still go.
        const [w, h] = global.display.get_size();
        this._home = [Math.max(0, Math.min(home[0], w - 1)), Math.max(0, Math.min(home[1], h - 1))];
        const past = [home[0] - this._home[0], home[1] - this._home[1]];
        this._seenOff = [this._seenOff[0] + past[0], this._seenOff[1] + past[1]];
        this._off = [this._off[0] + past[0], this._off[1] + past[1]];
        this._picture.follow();
    }

    /**
     * Always by a distance and never to a place, so that what the user moves it meanwhile stays in.
     * @param {number} dx @param {number} dy
     */
    _by(dx, dy) {
        const [x, y] = this._place();
        this._takeover.expect(x + this._off[0] + dx, y + this._off[1] + dy);
        this._ways.push([dx, dy]);
        this._off = [this._off[0] + dx, this._off[1] + dy];
        // Where GNOME counts in the screen's own pixels, it makes a distance longer by the scale.
        const scale = St.ThemeContext.get_for_stage(global.stage).scale_factor;
        this._device.notify_relative_motion(now(), dx / scale, dy / scale);
    }

    /** @param {number} x @param {number} y */
    _to(x, y) {
        // What isn't a place would be counted in with every way after it, and none would arrive any more.
        if (!Number.isFinite(x) || !Number.isFinite(y))
            return;
        // With nothing of ours outstanding, where it is this moment is exact; what has been counted may lack the user's last bit.
        const [atX, atY] = this._ways.length ? this._place().map((v, i) => v + this._off[i]) : this._at();
        this._by(x - atX, y - atY);
    }

    /** From where a button was held down. */
    _back() {
        if (this._down)
            this._press(BUTTONS.left, RELEASED);
        this._down = false;
        const [dx, dy] = this._off;
        if (dx || dy)
            this._by(-dx, -dy);
        this._watching();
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
    async _go(x, y, what) {
        if (this._theirs())
            return null;
        const from = this._at();
        const over = new Promise(done => (this._trip = {to: [x, y], from, there: null, done}));
        this._watching();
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
        let late = GLib.timeout_add(GLib.PRIORITY_DEFAULT, LOST_MS, () => (late = 0, this._arrived(), GLib.SOURCE_REMOVE));
        const there = await over;
        if (late)
            GLib.source_remove(late);
        return there;
    }

    _arrived() {
        const trip = this._trip;
        this._trip = null;
        this._watching();
        trip?.done(trip.there);
    }

    /** GNOME takes the pointer to be there from now on, though it is with the user, until they do something with it. @param {number} x @param {number} y */
    async _stand(x, y) {
        this._pose(await this._go(x, y));
    }

    /** @param {any} there the copy of a motion */
    _pose(there) {
        // In the middle of a press of the user's it would drag what they hold over there.
        if (!there || !this._device || global.get_pointer()[2] & HELD || this._kept.length || this._late.length)
            return;
        this._posed = true;
        this._stood = there.get_time_us();
        this._landing = new Promise(done => {
            const landed = this._landed = () => {
                if (this._landed === landed)
                    this._landed = null;
                done(null);
            };
            sleep(LOST_MS).then(landed);
        });
        this._watching();
        there.put();
        this._putAt = now();
    }

    /** GNOME learns again where the pointer is. */
    _wake() {
        this._device?.notify_relative_motion(now(), 0, 0);
    }

    /**
     * Has us see each event just before GNOME hands it on, for as long as GNOME doesn't have the pointer where it is. An extension can't
     * have that any other way for those that go to apps, but the one that tells of the user being back at the computer comes at the
     * right moment, and once each time.
     */
    _watching() {
        if (!this._trip && !this._down && !this._lifting && !this._posed && !this._landed && !this._kept.length && !this._late.length) {
            if (this._watch)
                this._idle.remove_watch(this._watch);
            this._watch = 0;
            this._free();
        } else if (!this._watch) {
            this._watch = this._idle.add_user_active_watch(() => {
                this._watch = 0;
                this._watching();
                this._free();
                const event = Clutter.get_current_event();
                if (event)
                    this._event(event);
            });
        }
    }

    /** @param {any} event */
    _event(event) {
        const {MOTION, BUTTON_PRESS, BUTTON_RELEASE, SCROLL} = Clutter.EventType;
        const type = event.type(), trip = this._trip;
        if (type === MOTION) {
            const [x, y] = event.get_coords();
            if (this._through && event.get_time_us() >= this._through.at)
                this._through.done();
            // One made after it was put there comes after it, or in its stead: GNOME makes one of motions that follow each other.
            if (event.get_time_us() === this._stood || event.get_time_us() > this._putAt)
                this._landed?.();
            if (event.get_time_us() === this._stood) {
                // Only what `_pose` put there, which may come when the next trip has begun: nobody has moved.
                this._posed = true;
                this._watching();
                return;
            }
            if (this._down || this._lifting)
                this._counted([x, y]);
            if (trip) {
                const away = Math.hypot(x - trip.from[0], y - trip.from[1]), off = Math.hypot(x - trip.to[0], y - trip.to[1]);
                if (!trip.there && off <= away)
                    trip.there = event.copy();
                else if (trip.there && away <= off)
                    this._arrived();
            }
            if (!this._isThere() && !trip?.there && !this._down && !this._lifting) {
                // GNOME has the pointer where it is, so what the user did meanwhile can go on to where they did it.
                this._posed = false;
                this._late.push(...this._kept.map(e => (e.put(), name(e))));
                this._kept = [];
                this._watching();
            }
            return;
        }
        if (type !== BUTTON_PRESS && type !== BUTTON_RELEASE && type !== SCROLL)
            return;
        if (this._late[0] === name(event)) {
            this._late.shift();
            this._watching();
            return;
        }
        const button = type === SCROLL ? 0 : event.get_button();
        // Ours bear the time that we gave them.
        const own = type === BUTTON_PRESS && this._pressed.includes(event.get_time_us());
        if (own && (this._down || this._lifting) && !this._kept.length) {
            this._due--;
            this._caught = false;
            return;
        }
        // Not there yet, so this can't be ours: the user was a moment quicker, and ours won't come at all while they hold the button.
        const home = !this._seenOff[0] && !this._seenOff[1];
        const early = type === BUTTON_PRESS && (trip ? !trip.there : this._down && this._due > 0 && home);
        if (early && this._down)
            this._spoilt = true;
        // Once a press is kept, so is all that follows it.
        const away = trip ? trip.there : (this._down || this._lifting) && !home && !this._kept.length;
        if (this._lifting && away && button === this._ours) {
            // Ours is up already if this is a press, so it is a new one of the user's; `_letUp` sees that they hold it.
            // And if it went up only later than when we let go, they held it already and have lifted it by now.
            if (type === BUTTON_RELEASE && !this._caught && event.get_time_us() - this._upAt > 5000 && !this._stray.includes(button))
                this._stray.push(button);
            this._caught ||= type === BUTTON_PRESS;
            if (this._caught)
                this._stop();
        } else if (away) {
            // The pointer itself is with the agent, so this one has the wrong place.
            if (type === SCROLL)
                return;
            if (button === this._ours) {
                if (own) {
                    this._due--;
                    this._caught = false;
                    return;
                }
                if (type === BUTTON_PRESS) {
                    this._caught = true;
                    // Theirs came between our getting there and our press, which GNOME then leaves out.
                    if (this._down && this._due > 0)
                        this._spoilt = true;
                } else if (!this._caught) {
                    return;
                } else {
                    this._caught = false;
                }
            }
            if (type === BUTTON_PRESS)
                this._stray.push(button);
            this._stop();
        } else if (this._late.length) {
            this._late.push(name(event));
            event.copy().put();
            this._stop();
        } else if (this._posed || this._kept.length || early) {
            // An app is told of a press without its place: it takes it to be where the pointer last moved. So GNOME has to learn of that first.
            if (!this._kept.length)
                this._wake();
            this._kept.push(event.copy());
            this._stop();
        }
    }

    /** Keeps this one event from the app. It is over with the next one, or in a moment. */
    _stop() {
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

    /** Returns once all that was kept of what the user did is on its way. It never stays behind, or all that they do next would too. */
    async _settle() {
        for (let i = 0; this._device && !this._down && (this._kept.length || this._late.length); i++) {
            if (i === 40) {
                this._kept = [];
                this._late = [];
                this._watching();
                return;
            }
            if (this._kept.length)
                this._wake();
            await sleep(3);
        }
    }

    /** What the user pressed meanwhile, where they have the pointer. */
    async _giveBack() {
        await this._settle();
        const buttons = this._stray.splice(0);
        if (!buttons.length)
            return;
        while (this._device && global.get_pointer()[2] & HELD)
            await sleep(5);
        for (const button of this._device ? buttons : []) {
            this._press(button, PRESSED);
            this._press(button, RELEASED);
        }
        // The user may be at it again already, and has the first go.
        await sleep(20);
    }

    /** Our button goes up. The user's own finger may have come down on it meanwhile, which GNOME tells nobody: then it isn't up before they lift it. */
    async _letUp(x, y, stay = 2) {
        this._press(BUTTONS.left, RELEASED);
        this._down = false;
        this._lifting = true;
        this._watching();
        await sleep(stay);
        // On a busy computer it may only be that ours isn't up yet.
        if (this._device && global.get_pointer()[2] & Clutter.ModifierType.BUTTON1_MASK)
            await this._allThrough();
        if (this._device && global.get_pointer()[2] & Clutter.ModifierType.BUTTON1_MASK) {
            this._stray.push(BUTTONS.left);
            while (this._device && global.get_pointer()[2] & Clutter.ModifierType.BUTTON1_MASK) {
                this._to(x, y);
                await sleep(5);
            }
        }
        await this._goHome();
    }

    /** Back to the user's place, from where a button was held down. Up to the very moment it is there the user may press again. */
    async _goHome() {
        this._lifting = true;
        if (this._device) {
            this._back();
            await this._allThrough();
        }
        if (this._caught && !this._stray.includes(BUTTONS.left))
            this._stray.push(BUTTONS.left);
        this._lifting = false;
        this._caught = false;
    }

    /** Returns once GNOME has been through all that we did so far: it takes things in their order, and this motion is the last. */
    async _allThrough() {
        const at = now();
        let late = 0;
        await new Promise(done => {
            this._through = {at, done: () => done(null)};
            late = GLib.timeout_add(GLib.PRIORITY_DEFAULT, LOST_MS, () => (late = 0, done(null), GLib.SOURCE_REMOVE));
            this._device?.notify_relative_motion(at, 0, 0);
        });
        this._through = null;
        if (late)
            GLib.source_remove(late);
    }

    /** @param {number} button @param {any} state */
    _press(button, state) {
        const at = now();
        if (state === RELEASED)
            this._upAt = at;
        else
            this._pressed = [...this._pressed.slice(-7), at];
        this._device.notify_button(at, button, state);
    }

    /**
     * For how many ms GNOME has to take the pointer to be there for the click to be taken. Most apps get all of it as one; an open menu
     * closes instead if the pointer is gone too soon, X11 apps look where it is only when they get to the click, and so does GNOME's own top bar.
     * @param {number} x @param {number} y
     */
    _stay(x, y) {
        const under = this._under(x, y);
        if (!under)
            return 30;
        if (under.get_client_type() === Meta.WindowClientType.X11)
            return X11_MS;
        return [Meta.WindowType.DROPDOWN_MENU, Meta.WindowType.POPUP_MENU, Meta.WindowType.COMBO].includes(under.get_window_type()) ? 3 : 0;
    }

    /** @param {number} x @param {number} y */
    _isX11(x, y) {
        return this._under(x, y)?.get_client_type() === Meta.WindowClientType.X11;
    }

    /** The topmost window at a place that a click there goes to: not one of ours, which cover the screen and let it through. @param {number} x @param {number} y */
    _under(x, y) {
        return global.get_window_actors().filter((/** @type {any} */ a) => a.visible).map((/** @type {any} */ a) => a.meta_window).reverse().find((/** @type {any} */ w) => {
            const r = w.get_buffer_rect();
            return !w.minimized && !ours(w) && x >= r.x && y >= r.y && x < r.x + r.width && y < r.y + r.height;
        });
    }

    /**
     * False: not now, the user is holding a button down.
     * @param {number} x @param {number} y @param {number} ours @param {number} presses how often `what` presses it @param {() => void} what
     */
    async _there(x, y, ours, presses, what) {
        await this._turn();
        if (!this._mayI())
            return false;
        this._busy = true;
        this._ours = ours;
        this._due = presses;
        // Where it is staying already it goes on staying, and the click has all the time it needs.
        const stays = this._held && !this._down && Math.hypot(x - this._held[0], y - this._held[1]) < 1.5;
        const stay = stays ? 0 : this._stay(x, y);
        if (!stays)
            this._drop();
        this._picture.keep();
        let went = false;
        const trip = this._go(x, y, () => (went = true, what()));
        this._over = (async () => {
            try {
                let there = await trip;
                // GNOME went there but left our press out: the user was quicker with theirs. Once more, when they are done.
                while (went && there && this._due === presses && presses && this._device) {
                    if (this._theirs()) {
                        await sleep(5);
                    } else {
                        this._due = presses;
                        there = await this._go(x, y, what);
                    }
                }
                if (went && (stay || stays))
                    this._pose(there);
                if (went && this._device && stay) {
                    await sleep(stay);
                    this._wake();
                }
            } finally {
                await this._giveBack();
                // One that is done must not be waited for: it would be over at once, again and again, and GNOME would stand still.
                this._over = null;
                this._busy = false;
                this._watching();
            }
        })();
        // The click is on its way by now, and what comes next waits for its turn.
        if (stay)
            await this._over;
        return went;
    }

    /** Returns once nothing else is under way. */
    async _turn() {
        // A copy still on its way would come between our next motion and its press, and send X11 apps on by the whole distance.
        while (this._busy || this._landed)
            await (this._busy ? this._over ?? sleep(3) : this._landing);
        await this._settle();
    }

    /** @param {number} x @param {number} y @param {keyof typeof BUTTONS} button @param {number} count */
    tap(x, y, button, count) {
        const which = BUTTONS[button] ?? BUTTONS.left;
        if (which === BUTTONS.left && count === 1 && !this._held && this._isX11(x, y))
            return this._tapX11(x, y);
        return this._there(x, y, which, count, () => {
            for (let i = 0; i < count; i++) {
                this._press(which, PRESSED);
                this._press(which, RELEASED);
            }
        });
    }

    /**
     * As a drag that goes nowhere: the pointer is really there until the app has looked where it is. With GNOME only taking it to be there, any
     * motion of the user's in that time took it away, and the click was lost.
     * @param {number} x @param {number} y
     */
    async _tapX11(x, y) {
        await this._turn();
        if (!this._mayI())
            return false;
        this._busy = true;
        this._drop();
        try {
            if (!this._start(x, y))
                return false;
            // Let go of before it has come by, it would be taken for the user's.
            for (const end = now() + LOST_MS * 1000; this._device && this._due && !this._spoilt && now() < end;)
                await sleep(1);
            if (this._spoilt)
                return false;
            await this._letUp(x, y, X11_MS);
        } finally {
            if (this._device && this._down)
                await this._goHome();
            this._wake();
            await this._giveBack();
            this._busy = false;
        }
        return true;
    }

    /** Turns the wheel there: down or to the right, or the other way below zero. @param {number} x @param {number} y @param {number} steps @param {boolean} across */
    scroll(x, y, steps, across) {
        const {UP, DOWN, LEFT, RIGHT} = Clutter.ScrollDirection;
        const way = across ? steps < 0 ? LEFT : RIGHT : steps < 0 ? UP : DOWN;
        return this._there(x, y, 0, 0, () => {
            for (let i = 0; i < Math.min(Math.abs(steps), 200); i++)
                this._device.notify_discrete_scroll(now(), way, Clutter.ScrollSource.WHEEL);
        });
    }

    /** Along the way at a speed that apps can follow. @param {[number, number][]} path */
    async drag(path) {
        const cuts = this._cuts;
        await this._turn();
        if (!this._mayI())
            return false;
        this._busy = true;
        this._drop();
        const last = path[path.length - 1];
        if (cuts !== this._cuts) {
            this._busy = false;
            return true;
        }
        try {
            if (!this._start(...path[0]))
                return false;
            // By the clock, so that it takes no longer on a busy computer: a click of the user's that is over before it is lost.
            const time = path.length > 13 ? STEP_MS * path.length : DRAG_MS;
            let start = now(), i = 0;
            const whole = time * 1000 * path.length / (path.length + 1);
            while (i < path.length - 1 && cuts === this._cuts) {
                await sleep(5);
                if (!this._device)
                    return true;
                if (this._spoilt)
                    return false;
                const due = Math.max(i + 1, Math.min(path.length - 1, Math.floor((now() - start) / whole * path.length)));
                while (++i < due && !corner(path, i));
                this._to(...path[i]);
                if (i < path.length - 1 && corner(path, i)) {
                    await sleep(CORNER_MS);
                    // It goes on from here, not from where it would have been.
                    start = now() - i / path.length * whole;
                }
            }
            await sleep(5);
            // The user may have moved it meanwhile, and it is to be let go at the very place.
            if (this._device) {
                const end = cuts === this._cuts ? last : path[i];
                this._to(...end);
                await this._letUp(...end);
            }
        } finally {
            if (this._device && this._down) {
                await this._goHome();
                this._wake();
            }
            // Before anything else of ours: what is pressed while our button is down is lost.
            await this._giveBack();
            this._busy = false;
        }
        return true;
    }

    /** Our button goes down there, and the pointer stays with it. @param {number} x @param {number} y */
    _start(x, y) {
        this._ours = BUTTONS.left;
        this._picture.keep();
        this._picture.stand();
        if (this._theirs()) {
            this._picture.back();
            return false;
        }
        this._due = 1;
        this._spoilt = false;
        this._home = this._now = this._at();
        this._off = [0, 0];
        this._seenOff = [0, 0];
        this._ways = [];
        this._down = true;
        this._watching();
        this._to(x, y);
        this._press(BUTTONS.left, PRESSED);
        return true;
    }

    /**
     * It stays there, for what shows only under the pointer and for games, until `HELD_MS` have gone by or the next click. While the user
     * moves it or holds a button down it is theirs, and it goes back once they are done; false while they hold a button down.
     * @param {number} x @param {number} y
     */
    async point(x, y) {
        await this._turn();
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
            await this._giveBack();
            this._busy = false;
            this._watching();
        }
    }

    /** The left button where the pointer is staying; false if it isn't. @param {boolean} down */
    async press(down) {
        await this._turn();
        if (!this._held || !down && !this._down)
            return !!this._held;
        if (down === this._down)
            return true;
        const [x, y] = this._held;
        if (down) {
            if (!this._mayI())
                return false;
            return this._start(x, y);
        }
        this._busy = true;
        try {
            this._to(x, y);
            await this._letUp(x, y);
        } finally {
            await this._giveBack();
            this._busy = false;
        }
        await this._hold();
        return true;
    }

    _drop() {
        if (this._down)
            this._back();
        if (this._held)
            this._picture.back();
        this._held = null;
    }

    halt() {
        this._cuts++;
    }

    /** GNOME goes by the user's pointer again. */
    async rest() {
        await this._turn();
        if (!this._device || !this._held && !this._down)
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
        return !this._gone && !this._busy && (this._down || !this._theirs());
    }

    /** The user is holding a button down. To be asked right before the pointer goes, or what they hold would go with it. */
    _theirs() {
        return !!(global.get_pointer()[2] & HELD);
    }

    destroy() {
        this._tracker.disconnect(this._motion);
        if (this._timer)
            GLib.source_remove(this._timer);
        // What still waits for its turn must not begin any more.
        this._gone = true;
        if (this._device && (this._down || this._lifting))
            this._back();
        this._arrived();
        this._landed?.();
        this._posed = false;
        this._kept = [];
        this._late = [];
        this._watching();
        this._picture.destroy();
        this._device?.run_dispose();
        this._device = null;
    }
}
