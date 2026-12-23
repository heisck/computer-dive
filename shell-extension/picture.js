// The picture of the user's pointer, for as long as the real one can't be shown: it is away for the agent, or an app gave it another
// picture (a text cursor, a hand) because of what the agent did. It goes where the user moves it, and the real one takes over once
// they have moved and the app has caught up.
import Clutter from 'gi://Clutter';
import GLib from 'gi://GLib';
import GObject from 'gi://GObject';
import St from 'gi://St';

const WATCH_MS = 300; // after something was done, this is how long an app may take to change the picture for it
const SETTLE_MS = 60;
/** For tests, which can only look at pictures of the screen. */
const EVERYWHERE = !!GLib.getenv('DIVE_SHOW_POINTER');
const now = () => GLib.get_monotonic_time() / 1000;

// Drawn over everything on the stage, but not in the pictures that the agent gets of the screen, where the pointer isn't either.
const Drawn = GObject.registerClass(class ComputerDivePointer extends Clutter.Effect {
    /** @type {any} */
    texture = null;
    /** This is for the screen itself, and not for a picture that someone takes of it. */
    onScreen = false;
    /** @type {[number, number, number, number]} */
    box = [0, 0, 0, 0];

    /** @param {any} node @param {any} context @param {any} flags */
    vfunc_paint(node, context, flags) {
        super.vfunc_paint(node, context, flags);
        if (!this.texture || !this.onScreen && !EVERYWHERE)
            return;
        this.onScreen = false;
        const [x, y, w, h] = this.box;
        const picture = new Clutter.TextureNode(this.texture, null, Clutter.ScalingFilter.LINEAR, Clutter.ScalingFilter.LINEAR);
        picture.add_rectangle(new Clutter.ActorBox({x1: x, y1: y, x2: x + w, y2: y + h}));
        node.add_child(picture);
    }
});

export class Picture {
    /** What the pointer looked like before. @type {{texture: any, hot: number[], scale: number} | null} */
    _was = null;
    _standing = false;
    /** It is away, so its picture is not the user's. */
    _away = false;
    _watchUntil = 0;
    _changedAt = 0;
    /** Where the user has it, and whether they have moved it since. @type {number[]} */
    _at = [0, 0];
    _moved = false;
    _timer = 0;

    /** @param {() => number[]} place where the user has the pointer */
    constructor(place) {
        this._place = place;
        this._tracker = global.backend.get_cursor_tracker();
        this._changes = this._tracker.connect('cursor-changed', () => this._changed());
        this._drawn = new Drawn();
        this._paints = global.stage.connect('paint-view', () => (this._drawn.onScreen = this._standing));
    }

    /** From now on it is to look as it does. */
    keep() {
        this._watchUntil = now() + WATCH_MS;
        if (this._standing)
            return;
        this._was = {texture: this._tracker.get_sprite(), hot: this._tracker.get_hot(), scale: this._tracker.get_scale()};
        this._at = this._place();
        this._moved = false;
    }

    /** The real one goes out of sight, and this is seen in its place. */
    stand() {
        this._away = true;
        this._show();
    }

    /** The real one is where the user has it. */
    back() {
        this._away = false;
        this._changedAt = now();
        this._watchUntil = now() + WATCH_MS;
        this._later();
    }

    _show() {
        if (this._standing || !this._was)
            return;
        this._standing = true;
        this._seat = global.stage.get_context().get_backend().get_default_seat();
        // Without this apps would lose the pointer while it is hidden.
        this._seat.inhibit_unfocus();
        this._drawn.texture = this._was.texture;
        this._draw();
        global.stage.add_effect(this._drawn);
        this._tracker.inhibit_cursor_visibility();
    }

    _hide() {
        if (!this._standing)
            return;
        this._standing = false;
        this._tracker.uninhibit_cursor_visibility();
        this._seat.uninhibit_unfocus();
        global.stage.remove_effect(this._drawn);
        this._drawn.texture = null;
        global.stage.queue_redraw();
    }

    _changed() {
        this._changedAt = now();
        if (!this._away && now() < this._watchUntil)
            this._show();
        this._later();
    }

    /** The pointer has moved, by whoever it was. */
    follow() {
        if (!this._was)
            return;
        const at = this._place();
        if (Math.hypot(at[0] - this._at[0], at[1] - this._at[1]) < 0.5)
            return;
        this._at = at;
        this._moved = true;
        if (this._standing)
            this._draw();
        this._later();
    }

    _draw() {
        if (!this._was?.texture)
            return;
        const {texture, hot, scale} = this._was;
        // It is as large as it is in the screen's own pixels, and begins on a whole one of them, as the real one does.
        const own = global.display.get_monitor_scale(global.display.get_current_monitor()) / St.ThemeContext.get_for_stage(global.stage).scale_factor;
        const [x, y] = this._at.map((v, i) => Math.round(v * own - hot[i] * scale) / own);
        this._drawn.box = [x, y, texture.get_width() * scale / own, texture.get_height() * scale / own];
        global.stage.queue_redraw();
    }

    /** Shows the real one again once the user has moved it and its picture has come to rest. */
    _later() {
        if (this._timer || !this._standing)
            return;
        this._timer = GLib.timeout_add(GLib.PRIORITY_DEFAULT, 20, () => {
            if (this._standing && (this._away || !this._moved || now() - this._changedAt < SETTLE_MS))
                return this._moved ? GLib.SOURCE_CONTINUE : (this._timer = 0, GLib.SOURCE_REMOVE);
            this._timer = 0;
            this._hide();
            return GLib.SOURCE_REMOVE;
        });
    }

    destroy() {
        if (this._timer)
            GLib.source_remove(this._timer);
        this._hide();
        this._tracker.disconnect(this._changes);
        global.stage.disconnect(this._paints);
    }
}
