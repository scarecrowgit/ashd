#version 330

in vec2 texcoord;
uniform sampler2D tex;

vec4 default_post_processing(vec4 c);

ivec2 window_size = textureSize(tex, 0);

vec4 window_shader() {
    vec4 c = texelFetch(tex, ivec2(texcoord), 0);
    c = default_post_processing(c);
    float time = c.w;

    // Normalize against target opacity (0.9) so t reaches 1.0 at full open
    const float TARGET_OPACITY = 0.9;
    float t = clamp(time / TARGET_OPACITY, 0.0, 1.0);

    if (t < 0.01) return vec4(0);
    if (t > 0.99) return c;

    // Chromatic aberration slide — RGB channels offset at different speeds
    vec2 offset = vec2((1.0 - t) * 5.0, 0);
    float r = texelFetch(tex, ivec2(texcoord + offset * 0.5), 0).r;
    float g = texelFetch(tex, ivec2(texcoord), 0).g;
    float b = texelFetch(tex, ivec2(texcoord - offset * 0.5), 0).b;
    c.rgb = vec3(r, g, b) * (0.3 + t * 0.7);

    // Vignette during transition
    vec2 center = vec2(window_size) / 2.0;
    float dist = length(texcoord - center) / length(vec2(window_size) / 2.0);
    c.rgb *= 1.0 - ((1.0 - t) * dist * 0.4);

    // Preserve actual alpha (handles blur compositing correctly)
    c.a = time;

    return default_post_processing(c);
}

// ===== UNUSED EFFECTS =====

// PIXEL DISSOLVE
//     float pixelSize = mix(1.0, 15.0, 1.0 - time);
//     vec2 pixelated = floor(texcoord / pixelSize) * pixelSize;
//     c = texelFetch(tex, ivec2(pixelated), 0);
//     c = default_post_processing(c);

// RADIAL WIPE
//     vec2 uv = texcoord - vec2(window_size) / 2.0;
//     float max_radius = length(vec2(window_size)) * 0.7;
//     float reveal = smoothstep(time * max_radius + 20.0, time * max_radius - 20.0, length(uv));
//     c.a *= reveal;

// GLITCH BARS
//     float bar = step(0.5, fract(texcoord.y / 40.0 + time * 5.0));
//     c.rgb = clamp(c.rgb + vec3(bar * (1.0 - time) * 0.2), 0.0, 1.0);

// ZOOM FADE
//     vec2 fromCenter = texcoord - vec2(window_size) / 2.0;
//     vec2 scaledCoord = vec2(window_size) / 2.0 + fromCenter / mix(0.95, 1.0, time);
//     c = default_post_processing(texelFetch(tex, ivec2(scaledCoord), 0));

// VERTICAL WIPE
//     c.a *= smoothstep(time * window_size.y - 30.0, time * window_size.y + 30.0, texcoord.y);
