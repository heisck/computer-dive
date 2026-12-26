// The picture of the user's pointer, for as long as the real one can't be shown: it is away for the agent, or an app gave it another
// picture (a text cursor, a hand) because of what the agent did. It goes where the user moves it, and the real one takes over once
// they have moved and the app has caught up.
import Clutter from 'gi://Clutter';
import GLib from 'gi://GLib';
import GObject from 'gi://GObject';
import St from 'gi://St';

const WATCH_MS = 300; // after something was done, this is how long an app may take to change the picture for it
const SETTLE_MS = 60;
const ROOM = 256; // the largest pointer it has room for
/** For tests, which can only look at pictures of the screen. */
const EVERYWHERE = !!GLib.getenv('DIVE_SHOW_POINTER');
const now = () => GLib.get_monotonic_time() / 1000;

// Drawn over everything on the stage, but not in the pictures that the agent gets of the screen, where the pointer isn't either.
const Sprite = GObject.registerClass({Implements: [Clutter.Content]}, class ComputerDivePointer extends GObject.Object {
    /** @type {any} */
    texture = null;
    /** This is for the screen itself, and not for a picture that someone takes of it. */
    onScreen = false;

    size = [0, 0];

    vfunc_get_preferred_size() {
        return [false, 0, 0];
    }

    /** @param {any} _actor @param {any} node @param {any} _context */
    vfunc_paint_content(_actor, node, _context) {
        if (!this.texture || !this.onScreen && !EVERYWHERE)
            return;
        const picture = new Clutter.TextureNode(this.texture, null, Clutter.ScalingFilter.LINEAR, Clutter.ScalingFilter.LINEAR);
        picture.add_rectangle(new Clutter.ActorBox({x1: 0, y1: 0, x2: this.size[0], y2: this.size[1]}));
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
        this._sprite = new Sprite();
        // Always there, though mostly with nothing to draw: one that is only just shown has no layout yet, and misses its first frame.
        this.actor = new Clutter.Actor({content: this._sprite, reactive: false, width: ROOM, height: ROOM});
        global.stage.add_child(this.actor);
        this._paints = [global.stage.connect('paint-view', () => (this._sprite.onScreen = true)),
            global.stage.connect('after-paint', () => (this._sprite.onScreen = false))];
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
        this._sprite.texture = this._was.texture;
        this._sprite.invalidate();
        global.stage.set_child_above_sibling(this.actor, null);
        this._draw();
        this._tracker.inhibit_cursor_visibility();
    }

    _hide() {
        if (!this._standing)
            return;
        this._standing = false;
        this._tracker.uninhibit_cursor_visibility();
        this._seat.uninhibit_unfocus();
        this._sprite.texture = null;
        this._sprite.invalidate();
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
        this._sprite.size = [texture.get_width() * scale / own, texture.get_height() * scale / own];
        // Not its position: that takes a new layout, and for one frame it would be seen where it stood the last time.
        this.actor.set({translation_x: x, translation_y: y});
    }

    /** The real one looks as the user's did: the app has put theirs back. */
    _restored() {
        const real = this._tracker.get_sprite(), [x, y] = this._tracker.get_hot(), was = this._was;
        return !!was && x === was.hot[0] && y === was.hot[1] && real?.get_width() === was.texture?.get_width() && real?.get_height() === was.texture?.get_height();
    }

    /**
     * Shows the real one again once the user has moved it and its picture has come to rest. A picture that isn't the one they had
     * may only be a busy app's, not yet put back: it gets as long as apps get to change it before it is taken to be right.
     */
    _later() {
        if (this._timer || !this._standing)
            return;
        this._timer = GLib.timeout_add(GLib.PRIORITY_DEFAULT, 20, () => {
            if (this._standing && (this._away || !this._moved || now() - this._changedAt < SETTLE_MS || now() < this._watchUntil && !this._restored()))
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
        this._paints.forEach(id => global.stage.disconnect(id));
        this.actor.destroy();
    }
}
