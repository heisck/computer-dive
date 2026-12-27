// org.computerdive.Shell (docs/PROTOCOL.md): what GNOME only lets code inside the Shell do.
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';

import {Glass} from './glass.js';
import {Hand} from './hand.js';
import {Keys} from './keys.js';
import {Sharing} from './sharing.js';
import {Takeover} from './takeover.js';
import {Windows} from './windows.js';

const NAME = 'org.computerdive.Shell';
const PATH = '/org/computerdive/Shell';
const INTERFACE = `<node><interface name="${NAME}">
  <method name="GetWindows"><arg type="s" direction="out"/></method>
  <method name="Now"><arg type="t" name="n" direction="out"/><arg type="t" name="input" direction="out"/><arg type="s" name="windows" direction="out"/></method>
  <method name="FocusWindow"><arg type="t" name="id" direction="in"/><arg type="b" direction="out"/></method>
  <method name="OpenApp"><arg type="s" name="id" direction="in"/><arg type="b" name="another" direction="in"/><arg type="b" direction="out"/></method>
  <method name="WindowAction"><arg type="t" name="id" direction="in"/><arg type="s" name="what" direction="in"/><arg type="b" direction="out"/></method>
  <method name="Expect"><arg type="d" name="x" direction="in"/><arg type="d" name="y" direction="in"/></method>
  <method name="KeysFor"><arg type="t" name="id" direction="in"/></method>
  <method name="ExpectSession"/>
  <method name="Tap"><arg type="d" name="x" direction="in"/><arg type="d" name="y" direction="in"/><arg type="s" name="button" direction="in"/><arg type="u" name="count" direction="in"/><arg type="b" direction="out"/></method>
  <method name="Drag"><arg type="a(dd)" name="path" direction="in"/><arg type="b" direction="out"/></method>
  <method name="Scroll"><arg type="d" name="x" direction="in"/><arg type="d" name="y" direction="in"/><arg type="i" name="steps" direction="in"/><arg type="b" name="across" direction="in"/><arg type="b" direction="out"/></method>
  <method name="Point"><arg type="d" name="x" direction="in"/><arg type="d" name="y" direction="in"/><arg type="b" direction="out"/></method>
  <method name="Press"><arg type="b" name="down" direction="in"/><arg type="b" direction="out"/></method>
  <method name="Rest"/>
  <method name="Halt"/>
  <method name="KeepPicture"/>
  <method name="Glass"><arg type="s" name="name" direction="in"/><arg type="d" name="width" direction="in"/><arg type="s" name="lenses" direction="in"/><arg type="b" direction="out"/></method>
  <method name="GlassPose"><arg type="s" name="pose" direction="in"/><arg type="d" name="from" direction="in"/></method>
  <signal name="UserInput"><arg type="s" name="kind"/></signal>
  <signal name="KeyLost"/>
  <signal name="Windows"><arg type="t" name="n"/><arg type="s" name="windows"/></signal>
</interface></node>`;

export default class ComputerDive extends Extension {
    /** @type {Map<string, number>} bus name of a caller → name watch */
    _clients = new Map();
    /** @type {Takeover | null} */
    _takeover = null;
    /** @type {Windows | null} */
    _windows = null;
    /** @type {Hand | null} */
    _hand = null;
    /** @type {Keys | null} */
    _keys = null;
    /** @type {Sharing | null} */
    _sharing = null;
    /** @type {Glass | null} */
    _glass = null;
    _object = 0;
    _owner = 0;

