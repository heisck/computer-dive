// Real glass under what Computer Dive shows. Only the compositor has what is behind our windows, so it draws the glass itself:
// a lens just below the window, for the bead and for every surface with text on it. Each lens keeps a copy of the part of the
// screen behind it, brings that up to date only where the screen is drawn anew, and shows it bent at its rim (shader.js), with
// what lies under a text frosted. Nothing runs while nothing behind it changes.
import Clutter from 'gi://Clutter';
import Cogl from 'gi://Cogl';
import GLib from 'gi://GLib';
import GObject from 'gi://GObject';
import Graphene from 'gi://Graphene';
import Meta from 'gi://Meta';
import Mtk from 'gi://Mtk';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

import {BLUR, GLASS} from './shader.js';

const OURS = /^computer-dive$/i;
const MARGIN = 20; // around a lens, for its shadow
const TONES = {clear: 0, light: 1, dark: 2};
const SMALLER = 3; // the blur works on a copy this many times smaller
const PASSES = [0.6, 1.5, 2.5, 3.0];
const STEP = 64; // copies are made this much at a time: a bubble that grows with its words needs no new one for each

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
    lens = /** @type {Lens} */ (/** @type {any} */ (null));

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
    left = 0;
    top = 0;
    used = [0, 0];
    _set = '';
    /** @type {any} */
    _blurred = null;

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
        if (box.width < 1 || box.height < 1 || !extents.size.width)
            return;
        const copy = this._blit(context, target, box, extents);
        if (!copy)
            return;
        const pipeline = this._pipeline;
        const frost = this.shape.frost;
        const blurred = frost > 0 ? this._blur() : copy;
        const unit = this.shape.unit; // the actor's units for one of the window's
        const [halfW, halfH] = [this.shape.half[0] * unit, this.shape.half[1] * unit];
        const radius = Math.min(this.shape.radius * unit, halfW, halfH);
        const least = Math.min(halfW, halfH) / unit;
        const values = [
            (box.x - this.left) / copy.width, (box.y - this.top) / copy.height,
            box.width / w / copy.width, box.height / h / copy.height,
            w, h, halfW, halfH,
            radius, Math.min(Math.max(11, least * 0.72), 24) * unit, Math.min(least * 0.82, 22) * unit, box.width / w,
            this.shape.tone, frost, actor.get_paint_opacity() / 255,
            this.used[0] / copy.width, this.used[1] / copy.height,
            (this.used[0] - 0.5) / copy.width, (this.used[1] - 0.5) / copy.height,
        ];
        const key = values.join();
        if (key !== this._set || blurred !== this._blurred) {
            this._set = key;
            this._blurred = blurred;
            pipeline.set_layer_texture(0, copy.texture);
            pipeline.set_layer_texture(1, blurred.texture);
            let i = 0;
            for (const [at, size] of this._shared.uniforms) {
                pipeline.set_uniform_float(at, size, 1, values.slice(i, i + size));
                i += size;
            }
        }
        const draw = Clutter.PipelineNode.new(pipeline);
        draw.add_texture_rectangle(new Clutter.ActorBox({x1: 0, y1: 0, x2: w, y2: h}), 0, 0, 1, 1);
        node.add_child(draw);
    }

    /**
     * Brings the copy of what is behind up to date; null while there is nothing to show yet. Only the glass itself is copied,
     * not the room around it for its shadow: nothing else is ever looked through. And in one go: this runs in every frame.
     */
    _blit(context, target, box, extents) {
        const view = this._shared.views.get(target) ?? this._shared.viewOf(target);
        const screen = view ?? {x: 0, y: 0, width: global.stage.width, height: global.stage.height};
        const {x: ex, y: ey} = extents.origin, {width: ew, height: eh} = extents.size;
        // A pixel of the stage in from its sides, so that what our page draws anew over it covers all of it.
        const m = MARGIN * ew / this.actor.width + 1;
        const x1 = Math.max(Math.ceil(ex + m), screen.x), y1 = Math.max(Math.ceil(ey + m), screen.y);
        const x2 = Math.min(Math.floor(ex + ew - m), screen.x + screen.width), y2 = Math.min(Math.floor(ey + eh - m), screen.y + screen.height);
        if (x2 <= x1 || y2 <= y1)
            return null;
        const kx = box.width / ew, ky = box.height / eh;
        const left = Math.max(0, Math.ceil(box.x + (x1 - ex) * kx)), top = Math.max(0, Math.ceil(box.y + (y1 - ey) * ky));
        const width = Math.min(target.get_width(), Math.floor(box.x + (x2 - ex) * kx)) - left;
        const height = Math.min(target.get_height(), Math.floor(box.y + (y2 - ey) * ky)) - top;
        if (width < 1 || height < 1)
            return null;
        const from = `${left} ${top} ${width} ${height}`;
        const room = (/** @type {number} */ n) => Math.ceil(n / STEP) * STEP;
        if (!this._copy || this._copy.width !== room(width) || this._copy.height !== room(height)) {
            this._copy = canvas(this._shared.cogl, room(width), room(height));
            this._small = [];
            this._from = '';
        }
        this.used = [width, height];
        this.left = left;
        this.top = top;
        // Only what the screen has drawn anew this time is sure to be what is behind, without our own glass or what lies on it.
        const region = context.get_redraw_clip();
        const covered = region ? region.contains_rectangle(new Mtk.Rectangle({x: x1, y: y1, width: x2 - x1, height: y2 - y1})) : Mtk.RegionOverlap.IN;
        if (covered === Mtk.RegionOverlap.IN) {
            target.blit(this._copy.buffer, left, top, 0, 0, width, height);
            this._settle(from);
        } else if (covered === Mtk.RegionOverlap.PART || this._from !== from) {
            // Something under it changed in part, or it has moved: once more, with all of it drawn.
            this._redraw();
        }
        return this._from !== '' ? this._copy : null;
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
        const at = this._shared.blur.get_uniform_location('u_step'), max = this._shared.blur.get_uniform_location('u_max');
        PASSES.forEach((far, i) => {
            const to = this._small[i % 2], pipeline = this._blurs[i];
            pipeline.set_layer_texture(0, source.texture);
            pipeline.set_layer_filters(0, Cogl.PipelineFilter.LINEAR, Cogl.PipelineFilter.LINEAR);
            pipeline.set_layer_wrap_mode(0, Cogl.PipelineWrapMode.CLAMP_TO_EDGE);
            pipeline.set_uniform_float(at, 2, 1, [far / w, far / h]);
            // The first pass takes just what was copied, and spreads it over the whole of the small one.
            const [sx, sy] = i ? [1, 1] : [this.used[0] / source.width, this.used[1] / source.height];
            pipeline.set_uniform_float(max, 2, 1, i ? [1, 1] : [sx - 0.5 / source.width, sy - 0.5 / source.height]);
            to.buffer.draw_textured_rectangle(pipeline, 0, 0, w, h, 0, 0, sx, sy);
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
    _moved = 0;

    /** @param {string} title @param {string} owner the bus name that asked for them */
    constructor(title, owner) {
        this.title = title;
        this.owner = owner;
    }

    /** @param {any} shared @param {number} width of the window, in its own units @param {Shape[]} shapes */
    set(shared, width, shapes) {
        this.width = width;
        const kept = new Map(), fresh = [];
        for (const {id, x, y, w, h, radius, tone} of shapes) {
            const shape = {radius, tone, frost: tone ? 1 : 0, half: [w / 2, h / 2], unit: 1};
            let lens = this.lenses.get(id);
            if (lens) {
                this.lenses.delete(id);
                lens.shape = shape;
            } else {
                lens = new Lens(shared, shape);
                // It unfolds as the page's own things do. The bead has its own way of coming (pose).
                if (tone)
                    fresh.push(lens);
            }
            lens.at = [x, y, w, h];
            kept.set(id, lens);
        }
        this.lenses.forEach(lens => lens.fade());
        this.lenses = kept;
        this.follow();
        // Only once they are on the stage, or they don't move at all.
        for (const lens of this.window ? fresh : []) {
            lens.actor.set({scale_x: 0.9, scale_y: 0.9, opacity: 0});
            lens.actor.ease({scale_x: 1, scale_y: 1, opacity: 255, duration: 180, mode: Clutter.AnimationMode.EASE_OUT_CUBIC});
        }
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
                this._signals = /** @type {[any, number][]} */ ([
                    ...['position-changed', 'size-changed'].map(what => [meta, meta.connect(what, () => this.place())]),
                    // One of our override-redirect windows moves without its MetaWindow saying so: only its actor tells.
                    [found, found.connect('notify::visible', () => this.place())],
                    ...['notify::position', 'notify::size'].map(what => [found, found.connect(what, () => this._follows())]),
                    [found, found.connect('destroy', () => {
                        this.window = null;
                        this._signals = [];
                        this._orphan();
                    })],
                ]);
            }
        }
        this.place();
    }

    // Before the next frame is drawn: in the middle of laying one out, moving the glass is too late for it.
    _follows() {
        this._moved ||= global.compositor.get_laters().add(Meta.LaterType.BEFORE_REDRAW, () => {
            this._moved = 0;
            this.place();
            return GLib.SOURCE_REMOVE;
        });
    }

    place() {
        const window = this.window;
        // While it is between two windows (typing swaps the bead's) the glass stays where it was.
        if (!window || !this.width)
            return;
        // From the window, not its actor: that one is moved only later.
        const parent = window.get_parent(), rect = window.meta_window.get_buffer_rect(), factor = rect.width / this.width;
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
            actor.set_position(rect.x + (x - MARGIN) * factor, rect.y + (y - MARGIN) * factor);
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
        if (this._moved)
            global.compositor.get_laters().remove(this._moved);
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
    _monitors = 0;
    /** @type {number[]} */
    _signals = [];

    constructor() {
        this._signals = [global.display.connect('window-created', () => this._later()), global.display.connect('restacked', () => this._later())];
        this._monitors = Main.layoutManager.connect('monitors-changed', () => this._shared?.views.clear());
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
        const pipeline = pipelineOf(GLASS, cogl);
        /** Where each screen lies on the stage, by what it is painted into. @type {Map<any, any>} */
        const views = new Map();
        return {
            cogl, pipeline, blur: pipelineOf(BLUR, cogl), views,
            // In the order the values are given in (Lens.paint), each with how many numbers it takes.
            uniforms: [['u_uv0', 2], ['u_uvk', 2], ['u_box', 2], ['u_half', 2], ['u_shape', 4], ['u_look', 3], ['u_used', 2], ['u_max', 2]].map(
                ([name, size]) => [pipeline.get_uniform_location(name), size]),
            viewOf: (/** @type {any} */ framebuffer) => {
                const view = global.stage.peek_stage_views().find((/** @type {any} */ v) => v.get_framebuffer() === framebuffer);
                const layout = new Mtk.Rectangle();
                view?.get_layout(layout);
                const found = view ? {x: layout.x, y: layout.y, width: layout.width, height: layout.height} : null;
                // Not for ever: a screenshot is painted into a framebuffer of its own.
                if (views.size > 8)
                    views.clear();
                if (found)
                    views.set(framebuffer, found);
                return found;
            },
        };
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
        Main.layoutManager.disconnect(this._monitors);
        this._panes.forEach(pane => pane.destroy());
        this._panes.clear();
        this._shared = null;
    }
}
