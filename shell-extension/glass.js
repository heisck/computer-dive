// Real glass under what Computer Dive shows. Only the compositor has what is behind our windows, so it draws the glass itself:
// a lens just below the window, for the bead and for every surface with text on it. Each lens keeps a copy of the part of the
// screen behind it, brings that up to date only where the screen is drawn anew, and shows it bent at its rim (shader.js), with
// what lies under a text frosted. Nothing runs while nothing behind it changes.
import Clutter from 'gi://Clutter';
import Cogl from 'gi://Cogl';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import GObject from 'gi://GObject';
import Graphene from 'gi://Graphene';
import Mtk from 'gi://Mtk';

import {BLUR, GLASS} from './shader.js';

const OURS = /^computer-dive$/i;
const MARGIN = 20; // around a lens, for its shadow
const TONES = {clear: 0, light: 1, dark: 2};
const SMALLER = 3; // the blur works on a copy this many times smaller
const PASSES = [0.6, 1.5, 2.5, 3.0];

/** @typedef {{id: string, x: number, y: number, w: number, h: number, radius: number, tone: number}} Shape */

/** @param {{declarations: string, code: string}} shader @param {any} context */
function pipelineOf(shader, context) {
    const pipeline = Cogl.Pipeline.new(context);
    const snippet = Cogl.Snippet.new(Cogl.SnippetHook.FRAGMENT, shader.declarations, null);
    snippet.set_replace(shader.code);
    pipeline.add_snippet(snippet);
    return pipeline;
}

/** Where an actor's rectangle of this size lands in the framebuffer it is being painted into, in its pixels. */
function boxOn(framebuffer, width, height) {
    const mvp = framebuffer.get_modelview_matrix().multiply(framebuffer.get_projection_matrix());
    const viewport = framebuffer.get_viewport4fv();
    const at = (/** @type {number} */ x, /** @type {number} */ y) => {
        const v = mvp.transform_vec4(new Graphene.Vec4().init(x, y, 0, 1));
        const w = v.get_w();
        return [viewport[0] + (v.get_x() / w + 1) / 2 * viewport[2], viewport[1] + (1 - v.get_y() / w) / 2 * viewport[3]];
    };
    const [x1, y1] = at(0, 0), [x2, y2] = at(width, height);
    // A whole number of pixels, where it is one but for the arithmetic.
    const near = (/** @type {number} */ n) => Math.abs(n - Math.round(n)) < 0.01 ? Math.round(n) : n;
    return {x: near(x1), y: near(y1), width: near(x2 - x1), height: near(y2 - y1)};
}

/** A texture to draw into. @param {any} context @param {number} width @param {number} height */
function canvas(context, width, height) {
    const texture = Cogl.Texture2D.new_with_size(context, width, height);
    const buffer = Cogl.Offscreen.new_with_texture(texture);
    buffer.allocate();
    buffer.orthographic(0, 0, width, height, -1, 1);
    return {texture, buffer, width, height};
}

const Content = GObject.registerClass({Implements: [Clutter.Content]}, class ComputerDiveGlass extends GObject.Object {
    /** @type {Lens} */
    lens;

    vfunc_get_preferred_size() {
        return [false, 0, 0];
    }

    /** @param {any} actor @param {any} node @param {any} context */
    vfunc_paint_content(actor, node, context) {
        try {
            this.lens.paint(actor, node, context);
        } catch (/** @type {any} */ error) {
            // Once: an error here would come with every frame.
            if (!this.lens.failed)
                logError(error, 'computer-dive glass');
            this.lens.failed = true;
        }
    }
});

class Lens {
    failed = false;
    /** [x, y, w, h] in its window's units */
    at = [0, 0, 0, 0];
    /** The copy of what is behind, and the two the blur goes between. @type {any} */
    _copy = null;
    /** @type {any[]} */
    _small = [];
    /** Where on the screen the copy was taken from. */
    _from = '';
    _again = 0;
    _asked = 0;
    _gone = false;

