#version 330
in vec2 texcoord;
uniform sampler2D tex;
vec4 default_post_processing(vec4 c);
ivec2 window_size = textureSize(tex, 0);

vec4 window_shader() {
    vec4 c = texelFetch(tex, ivec2(texcoord), 0);
    c = default_post_processing(c);
    float time = c.w;
    
    if (time < 0.01) return vec4(0);
    if (time > 0.99) return c;
    
    // ===== EFFECT 1: CHROMATIC SLIDE (DEFAULT) =====
    // RGB channels slide in/out at different speeds
//    vec2 offset = vec2((1.0 - time) * 5.0, 0);
//    float r = texelFetch(tex, ivec2(texcoord + offset * 0.5), 0).r;
//    float g = texelFetch(tex, ivec2(texcoord), 0).g;
//    float b = texelFetch(tex, ivec2(texcoord - offset * 0.5), 0).b;
//    c.rgb = vec3(r, g, b) * (0.3 + time * 0.7);
//    vec2 center = vec2(window_size) / 2.0;
//    float dist = length(texcoord - center) / length(vec2(window_size) / 2.0);
//    float vignette = 1.0 - ((1.0 - time) * dist * 0.4);
//    c.rgb *= vignette;
    
    // ===== EFFECT 2: MONOCHROME EXPLOSION =====
    // Black/white separation with rotation for monochrome setups
    float angle = (1.0 - time) * 3.14159;
    vec2 offset = vec2(cos(angle), sin(angle)) * (1.0 - time) * 150.0;
    
    // Get the full color at each offset position
    vec3 offset1 = texelFetch(tex, ivec2(texcoord + offset), 0).rgb;
    vec3 center_col = texelFetch(tex, ivec2(texcoord), 0).rgb;
    vec3 offset2 = texelFetch(tex, ivec2(texcoord - offset), 0).rgb;
    
    // Blend the three copies together
    c.rgb = (offset1 + center_col + offset2) / 3.0;
    c.rgb *= time; // Fade in effect
    
    // ===== EFFECT 3: SHATTER DISSOLVE =====
    // Window breaks into fragments
//    vec2 cell = floor(texcoord / 40.0);
//    float noise = fract(sin(dot(cell, vec2(12.9898, 78.233))) * 43758.5453);
//    float dissolve = step(noise, time);
//    vec2 offset = (1.0 - time) * vec2(noise - 0.5, fract(noise * 7.0) - 0.5) * 100.0;
//    c = texelFetch(tex, ivec2(texcoord + offset), 0);
//    c = default_post_processing(c);
//    c.a *= dissolve;
    
    // ===== EFFECT 4: MATRIX DIGITAL RAIN =====
    // Pixels drop down like Matrix code
//    float stripe = floor(texcoord.x / 20.0);
//    float noise = fract(sin(stripe * 12.9898) * 43758.5453);
//    float drop_speed = 200.0 + noise * 300.0;
//    float drop_pos = time * drop_speed;
//    float reveal = step(drop_pos, texcoord.y);
//    c.a *= reveal;
//    // Add green tint during transition
//    c.rgb = mix(c.rgb * vec3(0.2, 1.0, 0.3), c.rgb, time);
    
    // ===== EFFECT 5: HEAVY GLITCH CORRUPTION =====
    // Intense scanline glitches with color distortion
//    float glitch_line = floor(texcoord.y / 3.0);
//    float glitch_noise = fract(sin(glitch_line * 12.9898 + time * 10.0) * 43758.5453);
//    float glitch = step(0.7, glitch_noise) * (1.0 - time);
//    vec2 glitch_offset = vec2(glitch * (glitch_noise - 0.5) * 200.0, 0);
//    c = texelFetch(tex, ivec2(texcoord + glitch_offset), 0);
//    c = default_post_processing(c);
//    // Color channel shifting
//    if (glitch > 0.5) {
//        c.rgb = c.gbr; // Swap channels
//    }
    
    // ===== EFFECT 6: PORTAL VORTEX =====
    // Spiral warp into/out of existence
//    vec2 center = vec2(window_size) / 2.0;
//    vec2 delta = texcoord - center;
//    float dist = length(delta);
//    float angle = atan(delta.y, delta.x);
//    
//    float warp = (1.0 - time) * 5.0;
//    angle += warp * (1.0 - dist / length(vec2(window_size)));
//    
//    vec2 warped = center + vec2(cos(angle), sin(angle)) * dist;
//    c = texelFetch(tex, ivec2(warped), 0);
//    c = default_post_processing(c);
//    
//    // Radial blur effect
//    vec3 blur = vec3(0);
//    for(int i = 0; i < 5; i++) {
//        float offset = float(i) * (1.0 - time) * 10.0;
//        vec2 sample_pos = center + normalize(delta) * (dist - offset);
//        blur += texelFetch(tex, ivec2(sample_pos), 0).rgb;
//    }
//    c.rgb = mix(blur / 5.0, c.rgb, time);
    
    // ===== EFFECT 7: WAVE DISTORTION =====
    // Ripple effect across window
//    float wave = sin(texcoord.y / 30.0 + time * 10.0) * (1.0 - time) * 30.0;
//    vec2 distorted = texcoord + vec2(wave, 0);
//    c = texelFetch(tex, ivec2(distorted), 0);
//    c = default_post_processing(c);
    
    // ===== EFFECT 8: PIXELATE EXPLOSION =====
    // Exploding pixels with massive pixelation
//    float pixelSize = mix(1.0, 80.0, 1.0 - time);
//    vec2 pixelated = floor(texcoord / pixelSize) * pixelSize + pixelSize / 2.0;
//    c = texelFetch(tex, ivec2(pixelated), 0);
//    c = default_post_processing(c);
//    // Explode outward
//    vec2 center = vec2(window_size) / 2.0;
//    vec2 explode = (pixelated - center) * (1.0 - time) * 2.0;
//    c = texelFetch(tex, ivec2(texcoord + explode), 0);
//    c = default_post_processing(c);
    
    // ===== EFFECT 9: BURN AWAY =====
    // Fire-like dissolve from edges
//    vec2 center = vec2(window_size) / 2.0;
//    float dist = length(texcoord - center) / length(center);
//    float burn_threshold = time * 1.5 - 0.3;
//    float noise = fract(sin(dot(texcoord, vec2(12.9898, 78.233))) * 43758.5453);
//    float burn = smoothstep(burn_threshold - 0.1, burn_threshold + 0.1, dist + noise * 0.2);
//    c.rgb = mix(vec3(1.0, 0.3, 0.0), c.rgb, burn); // Orange glow
//    c.a *= burn;
    
    // Apply opacity from animation
    c.a *= time;
    
    return default_post_processing(c);
}
