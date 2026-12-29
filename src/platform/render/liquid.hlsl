// Input and output bindings correspond to Pipeline::draw. All distances
// except those in tile-local space are in physical screen pixels.
Texture2D<float4> background : register(t0);
Texture2D<float4> icons : register(t1);
Texture2D<uint> tileCenters : register(t2);
SamplerState linearClamp : register(s0);
RWTexture2D<uint> surface : register(u0);

cbuffer Frame : register(b0) {
    float2 resolution;
    float2 cursor;
    float progress;
    float scale;
    float strength;
    float padding;
};

float roundedDistance(float2 position, float2 halfSize, float radius) {
    float2 delta = abs(position) - halfSize + radius;
    return length(max(delta, 0)) + min(max(delta.x, delta.y), 0) - radius;
}

float2 distanceGradient(float2 position, float2 halfSize, float radius, float distance, float stepSize) {
    float right = roundedDistance(position + float2(stepSize, 0), halfSize, radius);
    float below = roundedDistance(position + float2(0, stepSize), halfSize, radius);
    return (float2(right, below) - distance) / stepSize;
}

float3 sampleScene(float2 pixel) {
    return background.SampleLevel(linearClamp, pixel / resolution, 0).rgb;
}

// Eight taps on a golden-angle spiral plus the center sample.
float3 frost(float2 pixel, float radius) {
    float3 color = sampleScene(pixel) * 0.2;
    [unroll] for (int i = 0; i < 8; ++i) {
        float angle = i * 2.399963;
        float2 direction = float2(cos(angle), sin(angle));
        color += 0.1 * sampleScene(pixel + direction * radius * sqrt((i + 0.5) / 8));
    }
    return color;
}

struct Sheet {
    float edge;
    float2 samplePoint;
    float4 tint;
};

// Pin the upper-right corner, allowing the two moving edges to ripple.
Sheet expandSheet(float2 pixel) {
    // At rest the desktop compositor supplies live pixels between tiles.
    // The icon layer already has alpha 1/255 for hit testing on blank space.
    if (progress >= 1) {
        Sheet clearSheet = (Sheet)0;
        clearSheet.edge = -1;
        clearSheet.samplePoint = pixel;
        return clearSheet;
    }
    float2 size = max(1, resolution * float2(progress, progress * (0.89 + 0.11 * progress)));
    float2 local = pixel - float2(resolution.x - size.x * 0.5, size.y * 0.5);
    float wave = sin(progress * 3.14159);
    float radius = min(size.x, size.y) * 0.27 * (1 - progress);
    radius *= saturate(1 - local.x / size.x * 2) * saturate(1 + local.y / size.y * 2);
    float2 warp = wave * scale * float2(
        14 * sin(pixel.y / (86 * scale) + progress * 7),
        10 * sin(pixel.x / (111 * scale) - progress * 6));
    local += warp * saturate(float2(resolution.x - pixel.x, pixel.y) / (scale * 90));

    Sheet sheet = (Sheet)0;
    sheet.edge = roundedDistance(local, size * 0.5, radius);
    if (sheet.edge >= 0.5) return sheet;
    float2 normal = distanceGradient(local, size * 0.5, radius, sheet.edge, 1);
    float depth = saturate(1 + sheet.edge / (scale * 36));
    float transition = 1 - smoothstep(0.82, 1, progress);
    sheet.samplePoint = pixel - normal * scale * depth * depth * (10 + wave * 24) * transition;
    float3 color = frost(sheet.samplePoint, scale * (5 + wave * 6));
    float rim = exp(-abs(sheet.edge) / (1.5 * scale));
    sheet.tint.rgb = lerp(color, float3(0.82, 0.92, 1), 0.055 + rim * 0.58 + depth * depth * 0.12);
    sheet.tint.a = transition * saturate(0.34 * strength + 0.54 * depth);
    return sheet;
}

float3 refractTile(float2 base, float2 local, float2 normal, float lens, float hover) {
    float2 shift = normal * (lens * lens * 10 + hover * 1.6) * scale;
    float2 uv = base - shift - local * scale * 0.085;
    float3 glass = frost(uv, scale * (3 + 4 * (1 - lens)));
    // Slightly separate red and blue at the curved rim.
    glass.r = lerp(glass.r, sampleScene(uv - shift * 0.09).r, 0.65);
    glass.b = lerp(glass.b, sampleScene(uv + shift * 0.09).b, 0.65);
    return glass;
}

float4 shadeTile(Sheet sheet, float2 pixel, float2 center) {
    float2 local = (pixel - center) / scale;
    float hover = saturate(1 - length((cursor - center) / scale) / 105);
    float side = 28 + hover * 1.3;
    float radius = side * 0.33 + 0.5;
    float edge = roundedDistance(local, side.xx, radius);
    if (edge * scale >= 0.5 && progress >= 1) return sheet.tint;
    float2 normal = distanceGradient(local, side.xx, radius, edge, 0.1);
    normal /= max(0.0001, length(normal));
    float lens = saturate(1 + edge / 10);
    float3 glass = refractTile(sheet.samplePoint, local, normal, lens, hover);

    float2 light = normalize(float2(-0.68, -0.95) + clamp((cursor - center) / resolution, -0.55, 0.55));
    float shine = pow(abs(dot(normal, light)), 4);
    float gloss = exp(-abs(edge + 0.95) * 1.4) * (0.25 + 0.7 * shine);
    float gleam = pow(saturate(1 - length((pixel - cursor) / (scale * 110))), 2);
    float3 coat = lerp(glass, float3(0.85, 0.94, 1), 0.16 - 0.003 * local.y + 0.2 * gleam);
    coat *= 1 - 0.19 * exp(-abs(edge + 3) * 0.64);
    coat = lerp(coat, 1, saturate(gloss + shine * 0.22 * lens + gleam * 0.15));
    float4 under = sheet.tint;
    under.rgb *= 1 - 0.23 * exp(-abs(edge - 2) * 0.42);
    return lerp(under, float4(coat, saturate(0.87 * strength)), saturate(0.5 - edge * scale));
}

uint packBGRA(float4 color) {
    uint4 bytes = uint4(saturate(color) * 255 + 0.5);
    return bytes.b | (bytes.g << 8) | (bytes.r << 16) | (bytes.a << 24);
}

[numthreads(16, 16, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    if (any(id.xy >= uint2(resolution))) return;
    uint key = tileCenters.Load(int3(id.xy / 4, 0));
    float4 foreground = icons.Load(int3(id.xy, 0));
    if (progress >= 1 && key == 0) {
        surface[id.xy] = packBGRA(foreground);
        return;
    }
    float2 pixel = id.xy + 0.5;
    Sheet sheet = expandSheet(pixel);
    if (sheet.edge >= 0.5 || progress <= 0) {
        surface[id.xy] = 0;
        return;
    }
    float4 glass = sheet.tint;
    if (key != 0) {
        float2 center = float2(key & 65535, key >> 16);
        glass = shadeTile(sheet, pixel, center);
    }

    // Composite premultiplied icons last to keep text free of optical distortion.
    foreground *= lerp(smoothstep(0, 24 * scale, -sheet.edge), 1, smoothstep(0.90, 1, progress));
    glass.rgb *= glass.a;
    float4 result = foreground + (1 - foreground.a) * glass;
    surface[id.xy] = packBGRA(result * saturate(0.5 - sheet.edge));
}