    /** @param {any} shared @param {{radius: number, tone: number, frost: number, half: number[], unit: number}} shape */
    constructor(shared, shape) {
        this._shared = shared;
        this.shape = shape;
        this._pipeline = shared.pipeline.copy();
        for (const layer of [0, 1]) {
            this._pipeline.set_layer_filters(layer, Cogl.PipelineFilter.LINEAR, Cogl.PipelineFilter.LINEAR);
            this._pipeline.set_layer_wrap_mode(layer, Cogl.PipelineWrapMode.CLAMP_TO_EDGE);
        }
        this._blurs = PASSES.map(() => shared.blur.copy());
        const content = new Content();
        content.lens = this;
        this.actor = new Clutter.Actor({name: 'computer-dive-glass', content, reactive: false});
        this.actor.set_pivot_point(0.5, 0.5);
    }

    /** @param {any} actor @param {any} node @param {any} context */
    paint(actor, node, context) {
        const target = context.get_framebuffer();
        const w = actor.width, h = actor.height;
        const box = boxOn(target, w, h);
        const extents = actor.get_transformed_extents();
        if (box.width < 1 || box.height < 1 || !extents.size.width || !this._blit(context, target, box, extents))
            return;
        const pipeline = this._pipeline, copy = this._copy;
        const frost = this.shape.frost;
        const blurred = frost > 0 ? this._blur() : copy;
        pipeline.set_layer_texture(0, copy.texture);
        pipeline.set_layer_texture(1, blurred.texture);
        const set = (/** @type {string} */ name, /** @type {number[]} */ ...values) => {
            const at = pipeline.get_uniform_location(name);
            if (values.length === 1)
                pipeline.set_uniform_1f(at, values[0]);
            else
                pipeline.set_uniform_float(at, values.length, 1, values);
        };
        const unit = this.shape.unit; // the actor's units for one of the window's
        const [halfW, halfH] = [this.shape.half[0] * unit, this.shape.half[1] * unit];
        const radius = Math.min(this.shape.radius * unit, halfW, halfH);
        const least = Math.min(halfW, halfH) / unit;
        set('u_uv0', (box.x - Math.floor(box.x)) / copy.width, (box.y - Math.floor(box.y)) / copy.height);
        set('u_uvk', box.width / w / copy.width, box.height / h / copy.height);
        set('u_box', w, h);
        set('u_half', halfW, halfH);
        set('u_shape', radius, Math.min(Math.max(11, least * 0.72), 24) * unit, Math.min(least * 0.82, 22) * unit, box.width / w);
        set('u_look', this.shape.tone, frost, actor.get_paint_opacity() / 255);
        const draw = Clutter.PipelineNode.new(pipeline);
        draw.add_texture_rectangle(new Clutter.ActorBox({x1: 0, y1: 0, x2: w, y2: h}), 0, 0, 1, 1);
        node.add_child(draw);
    }

