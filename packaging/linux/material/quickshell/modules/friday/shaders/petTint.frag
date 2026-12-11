#version 440
// FRIDAY Material: the desktop pet's touch of the theme's accent (switch pet-tint). A plain
// colorization (keep the sprite's brightness, lean its colour toward the accent by `amount`),
// in a shader of a few lines: QtQuick.Effects' MultiEffect does the same with a large
// shader whose software-renderer build cost about 80 MB. New in FRIDAY Material.
// Build: /usr/lib/qt6/bin/qsb --qt6 -o petTint.frag.qsb petTint.frag

layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 fragColor;

layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    vec4 tint;
    float amount;
};
layout(binding = 1) uniform sampler2D source;

void main() {
    vec4 c = texture(source, qt_TexCoord0);   // premultiplied
    vec3 w = vec3(0.299, 0.587, 0.114);
    vec3 rgb = c.a > 0.0 ? c.rgb / c.a : vec3(0.0);
    float lum = dot(rgb, w);
    vec3 target = clamp(tint.rgb * (lum / max(dot(tint.rgb, w), 0.05)), 0.0, 1.0);
    rgb = mix(rgb, target, amount);
    fragColor = vec4(rgb * c.a, c.a) * qt_Opacity;
}
