// Verre en direct : `copy` assemble ce qui est derrière la fenêtre, `glass` le réfracte.
cbuffer Params : register(b0) {
    float4 dst; // rectangle dessiné, en pixels
    float4 uvs; // zone lue dans la texture
    float4 target;     // taille de la cible, nombre de plaques, thème sombre
    float4 look;       // déformation, flou, irisation, épaisseur du bord
    float4 tone;// saturation, luminosité, loupe, confort de lecture
    float4 more;// échelle de l'écran
    float4 lens[32];   // [2i] = x, y, largeur, hauteur ; [2i+1].x = rayon
};
Texture2D tex : register(t0);
SamplerState smp : register(s0);

struct V { float4 pos : SV_Position; float2 uv : TEXCOORD0; };

V vs(uint id : SV_VertexID) {
    float2 c = float2(id & 1, id >> 1);
    float2 p = lerp(dst.xy, dst.zw, c) / target.xy;
    V o;
    o.pos = float4(p.x * 2 - 1, 1 - p.y * 2, 0, 1);
    o.uv = lerp(uvs.xy, uvs.zw, c);
    return o;
}

float4 copy(V i) : SV_Target { return tex.Sample(smp, i.uv); }

#define Z max(look.w, 1)

float sdf(float2 p, float2 h, float r) {
    float2 q = abs(p) - h + r;
    return min(max(q.x, q.y), 0) + length(max(q, 0)) - r;
}
float height(float2 p, float2 h, float r) {
    float d = clamp(-sdf(p, h, r), 0, Z);
    return sqrt(d * (2 * Z - d));
}
// Verre biconvexe, même calcul que le « Regular Glass » de liquid-glass.ybouane.com.
float2 refraction(float2 p, float2 h, float r) {
    float t = smoothstep(0, 1, saturate(-sdf(p, h, r) / Z));
    // Loupe : grossissement vers le centre, borné sur les très grandes surfaces.
    if (tone.z > 0.5)
        return -p * look.x * t * 0.35 * min(1, 300 * more.x / max(h.x, h.y));
    float2 g = float2(
        height(p + float2(2, 0), h, r) - height(p - float2(2, 0), h, r),
        height(p + float2(0, 2), h, r) - height(p - float2(0, 2), h, r)) / 4;
    float bend = (1.0 / 3.0) * (2 + 0.5 * height(p, h, r) / Z) * look.x * 30 * more.x;
    return g * bend - p / h * t * look.x * 4 * more.x;
}

float3 blurred(float2 p, float radius) {
    float lod = max(log2(radius * 0.6), 0);
    float3 sum = 0;
    [unroll] for (int k = 0; k < 12; k++) {
        float a = k * 2.39996323;
        float2 o = float2(cos(a), sin(a)) * sqrt((k + 0.5) / 12.0) * radius;
        sum += tex.SampleLevel(smp, (p + o) / target.xy, lod).rgb;
    }
    return sum / 12;
}

float4 glass(V i) : SV_Target {
    float2 p = i.pos.xy, q = p;
    float radius = 5;
    bool inside = false;
    // De la plaque du dessus vers celle du dessous.
    [loop] for (int k = (int)target.z - 1; k >= 0; k--) {
        float2 h = lens[2 * k].zw / 2;
        float2 c = q - lens[2 * k].xy - h;
        float r = min(lens[2 * k + 1].x, min(h.x, h.y));
        float d = sdf(c, h, r);
        if (d < 0) {
     q += refraction(c, h, r);
            // Net au bord, où l'on voit la déformation ; doux au centre, où l'on lit.
     float soft = look.y + lerp(1, 16 * tone.w, saturate(-d / Z)) * more.x;
     radius = inside ? min(radius, soft) : soft;
     inside = true;
 }
    }
    float2 off = q - p;
    float3 color;
    [branch] if (dot(off, off) > 25) {
        color = float3(
            blurred(p + off * (1 - look.z), radius).r,
     blurred(q, radius).g,
     blurred(p + off * (1 + look.z), radius).b);
    } else {
 color = blurred(q, radius);
    }
    // Limite les extrêmes qui gêneraient le texte : clairs en thème sombre, sombres en thème clair.
    if (inside) {
 float grey = dot(color, float3(0.2126, 0.7152, 0.0722));
        color = saturate(lerp(grey, color, 1 + tone.x) + tone.y);
 float k = 1.33 * tone.w;
        color = target.w > 0.5 ? color / (1 + k * color) : 1 - (1 - color) / (1 + k * (1 - color));
    }
    return float4(color, 1);
}