    /** Brings the copy of what is behind up to date; false while there is nothing to show yet. */
    _blit(context, target, box, extents) {
        const left = Math.floor(box.x), top = Math.floor(box.y);
        const width = Math.ceil(box.x + box.width) - left, height = Math.ceil(box.y + box.height) - top;
        const from = `${left} ${top} ${width} ${height}`;
        if (!this._copy || this._copy.width !== width || this._copy.height !== height) {
            this._copy = canvas(this._shared.cogl, width, height);
            this._small = [];
            this._from = '';
        }
        // Only what the screen has drawn anew this time is sure to be what is behind, without our own glass or what lies on it.
        const region = context.get_redraw_clip();
        const m = MARGIN * extents.size.width / this.actor.width;
        // A rectangle of the stage, as much of it as is on the screen this is painted for: nothing outside is ever drawn.
        const view = global.stage.peek_stage_views().find((/** @type {any} */ v) => v.get_framebuffer() === target);
        const screen = new Mtk.Rectangle({x: 0, y: 0, width: global.stage.width, height: global.stage.height});
        view?.get_layout(screen);
        const onStage = (/** @type {number} */ x1, /** @type {number} */ y1, /** @type {number} */ x2, /** @type {number} */ y2) => {
            const [x, y] = [Math.max(x1, screen.x), Math.max(y1, screen.y)];
            return new Mtk.Rectangle({x, y, width: Math.max(0, Math.min(x2, screen.x + screen.width) - x), height: Math.max(0, Math.min(y2, screen.y + screen.height) - y)});
        };
        const {x: ex, y: ey} = extents.origin, {width: ew, height: eh} = extents.size;
        const whole = onStage(Math.floor(ex), Math.floor(ey), Math.ceil(ex + ew), Math.ceil(ey + eh));
        // The glass itself, without the room around it for its shadow: all that is ever looked through.
        const glass = onStage(Math.ceil(ex + m + 1), Math.ceil(ey + m + 1), Math.floor(ex + ew - m - 1), Math.floor(ey + eh - m - 1));
        if (!whole.width || !whole.height)
            return false;
        const covered = (/** @type {any} */ r) => !region || !r.width || !r.height || region.contains_rectangle(r) === Mtk.RegionOverlap.IN;
        const take = (x1, y1, x2, y2) => {
            const [a, b] = [Math.max(x1, left, 0), Math.max(y1, top, 0)];
            const [c, d] = [Math.min(x2, left + width, target.get_width()), Math.min(y2, top + height, target.get_height())];
            if (c > a && d > b)
                target.blit(this._copy.buffer, a, b, a - left, b - top, c - a, d - b);
        };
        if (covered(whole)) {
            take(left, top, left + width, top + height);
            this._settle(from);
            return true;
        }
        // The clip is in the stage's units. Its rectangles can't be read from here (Mtk.Region.get_rectangle crashes the
        // shell), so the box of the lens is halved and halved again where the clip covers only some of it.
        const kx = box.width / extents.size.width, ky = box.height / extents.size.height;
        const px = (/** @type {number} */ sx) => box.x + (sx - extents.origin.x) * kx;
        const py = (/** @type {number} */ sy) => box.y + (sy - extents.origin.y) * ky;
        const part = (/** @type {number} */ x, /** @type {number} */ y, /** @type {number} */ w, /** @type {number} */ h) => {
            const covered = region.contains_rectangle(new Mtk.Rectangle({x, y, width: w, height: h}));
            if (covered === Mtk.RegionOverlap.IN) {
                take(Math.ceil(px(x)), Math.ceil(py(y)), Math.floor(px(x + w)), Math.floor(py(y + h)));
            } else if (covered === Mtk.RegionOverlap.PART && (w > 6 || h > 6)) {
                const [a, b] = [Math.ceil(w / 2), Math.ceil(h / 2)];
                part(x, y, a, b);
                if (w > a)
                    part(x + a, y, w - a, b);
                if (h > b)
                    part(x, y + b, a, h - b);
                if (w > a && h > b)
                    part(x + a, y + b, w - a, h - b);
            }
        };
        part(whole.x, whole.y, whole.width, whole.height);
        // What bends into view from outside this part must be drawn too: once more, all of it, unless all the glass was drawn anyway.
        if (covered(glass))
            this._settle(from);
        else
            this._redraw();
        return this._from !== '';
    }

    _settle(from) {
        this._from = from;
        this._asked = 0;
    }

    _redraw() {
        // Never for ever: were it never drawn whole, this would go round at every frame.
        if (this._asked >= 8)
            return;
        this._asked++;
        this._again ||= GLib.idle_add(GLib.PRIORITY_HIGH, () => {
            this._again = 0;
            this.actor.queue_redraw();
            return GLib.SOURCE_REMOVE;
        });
    }

    /** A soft copy of the copy: made smaller, then blurred a few times over. */
    _blur() {
        const {cogl} = this._shared, {width, height} = this._copy;
        const w = Math.max(1, Math.round(width / SMALLER)), h = Math.max(1, Math.round(height / SMALLER));
        if (!this._small.length)
            this._small = [canvas(cogl, w, h), canvas(cogl, w, h)];
        let source = this._copy;
        const at = this._shared.blur.get_uniform_location('u_step');
        PASSES.forEach((far, i) => {
            const to = this._small[i % 2], pipeline = this._blurs[i];
            pipeline.set_layer_texture(0, source.texture);
            pipeline.set_layer_filters(0, Cogl.PipelineFilter.LINEAR, Cogl.PipelineFilter.LINEAR);
            pipeline.set_layer_wrap_mode(0, Cogl.PipelineWrapMode.CLAMP_TO_EDGE);
            pipeline.set_uniform_float(at, 2, 1, [far / w, far / h]);
            to.buffer.draw_textured_rectangle(pipeline, 0, 0, w, h, 0, 0, 1, 1);
            // At once: the passes go to and fro between two, which Cogl may not have waiting on each other.
            to.buffer.flush();
            source = to;
        });
        return source;
    }

