// Notices the user taking the controls back: real pointer motion the agent didn't announce, or Esc.
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';

const ESCAPE = 0xff1b;
const EXPECT_MS = 250;
const ESC_MS = 3000; // ours is seen within a frame, but on a busy computer that can take a while; the first one seen ends it
const MOVE_PX = 10; // ignore a nudged desk; a hand moving the mouse passes this at once
const STILL_MS = 300;
const MONITOR_NAME = 'org.gnome.Orca.KeyboardMonitor';
const A11Y = ['org.freedesktop.a11y.Manager', '/org/freedesktop/a11y/Manager', 'org.freedesktop.a11y.KeyboardMonitor'];
const DBUS = ['org.freedesktop.DBus', '/org/freedesktop/DBus', 'org.freedesktop.DBus'];
const nowMs = () => GLib.get_monotonic_time() / 1000;

export class Takeover {
    constructor(emit) {
        this._emit = emit;
        this._expected = [];
        this._escOursUntil = 0;
        this._travel = 0;
        this._travelAt = 0;
        this._quietUntil = 0;
        this._last = global.get_pointer();
        this._tracker = global.backend.get_cursor_tracker();
        this._motion = this._tracker.connect('position-invalidated', () => this._moved());
        this._escArmed = false;
        this._wanted = false;
        this._a11y = new Gio.Settings({schema_id: 'org.gnome.desktop.a11y.applications'});
        this._reader = this._a11y.connect('changed::screen-reader-enabled', () => this._arm());
    }

    // The next motion to (x, y) is the agent's. Expect(-1, -1) marks the next Esc as the agent's.
    expect(x, y) {
        const now = nowMs();
        if (x < 0 && y < 0)
            this._escOursUntil = now + ESC_MS;
        else
            this._expected = [...this._expected.filter(e => e.until > now), {x, y, until: now + EXPECT_MS}].slice(-32);
    }

    /** Whether the user has moved the mouse just now. */
    moving() {
        return nowMs() - this._travelAt < STILL_MS;
    }

    _moved() {
        const [x, y] = global.get_pointer();
        const [lx, ly] = this._last;
        this._last = [x, y];
        const step = Math.hypot(x - lx, y - ly);
        if (step === 0)
            return;
        const now = nowMs();
        this._expected = this._expected.filter(e => e.until > now);
        if (this._expected.length) {
            // Ours land exactly where announced. Anything else in between is a hand on the mouse, even during a drag.
            const hit = this._expected.findIndex(e => Math.hypot(e.x - x, e.y - y) <= 4);
            if (hit >= 0) {
                this._expected.splice(0, hit + 1);
                return;
            }
        }
        this._travel = now - this._travelAt > 300 ? step : this._travel + step;
        this._travelAt = now;
        if (this._travel >= MOVE_PX && now >= this._quietUntil) {
            this._quietUntil = now + 500;
            this._travel = 0;
            this._emit('mouse');
        }
    }

    // Esc: Mutter only shows keys to an accessibility keyboard monitor without taking them from the app, and only to
    // whoever holds Orca's bus name. We hold it while Computer Dive is running, never while a screen reader is on,
    // and look at nothing but Esc.
    watchKeys(wanted) {
        this._wanted = wanted;
        this._arm();
    }

    _call(target, method, args, done) {
        Gio.DBus.session.call(...target, method, args, null, Gio.DBusCallFlags.NONE, 2000, null, (bus, result) => {
            try {
                done?.(bus.call_finish(result));
            } catch (/** @type {any} */ error) {
                console.warn(`computer-dive: ${method}: ${error.message}`);
            }
        });
    }

    _arm() {
        const want = this._wanted && !this._a11y.get_boolean('screen-reader-enabled');
        if (want === this._escArmed)
            return;
        this._escArmed = want;
        if (!want) {
            Gio.DBus.session.signal_unsubscribe(this._keys);
            this._keys = 0;
            this._call(A11Y, 'UnwatchKeyboard', null);
            this._call(DBUS, 'ReleaseName', new GLib.Variant('(s)', [MONITOR_NAME]));
            return;
        }
        this._keys = Gio.DBus.session.signal_subscribe(A11Y[0], A11Y[2], 'KeyEvent', A11Y[1], null,
            Gio.DBusSignalFlags.NONE, (...args) => {
                const [released, , keysym] = args[5].deepUnpack();
                if (released || keysym !== ESCAPE)
                    return;
                const now = nowMs();
                // Each press is reported twice, about a millisecond apart.
                if (now < this._escOursUntil)
                    this._escOursUntil = Math.min(this._escOursUntil, now + 30);
                else
                    this._emit('esc');
            });
        // ALLOW_REPLACEMENT | DO_NOT_QUEUE: a screen reader that wants the name gets it.
        this._call(DBUS, 'RequestName', new GLib.Variant('(su)', [MONITOR_NAME, 5]), reply => {
            if (reply.deepUnpack()[0] === 1 && this._escArmed)
                this._call(A11Y, 'WatchKeyboard', null);
        });
    }

    destroy() {
        this.watchKeys(false);
        this._tracker.disconnect(this._motion);
        this._a11y.disconnect(this._reader);
        this._a11y = null;
    }
}