    enable() {
        const takeover = this._takeover = new Takeover(kind => this._signal('UserInput', new GLib.Variant('(s)', [kind])));
        const hand = this._hand = new Hand(takeover);
        const keys = this._keys = new Keys(() => this._clients.size > 0, () => this._signal('KeyLost', null));
        const sharing = this._sharing = new Sharing();
        // Told as they change while somebody uses us, so that nobody has to ask before every step.
        const tell = () => this._clients.size && windows.changed() && this._signal('Windows', new GLib.Variant('(ts)', [windows.n, windows.text]));
        const windows = this._windows = new Windows(tell);
        const glass = this._glass = new Glass();
        /** @type {Record<string, (...args: any[]) => any>} */
        const methods = {
            GetWindows: () => new GLib.Variant('(s)', [JSON.stringify(windows.list())]),
            Now: () => (tell(), new GLib.Variant('(tts)', [windows.n, Math.floor(GLib.get_monotonic_time() / 1000) - global.backend.get_core_idle_monitor().get_idletime(), windows.text])),
            FocusWindow: id => new GLib.Variant('(b)', [windows.focus(Number(id))]),
            OpenApp: (id, another) => new GLib.Variant('(b)', [windows.open(id, another)]),
            WindowAction: (id, what) => new GLib.Variant('(b)', [windows.act(Number(id), what)]),
            Expect: (x, y) => takeover.expect(x, y),
            KeysFor: id => void (keys.meant = Number(id)),
            ExpectSession: () => (hand.ready(), sharing.expect()),
            Tap: async (x, y, button, count) => new GLib.Variant('(b)', [await hand.tap(x, y, button, count)]),
            Drag: async path => new GLib.Variant('(b)', [await hand.drag(path)]),
            Scroll: async (x, y, steps, across) => new GLib.Variant('(b)', [await hand.scroll(x, y, steps, across)]),
            Point: async (x, y) => new GLib.Variant('(b)', [await hand.point(x, y)]),
            Press: async down => new GLib.Variant('(b)', [await hand.press(down)]),
            Rest: () => hand.rest(),
            Halt: () => hand.halt(),
            KeepPicture: () => hand.keep(),
            Glass: (name, width, lenses, sender) => new GLib.Variant('(b)', [glass.set(sender, name, width, lenses)]),
            GlassPose: (pose, from) => glass.pose(pose, from),
        };
        const info = Gio.DBusNodeInfo.new_for_xml(INTERFACE).interfaces[0];
        this._object = Gio.DBus.session.register_object(PATH, info,
            async (_bus, sender, _path, _iface, method, params, invocation) => {
                try {
                    this._remember(sender);
                    // Glass also wants to know who asks: what it draws goes when they do.
                    invocation.return_value(await methods[method](...params.deepUnpack(), sender) ?? null);
                } catch (/** @type {any} */ error) {
                    logError(error);
                    invocation.return_dbus_error(`${NAME}.Error`, error.message);
                }
            }, null, null);
        this._owner = Gio.bus_own_name_on_connection(Gio.DBus.session, NAME, Gio.BusNameOwnerFlags.NONE, null, null);
    }

    /** @param {string} name @param {any} params */
    _signal(name, params) {
        Gio.DBus.session.emit_signal(null, PATH, NAME, name, params);
    }

    // Esc is only watched while something that uses us is running.
    /** @param {string} sender */
    _remember(sender) {
        if (this._clients.has(sender))
            return;
        this._clients.set(sender, Gio.bus_watch_name_on_connection(Gio.DBus.session, sender,
            Gio.BusNameWatcherFlags.NONE, null, () => this._forget(sender)));
        this._takeover?.watchKeys(true);
    }

    /** @param {string} sender */
    _forget(sender) {
        Gio.bus_unwatch_name(this._clients.get(sender) ?? 0);
        this._clients.delete(sender);
        if (!this._clients.size)
            this._takeover?.watchKeys(false);
        this._hand?.rest();
        this._glass?.drop(sender);
    }

    disable() {
        Gio.bus_unown_name(this._owner);
        Gio.DBus.session.unregister_object(this._object);
        this._clients.forEach(id => Gio.bus_unwatch_name(id));
        this._clients.clear();
        this._hand?.destroy();
        this._keys?.destroy();
        this._takeover?.destroy();
        this._windows?.destroy();
        this._sharing?.destroy();
        this._glass?.destroy();
        this._glass = null;
        this._takeover = this._windows = this._sharing = this._hand = this._keys = null;
        this._owner = this._object = 0;
    }
}