    // Gone from the page: it fades where it is rather than blinking out.
    fade() {
        this.actor.ease({opacity: 0, duration: 160, mode: Clutter.AnimationMode.EASE_IN_QUAD, onStopped: () => this.destroy()});
    }

    destroy() {
        if (this._gone)
            return;
        this._gone = true;
        if (this._again)
            GLib.source_remove(this._again);
        this.actor.destroy();
        this._copy = null;
        this._small = [];
    }
}

/** The lenses that go under one of our windows. */
class Pane {
    /** @type {Map<string, Lens>} */
    lenses = new Map();
    /** @type {any} */
    window = null;
    /** @type {[any, number][]} */
    _signals = [];
    width = 0;
    _gone = 0;

    /** @param {string} title @param {string} owner the bus name that asked for them */
    constructor(title, owner) {
        this.title = title;
        this.owner = owner;
    }

    /** @param {any} shared @param {number} width of the window, in its own units @param {Shape[]} shapes */
    set(shared, width, shapes) {
        this.width = width;
        const kept = new Map();
        for (const {id, x, y, w, h, radius, tone} of shapes) {
            const shape = {radius, tone, frost: tone ? 1 : 0, half: [w / 2, h / 2], unit: 1};
            let lens = this.lenses.get(id);
            if (lens) {
                this.lenses.delete(id);
                lens.shape = shape;
            } else {
                lens = new Lens(shared, shape);
                // It unfolds as the page's own things do. The bead has its own way of coming (pose).
                if (tone) {
                    lens.actor.set({scale_x: 0.9, scale_y: 0.9, opacity: 0});
                    lens.actor.ease({scale_x: 1, scale_y: 1, opacity: 255, duration: 180, mode: Clutter.AnimationMode.EASE_OUT_CUBIC});
                }
            }
            lens.at = [x, y, w, h];
            kept.set(id, lens);
        }
        this.lenses.forEach(lens => lens.fade());
        this.lenses = kept;
        this.follow();
    }

    /** Finds its window, if it has a new one, and puts the lenses under it. */
    follow() {
        // The newest of that name: one that is on its way out is still listed for a moment.
        const found = global.get_window_actors().findLast((/** @type {any} */ a) =>
            a.meta_window?.get_title() === this.title && OURS.test(a.meta_window.get_wm_class() ?? '')) ?? null;
        if (found !== this.window) {
            this._leave();
            this.window = found;
            if (found) {
                const meta = found.meta_window;
                this._signals = [
                    ...['position-changed', 'size-changed'].map(what => [meta, meta.connect(what, () => this.place())]),
                    ...['position', 'size', 'visible'].map(what => [found, found.connect(`notify::${what}`, () => this.place())]),
                    [found, found.connect('destroy', () => {
                        this.window = null;
                        this._signals = [];
                        this._orphan();
                    })],
                ];
            }
        }
        this.place();
    }

    place() {
        const window = this.window;
        // While it is between two windows (typing swaps the bead's) the glass stays where it was.
        if (!window || !this.width)
            return;
        const parent = window.get_parent(), factor = window.width / this.width;
        this.lenses.forEach(lens => {
            const [x, y] = lens.at, [w, h] = lens.at.slice(2);
            const actor = lens.actor;
            if (actor.get_parent() !== parent) {
                actor.get_parent()?.remove_child(actor);
                parent?.insert_child_below(actor, window);
            } else if (parent) {
                const children = parent.get_children();
                if (children.indexOf(actor) > children.indexOf(window))
                    parent.set_child_below_sibling(actor, window);
            }
            lens.shape.unit = factor;
            actor.set_position(window.x + (x - MARGIN) * factor, window.y + (y - MARGIN) * factor);
            actor.set_size((w + 2 * MARGIN) * factor, (h + 2 * MARGIN) * factor);
            actor.visible = window.visible;
        });
    }

    // A window that goes takes its glass with it, unless another takes its place at once, as when typing swaps the bead's.
    _orphan() {
        this._gone ||= GLib.timeout_add(GLib.PRIORITY_DEFAULT, 250, () => {
            this._gone = 0;
            this.follow();
            if (!this.window)
                this.lenses.forEach(lens => (lens.actor.visible = false));
            return GLib.SOURCE_REMOVE;
        });
    }

