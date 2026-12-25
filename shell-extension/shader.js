// The glass itself, as two fragment shaders. The optics (a rounded bevel that bends what lies behind, colours that bend a
// little differently, an edge that catches more light the flatter it is seen, and a highlight towards the light and one
// opposite) follow Liquid Glass Studio by Charles Yin, https://github.com/iyinchao/liquid-glass-studio:
//
//   MIT License. Copyright (c) 2024 Charles Yin. Permission is hereby granted, free of charge, to any person obtaining a copy
//   of this software and associated documentation files (the "Software"), to deal in the Software without restriction,
//   including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies
//   of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:
//   The above copyright notice and this permission notice shall be included in all copies or substantial portions of the
//   Software. THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO
//   THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR
//   COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR
//   OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.

export const GLASS = {
    declarations: `
uniform vec2 u_uv0;     // where the actor's corner lies in the copy of what is behind
uniform vec2 u_uvk;     // of that copy, for each of the actor's units
uniform vec2 u_box;     // the actor's size
uniform vec2 u_half;    // half the size of the glass in its middle
uniform vec4 u_shape;   // corner radius, depth of the bevel, how far it bends light, pixels for each unit
uniform vec3 u_look;    // tone (0 clear, 1 for dark text, 2 for light text), frost, how much of it shows
uniform vec2 u_used;    // the copy is larger than what was copied into it: this much of it
uniform vec2 u_max;     // and the furthest point of that which may be looked at

// How far p is outside the glass, and the way out from there.
float edgeOf(vec2 p, out vec2 n) {
    vec2 q = abs(p) - u_half + u_shape.x;
    vec2 m = max(q, 0.0);
    float corner = length(m);
    vec2 side = corner > 0.0 ? m / max(corner, 1e-4) : (q.x > q.y ? vec2(1.0, 0.0) : vec2(0.0, 1.0));
    n = side * vec2(p.x < 0.0 ? -1.0 : 1.0, p.y < 0.0 ? -1.0 : 1.0);
    return corner + min(max(q.x, q.y), 0.0) - u_shape.x;
}

// What lies behind, at p from the middle.
vec3 behind(vec2 p) {
    vec2 uv = min(u_uv0 + (p + u_box * 0.5) * u_uvk, u_max);
    vec3 sharp = texture2D(cogl_sampler0, uv).rgb;
    // The soft copy holds just what was copied, over all of itself.
    return u_look.y > 0.0 ? mix(sharp, texture2D(cogl_sampler1, uv / u_used).rgb, u_look.y) : sharp;
}

// How far light that leaves the bevel at this depth has been bent aside, as a part of the most. A strict bevel by
// Snell's law bends only its last few pixels, too few to see at this size; this falls off more gently.
float bent(float depth) {
    float x = clamp(1.0 - depth / u_shape.y, 0.0, 1.0);
    return pow(x, 2.3);
}

vec3 seen(vec2 p, vec2 n, float depth) {
    float aside = bent(depth) * u_shape.z;
    if (aside <= 0.01)
        return behind(p);
    // Red is bent a little more than green, blue a little less.
    return vec3(behind(p - n * aside * 1.045).r, behind(p - n * aside).g, behind(p - n * aside * 0.955).b);
}
`,
    code: `
vec2 p = cogl_tex_coord0_in.st * u_box - u_box * 0.5;
vec2 n;
float sdf = edgeOf(p, n);
float px = u_shape.w;
float inside = clamp(0.5 - sdf * px, 0.0, 1.0);

// Its shadow, a little below it, faint and wide.
vec2 lower;
float under = edgeOf(p - vec2(0.0, u_half.y * 0.12 + 1.0), lower);
float shade = (0.11 * exp(-pow(max(under, 0.0) / 8.0, 2.0)) + 0.07 * exp(-pow(max(sdf, 0.0) / 1.6, 2.0))) * (1.0 - inside);

vec3 colour = vec3(0.0);
if (inside > 0.0) {
    float depth = max(-sdf, 0.0);
    // Where it bends the most, several points of what is behind meet in one of ours.
    if (depth < u_shape.y) {
        float step = 0.33 / px;
        colour = (seen(p - n * step, n, depth + step) + seen(p, n, depth) + seen(p + n * step, n, max(depth - step, 0.0))) / 3.0;
    } else {
        colour = behind(p);
    }
    if (u_look.x > 0.5) {
        // Behind text: toned down as much as it takes to read on it, more where what is behind would get in the way. Only at the rim: further in,
        // the page's own ground does that, which is there with the words (ui/web/answer.css, tokens.css).
        float light = dot(colour, vec3(0.299, 0.587, 0.114));
        float rim = 1.0 - smoothstep(2.0, 4.0, depth);
        colour = u_look.x < 1.5 ? mix(colour, vec3(0.98, 0.99, 1.0), mix(0.8, 0.4, light) * rim)
                                : mix(colour, vec3(0.055, 0.063, 0.082), mix(0.5, 0.78, light) * rim);
    }
    // Two lights, from the upper left and from the lower right. n points out of the glass, y down.
    float facing = dot(n, normalize(vec2(-0.6, -0.8)));
    float key = pow(max(facing, 0.0), 2.0), fill = pow(max(-facing, 0.0), 2.0);
    // The edge, seen flat, mirrors more of the light around it: a thin bright band.
    float band = pow(clamp(1.2 - depth * 0.42, 0.0, 1.0), 4.0);
    float glare = clamp(band * (0.16 + 0.95 * key + 0.7 * fill), 0.0, 1.0);
    colour = mix(colour, min(colour * 1.35 + 0.42, vec3(1.0)), glare);
    // And a soft glow further in on the lit sides, so that it reads as something round.
    float curve = clamp(1.0 - depth / (u_shape.y * 0.9), 0.0, 1.0);
    colour += curve * curve * (0.07 * key + 0.05 * fill);
    // A fine dark line at the very edge where no light catches it, so it shows on white.
    float line = clamp(1.0 - depth * px * 0.55, 0.0, 1.0);
    colour *= 1.0 - line * 0.26 * (1.0 - clamp(key + fill, 0.0, 1.0));
    colour *= 1.0 - curve * curve * curve * 0.06 * (1.0 - clamp(key + fill, 0.0, 1.0));
}
float alpha = inside + shade;
cogl_color_out = vec4(colour * inside + vec3(0.02, 0.03, 0.07) * shade, alpha) * u_look.z;
`,
};

// One pass of a blur after Kawase: four points around each, which the next pass takes further apart.
export const BLUR = {
    declarations: 'uniform vec2 u_step;\nuniform vec2 u_max;',
    code: `
vec2 uv = cogl_tex_coord0_in.st;
vec4 sum = texture2D(cogl_sampler0, min(uv + u_step, u_max)) + texture2D(cogl_sampler0, min(uv - u_step, u_max))
    + texture2D(cogl_sampler0, min(uv + vec2(u_step.x, -u_step.y), u_max)) + texture2D(cogl_sampler0, min(uv - vec2(u_step.x, -u_step.y), u_max));
cogl_color_out = sum * 0.25;
`,
};
