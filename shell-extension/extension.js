// org.computerdive.Shell (docs/PROTOCOL.md): what GNOME only lets code inside the Shell do.
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';

import {Takeover} from './takeover.js';
import {Windows} from './windows.js';

const NAME = 'org.computerdive.Shell';
const PATH = '/org/computerdive/Shell';
const INTERFACE = `<node><interface name="${NAME}">
  <method name="GetWindows"><arg type="s" direction="out"/></method>
  <method name="FocusWindow"><arg type="t" name="id" direction="in"/><arg type="b" direction="out"/></method>
  <method name="WindowAction"><arg type="t" name="id" direction="in"/><arg type="s" name="what" direction="in"/><arg type="b" direction="out"/></method>
  <method name="Expect"><arg type="d" name="x" direction="in"/><arg type="d" name="y" direction="in"/></method>
  <signal name="WindowsChanged"/>
  <signal name="UserInput"><arg type="s" name="kind"/></signal>
</interface></node>`;

export default class ComputerDive extends Extension {
    /** @type {Map<string, number>} bus name of a caller → name watch */
    _clients = new Map();
    /** @type {Takeover | null} */
    _takeover = null;
    /** @type {Windows | null} */
    _windows = null;
    _object = 0;
    _owner = 0;

    enable() {
        const takeover = this._takeover = new Takeover(kind => this._signal('UserInput', new GLib.Variant('(s)', [kind])));
        const windows = this._windows = new Windows(() => this._signal('WindowsChanged', null));
        /** @type {Record<string, (...args: any[]) => any>} */
        const methods = {
            GetWindows: () => new GLib.Variant('(s)', [JSON.stringify(windows.list())]),
            FocusWindow: id => new GLib.Variant('(b)', [windows.focus(Number(id))]),
            WindowAction: (id, what) => new GLib.Variant('(b)', [windows.act(Number(id), what)]),
            Expect: (x, y) => takeover.expect(x, y),
        };
        const info = Gio.DBusNodeInfo.new_for_xml(INTERFACE).interfaces[0];
        this._object = Gio.DBus.session.register_object(PATH, info,
            (_bus, sender, _path, _iface, method, params, invocation) => {
                try {
                    this._remember(sender);
                    invocation.return_value(methods[method](...params.deepUnpack()) ?? null);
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
    }

    disable() {
        Gio.bus_unown_name(this._owner);
        Gio.DBus.session.unregister_object(this._object);
        this._clients.forEach(id => Gio.bus_unwatch_name(id));
        this._clients.clear();
        this._takeover?.destroy();
        this._windows?.destroy();
        this._takeover = this._windows = null;
        this._owner = this._object = 0;
    }
}