    _leave() {
        this._signals.forEach(([from, id]) => from.disconnect(id));
        this._signals = [];
        this.window = null;
    }

    destroy() {
        if (this._gone)
            GLib.source_remove(this._gone);
        this._leave();
        this.lenses.forEach(lens => lens.destroy());
        this.lenses.clear();
    }
}

export class Glass {
    /** @type {Map<string, Pane>} */
    _panes = new Map();
    /** @type {any} */
    _shared = null;
    _pending = 0;
    /** @type {number[]} */
    _signals = [];

    constructor() {
        this._signals = [global.display.connect('window-created', () => this._later()), global.display.connect('restacked', () => this._later())];
    }

    _later() {
        if (this._pending || !this._panes.size)
            return;
        // A new window has its title and its actor a moment later.
        this._pending = GLib.timeout_add(GLib.PRIORITY_DEFAULT, 10, () => {
            this._pending = 0;
            this._panes.forEach(pane => pane.follow());
            return GLib.SOURCE_REMOVE;
        });
    }

    /**
     * The lenses under the caller's window of this name, in place of those it had. `width` is the window's own width, in the
     * units that `lenses` is given in: JSON [[id, x, y, w, h, radius, "clear" | "light" | "dark"], …]. False while there is no
     * such window yet.
     * @param {string} owner @param {string} name @param {number} width @param {string} lenses
     */
    set(owner, name, width, lenses) {
        if (!['bead', 'answer', 'overlay'].includes(name) || !(width > 0))
            return false;
        const shapes = JSON.parse(lenses).slice(0, 24).map(([id, x, y, w, h, radius, tone]) => ({
            id: String(id), x: Number(x), y: Number(y), w: Number(w), h: Number(h), radius: Number(radius),
            tone: TONES[/** @type {'clear'} */ (tone)] ?? 0,
        })).filter(s => [s.x, s.y, s.w, s.h, s.radius].every(Number.isFinite) && s.w > 0 && s.h > 0);
        let pane = this._panes.get(name);
        if (!shapes.length && !pane)
            return true;
        this._shared ??= this._make();
        if (!pane) {
            pane = new Pane(`Computer Dive ${name}`, owner);
            this._panes.set(name, pane);
        }
        pane.owner = owner;
        pane.set(this._shared, width, shapes);
        return !!pane.window;
    }

    _make() {
        const cogl = global.stage.get_context().get_backend().get_cogl_context();
        return {cogl, pipeline: pipelineOf(GLASS, cogl), blur: pipelineOf(BLUR, cogl)};
    }

    /**
     * The bead moves as its page moves it: under the pointer, as it is dragged, as it comes and goes.
     * @param {string} pose @param {number} from how far above (or, above zero, below) it comes from
     */
    pose(pose, from) {
        const actor = this._panes.get('bead')?.lenses.get('orb')?.actor;
        if (!actor)
            return;
        const scale = {hover: 1.05, press: 0.93, drag: 1.08}[pose] ?? 1;
        const to = {scale_x: scale, scale_y: scale, translation_y: 0, opacity: 255};
        actor.remove_all_transitions();
        if (pose === 'arrive') {
            actor.set({scale_x: 0.4, scale_y: 0.4, translation_y: from, opacity: 0});
            actor.ease({...to, duration: 420, mode: Clutter.AnimationMode.EASE_OUT_BACK});
        } else if (pose === 'leave') {
            actor.ease({scale_x: 0.4, scale_y: 0.4, translation_y: from, opacity: 0, duration: 200, mode: Clutter.AnimationMode.EASE_IN_QUAD});
        } else {
            actor.ease({...to, duration: pose === 'press' ? 70 : 220, mode: Clutter.AnimationMode.EASE_OUT_BACK});
        }
    }

    /** @param {string} owner is gone */
    drop(owner) {
        this._panes.forEach((pane, name) => {
            if (pane.owner === owner) {
                pane.destroy();
                this._panes.delete(name);
            }
        });
    }

    destroy() {
        if (this._pending)
            GLib.source_remove(this._pending);
        this._signals.forEach(id => global.display.disconnect(id));
        this._panes.forEach(pane => pane.destroy());
        this._panes.clear();
        this._shared = null;
    }
}
