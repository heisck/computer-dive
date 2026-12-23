// GNOME lights up a "Stop Screen Sharing" button in the top bar for as long as anything holds the screen and the pointer.
// For Computer Dive that is always, and its own bead already shows it, so its session is left out. Any other still shows.
import GLib from 'gi://GLib';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

const EXPECT_US = 3 * GLib.TIME_SPAN_SECOND;
// One for the screen, one for the pointer and the keyboard.
const HANDLES = 2;

export class Sharing {
    constructor() {
        this._until = 0;
        this._left = 0;
        this._controller = global.backend.get_remote_access_controller();
        // Connected after the button's own handler, so the button already knows the session.
        this._new = this._controller?.connect('new-handle', (_controller, handle) => this._started(handle));
    }

    // The next session to begin is ours.
    expect() {
        this._until = GLib.get_monotonic_time() + EXPECT_US;
        this._left = HANDLES;
    }

    _started(handle) {
        if (!this._left || GLib.get_monotonic_time() > this._until)
            return;
        this._left--;
        const button = Main.panel.statusArea.screenSharing;
        if (!button?._handles?.delete(handle))
            return;
        button._sync();
        // It would otherwise stay for its first five seconds.
        if (!button._handles.size && button._hideIndicatorId) {
            GLib.source_remove(button._hideIndicatorId);
            button._hideIndicator();
        }
    }

    destroy() {
        if (this._new)
            this._controller.disconnect(this._new);
    }
}
