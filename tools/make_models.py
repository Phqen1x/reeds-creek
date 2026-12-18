"""Generate Reed's Creek models with Blender (bpy) and export .glb files into assets/models.

Run: python3 tools/make_models.py [names...]   (needs `pip install bpy`)
Everything is built from code: primitives + bevel/subdivision, PBR materials and numpy-painted
textures. Blender +Y is a model's front, which becomes -Z (Bevy forward) after glTF export.
Machines sit on a 2m x 2m footprint: input side is +Z in Bevy (Blender -Y), output is -Z.
"""
import math, os, sys
import bpy, bmesh
import numpy as np

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT = os.path.join(ROOT, "assets", "models")
TEX = os.path.join(ROOT, "assets", "textures")
os.makedirs(OUT, exist_ok=True); os.makedirs(TEX, exist_ok=True)
RNG = np.random.default_rng(1799)
# Cartoon look: every colour is pushed brighter and more saturated than life.
TOON_SAT, TOON_VAL = 1.45, 1.12

def toon(c):
    import colorsys
    h, sa, v = colorsys.rgb_to_hsv(*c)
    return colorsys.hsv_to_rgb(h, min(1.0, sa * TOON_SAT), min(1.0, v * TOON_VAL))

def toon_arr(a):
    """Same boost for a HxWx3 texture."""
    grey = a.mean(axis=2, keepdims=True)
    return np.clip((grey + (a - grey) * TOON_SAT) * TOON_VAL, 0.0, 1.0)

# ---------- helpers ----------
def reset():
    bpy.ops.wm.read_factory_settings(use_empty=True)

def mat(name, color, rough=0.5, metal=0.0, emit=None, strength=0.0, alpha=1.0, image=None, emit_image=False):
    m = bpy.data.materials.new(name)
    m.use_nodes = True
    nt = m.node_tree
    p = nt.nodes.get("Principled BSDF")
    p.inputs["Base Color"].default_value = (*toon(color), 1)
    p.inputs["Roughness"].default_value = min(rough, 0.75)
    p.inputs["Metallic"].default_value = metal
    if emit is not None:
        p.inputs["Emission Color"].default_value = (*emit, 1)
        p.inputs["Emission Strength"].default_value = strength
    if image is not None:
        tex = nt.nodes.new("ShaderNodeTexImage"); tex.image = image
        nt.links.new(tex.outputs["Color"], p.inputs["Base Color"])
        if emit_image:
            nt.links.new(tex.outputs["Color"], p.inputs["Emission Color"])
            p.inputs["Emission Strength"].default_value = strength or 1.0
    if alpha < 1:
        p.inputs["Alpha"].default_value = alpha
        if hasattr(m, "surface_render_method"):
            m.surface_render_method = "BLENDED"
        elif hasattr(m, "blend_method"):
            m.blend_method = "BLEND"
    return m

def put(obj, m):
    obj.data.materials.clear(); obj.data.materials.append(m)
    return obj

def smooth(obj):
    for p in obj.data.polygons: p.use_smooth = True
    return obj

def bevel(obj, w=0.02, seg=3):
    md = obj.modifiers.new("bevel", "BEVEL"); md.width = w; md.segments = seg; md.limit_method = "ANGLE"
    return obj

def subsurf(obj, lv=2):
    md = obj.modifiers.new("sub", "SUBSURF"); md.levels = lv; md.render_levels = lv
    return smooth(obj)

def active():
    return bpy.context.active_object

def box(size, loc=(0, 0, 0), m=None, bev=0.02, rot=(0, 0, 0)):
    bpy.ops.mesh.primitive_cube_add(size=1, location=loc, rotation=rot)
    o = active(); o.scale = size; bpy.ops.object.transform_apply(scale=True)
    if bev: bevel(o, bev); smooth(o)
    if m: put(o, m)
    return o

def sphere(r, loc=(0, 0, 0), m=None, scale=(1, 1, 1), seg=32):
    bpy.ops.mesh.primitive_uv_sphere_add(radius=r, location=loc, segments=seg, ring_count=seg // 2)
    o = active(); o.scale = scale; bpy.ops.object.transform_apply(scale=True); smooth(o)
    if m: put(o, m)
    return o

def cyl(r, h, loc=(0, 0, 0), m=None, rot=(0, 0, 0), verts=32, bev=0.0):
    bpy.ops.mesh.primitive_cylinder_add(radius=r, depth=h, location=loc, rotation=rot, vertices=verts)
    o = active()
    if bev: bevel(o, bev)
    smooth(o)
    if m: put(o, m)
    return o

def cone(r1, r2, h, loc=(0, 0, 0), m=None, rot=(0, 0, 0), verts=32):
    bpy.ops.mesh.primitive_cone_add(radius1=r1, radius2=r2, depth=h, location=loc, rotation=rot, vertices=verts)
    o = active(); smooth(o)
    if m: put(o, m)
    return o

def text(s, size, loc, m, rot=(math.pi / 2, 0, 0), extrude=0.01):
    bpy.ops.object.text_add(location=loc, rotation=rot)
    o = active(); o.data.body = s; o.data.size = size; o.data.extrude = extrude
    o.data.align_x = "CENTER"; o.data.align_y = "CENTER"
    bpy.ops.object.convert(target="MESH")
    o = active(); put(o, m)
    return o

def tube(points, r, m):
    """A smooth tube through 3D points (legs, antennae, cables)."""
    cu = bpy.data.curves.new("tube", "CURVE"); cu.dimensions = "3D"
    sp = cu.splines.new("POLY"); sp.points.add(len(points) - 1)
    for i, p in enumerate(points): sp.points[i].co = (*p, 1)
    cu.bevel_depth = r; cu.bevel_resolution = 4; cu.use_fill_caps = True
    o = bpy.data.objects.new("tube", cu); bpy.context.collection.objects.link(o)
    bpy.context.view_layer.objects.active = o; o.select_set(True)
    bpy.ops.object.convert(target="MESH"); o = active(); smooth(o); put(o, m)
    return o

def save_img(name, arr):
    """arr: HxWx3 float 0..1 -> PNG on disk and a Blender image (packed into the glb on export)."""
    arr = toon_arr(arr)
    h, w, _ = arr.shape
    rgba = np.concatenate([arr, np.ones((h, w, 1))], axis=2)[::-1].astype(np.float32)
    img = bpy.data.images.new(name, w, h)
    img.pixels.foreach_set(rgba.ravel())
    path = os.path.join(TEX, name + ".png")
    img.filepath_raw = path; img.file_format = "PNG"; img.save()
    return img

def uv_box(obj, scale=1.0):
    """Cube-project UVs in world units so tiling textures keep their size."""
    me = obj.data; bm = bmesh.new(); bm.from_mesh(me)
    uv = bm.loops.layers.uv.verify()
    for f in bm.faces:
        n = f.normal
        ax = max(range(3), key=lambda i: abs(n[i]))
        for l in f.loops:
            co = obj.matrix_world @ l.vert.co
            u, v = [(co.y, co.z), (co.x, co.z), (co.x, co.y)][ax]
            l[uv].uv = (u * scale, v * scale)
    bm.to_mesh(me); bm.free()

def export(name):
    bpy.ops.object.select_all(action="SELECT")
    bpy.ops.export_scene.gltf(filepath=os.path.join(OUT, name + ".glb"), export_format="GLB",
                              use_selection=True, export_apply=True)
    print("exported", name)

# ---------- procedural textures ----------
def noise(h, w, octaves=5, seed=0):
    r = np.random.default_rng(seed); out = np.zeros((h, w))
    for o in range(octaves):
        s = 2 ** (o + 2)
        g = r.random((s + 1, s + 1))
        ys = np.linspace(0, s, h, endpoint=False); xs = np.linspace(0, s, w, endpoint=False)
        y0 = ys.astype(int); x0 = xs.astype(int); fy = (ys - y0)[:, None]; fx = (xs - x0)[None, :]
        fy = fy * fy * (3 - 2 * fy); fx = fx * fx * (3 - 2 * fx)
        a = g[y0][:, x0]; b = g[y0][:, x0 + 1]; c = g[y0 + 1][:, x0]; d = g[y0 + 1][:, x0 + 1]
        out += ((a * (1 - fx) + b * fx) * (1 - fy) + (c * (1 - fx) + d * fx) * fy) / (2 ** o)
    out -= out.min(); return out / out.max()


# ---------- textures ----------
_cache = {}
def once(name, fn):
    if name not in _cache:
        _cache[name] = fn()
    img = bpy.data.images.get(name)
    if img is None:  # images vanish on reset; reload from disk
        img = bpy.data.images.load(os.path.join(TEX, name + ".png"))
    return img

def tex_planks():
    h, w = 512, 512; a = np.zeros((h, w, 3)); plank = 64
    for i in range(h // plank):
        tone = 0.7 + 0.3 * RNG.random()
        grain = noise(plank, w, 5, 30 + i)
        streak = 0.5 + 0.5 * np.sin(np.linspace(0, 30 + 25 * RNG.random(), w))[None, :] * 0.35
        col = np.array([0.46, 0.31, 0.18]) * tone
        a[i * plank:(i + 1) * plank] = col * (0.75 + 0.3 * grain[..., None] * streak[..., None])
        a[i * plank:i * plank + 3] *= 0.45
        for _ in range(2):
            nx = RNG.integers(20, w - 20); ny = i * plank + RNG.integers(14, plank - 14)
            yy, xx = np.indices((h, w)); a[(xx - nx) ** 2 + (yy - ny) ** 2 < 9] *= 0.35  # nail heads
    return save_img("planks", np.clip(a, 0, 1))

def tex_brick():
    h, w = 512, 512; a = np.zeros((h, w, 3)) + np.array([0.55, 0.52, 0.47])
    n = noise(h, w, 5, 9)
    bh, bw = 32, 64
    for r in range(h // bh):
        off = (bw // 2) * (r % 2)
        for c in range(-1, w // bw + 1):
            x0 = c * bw + off; y0 = r * bh
            col = np.array([0.55, 0.22, 0.14]) * (0.75 + 0.4 * RNG.random())
            a[y0 + 3:y0 + bh - 2, max(0, x0 + 3):max(0, min(w, x0 + bw - 2))] = col
    a *= (0.8 + 0.35 * n[..., None])
    return save_img("brick", np.clip(a, 0, 1))

def tex_iron():
    n = noise(256, 256, 6, 4); rust = noise(256, 256, 3, 5) > 0.62
    a = np.stack([0.22 + 0.1 * n, 0.22 + 0.09 * n, 0.24 + 0.08 * n], 2)
    a[rust] = a[rust] * 0.5 + np.array([0.35, 0.16, 0.07])
    return save_img("iron", np.clip(a, 0, 1))

def tex_quartz():
    n = noise(256, 256, 5, 7); a = np.stack([0.88 + 0.1 * n, 0.87 + 0.1 * n, 0.84 + 0.1 * n], 2)
    yy, xx = np.indices((256, 256))
    for k in range(5):  # gold veins
        ph = RNG.random() * 6; f = 0.02 + RNG.random() * 0.04; y0 = RNG.integers(20, 236)
        vein = np.abs(yy - (y0 + 18 * np.sin(xx * f + ph))) < 2 + 2 * n
        a[vein] = [1.0, 0.75, 0.2]
    return save_img("quartz", np.clip(a, 0, 1))

def tex_sign(name, words, bg=(0.15, 0.1, 0.06), fg=(0.95, 0.85, 0.55)):
    """Painted board: letters are drawn as blocks by a tiny 5x7 font so no font file is needed."""
    FONT = {
        "A": "01110100011000111111100011000110001", "B": "11110100011000111110100011000111110",
        "C": "01111100001000010000100001000001111", "D": "11110100011000110001100011000111110",
        "E": "11111100001000011110100001000011111", "G": "01111100001000010111100011000101111",
        "H": "10001100011000111111100011000110001", "I": "11111001000010000100001000010011111",
        "K": "10001100101010011000101001001010001", "L": "10000100001000010000100001000011111",
        "M": "10001110111010110101100011000110001", "N": "10001110011010110011100011000110001",
        "O": "01110100011000110001100011000101110", "P": "11110100011000111110100001000010000",
        "R": "11110100011000111110101001001010001", "S": "01111100001000001110000010000111110",
        "T": "11111001000010000100001000010000100", "U": "10001100011000110001100011000101110",
        "W": "10001100011000110101101011101110001", "Y": "10001100010101000100001000010000100",
        "'": "00100001000000000000000000000000000", " ": "0" * 35, ".": "0" * 30 + "00100",
        "1": "00100011000010000100001000010001110", "8": "01110100011000101110100011000101110",
        "3": "11110000010000101110000010000111110", "9": "01110100011000101111000010000101110",
    }
    s = 6; h = 7 * s + 2 * s; w = max(64, len(words) * 6 * s + 2 * s)
    a = np.zeros((h, w, 3)) + np.array(bg) * (0.8 + 0.3 * noise(h, w, 4, 3)[..., None])
    x = s
    for ch in words.upper():
        g = FONT.get(ch, FONT[" "])
        for i, bit in enumerate(g):
            if bit == "1":
                r, c = divmod(i, 5); a[s + r * s:s + (r + 1) * s, x + c * s:x + (c + 1) * s] = fg
        x += 6 * s
    return save_img(name, np.clip(a, 0, 1))

def uv_fit(obj):
    """Stretch the whole image across each face (for signs)."""
    me = obj.data; bm = bmesh.new(); bm.from_mesh(me); uv = bm.loops.layers.uv.verify()
    for f in bm.faces:
        n = f.normal; ax = max(range(3), key=lambda i: abs(n[i]))
        pts = [[(l.vert.co.y, l.vert.co.z), (l.vert.co.x, l.vert.co.z), (l.vert.co.x, l.vert.co.y)][ax] for l in f.loops]
        us = [p[0] for p in pts]; vs = [p[1] for p in pts]
        flip = (ax == 1 and n[1] > 0) or (ax == 0 and n[0] < 0)
        for l, (u, v) in zip(f.loops, pts):
            uu = (u - min(us)) / (max(us) - min(us) + 1e-9); vv = (v - min(vs)) / (max(vs) - min(vs) + 1e-9)
            l[uv].uv = (1 - uu if flip else uu, vv)
    bm.to_mesh(me); bm.free()

def M():
    planks = once("planks", tex_planks); brick = once("brick", tex_brick); iron = once("iron", tex_iron)
    return dict(
        wood=mat("wood", (1, 1, 1), 0.8, image=planks),
        oak=mat("oak", (0.42, 0.28, 0.16), 0.75),
        darkwood=mat("darkwood", (0.24, 0.16, 0.1), 0.8),
        iron=mat("iron", (1, 1, 1), 0.55, 0.85, image=iron),
        brass=mat("brass", (0.85, 0.62, 0.28), 0.3, 1.0),
        copper=mat("copper", (0.85, 0.45, 0.28), 0.3, 1.0),
        brick=mat("brick", (1, 1, 1), 0.85, image=brick),
        rope=mat("rope", (0.65, 0.55, 0.38), 0.9),
        black=mat("black", (0.04, 0.04, 0.04), 0.6, 0.4),
        canvas=mat("canvas", (0.8, 0.76, 0.66), 0.9),
        gold=mat("gold", (1.0, 0.72, 0.22), 0.18, 0.98),
        water=mat("water", (0.25, 0.45, 0.55), 0.05, alpha=0.7),
        red=mat("paint_red", (0.55, 0.12, 0.08), 0.6),
        green=mat("paint_green", (0.15, 0.3, 0.18), 0.6),
    )

def wb(size, loc, m, rot=(0, 0, 0), bev=0.015):
    o = box(size, loc, m, bev, rot); uv_box(o, 0.5); return o

def plank_legs(m, w, d, h, inset=0.12, r=0.07):
    for sx in (-1, 1):
        for sy in (-1, 1):
            wb((r * 2, r * 2, h), (sx * (w / 2 - inset), sy * (d / 2 - inset), h / 2), m)

# ---------- diggers ----------
def dig_crew():
    reset(); m = M()
    # wooden derrick (A-frame) with a hand windlass and a hanging bucket
    for sx in (-1, 1):
        o = wb((0.14, 0.14, 3.4), (sx * 0.7, 0.3, 1.6), m["oak"], (0, sx * 0.22, 0))
    wb((1.8, 0.16, 0.16), (0, 0.3, 3.2), m["oak"])
    wb((0.14, 0.14, 3.0), (0, -0.6, 1.45), m["oak"], (-0.35, 0, 0))
    cyl(0.18, 1.2, (0, -0.4, 0.8), m["darkwood"], (0, math.pi / 2, 0), 16)
    for sx in (-1, 1):
        wb((0.08, 0.5, 0.08), (sx * 0.62, -0.4, 0.55), m["darkwood"])
        wb((0.06, 0.06, 0.4), (sx * 0.7, -0.62, 0.95), m["iron"])
    tube([(0, -0.4, 0.95), (0, 0.3, 3.1), (0, 1.0, 3.1), (0, 1.0, 1.4)], 0.02, m["rope"])
    cyl(0.28, 0.45, (0, 1.0, 1.2), m["iron"], verts=20)
    cyl(0.25, 0.05, (0, 1.0, 1.43), mat("clay", (0.55, 0.2, 0.1), 0.95), verts=20)
    # shovels and a wheelbarrow
    for i, (x, a) in enumerate(((-0.8, 0.3), (0.85, -0.25))):
        wb((0.04, 0.04, 1.1), (x, -0.9, 0.6), m["oak"], (0.25, a, 0))
        box((0.2, 0.03, 0.26), (x + a * 0.25, -0.75, 0.1), m["iron"], 0.005)
    wb((0.6, 0.9, 0.3), (0.2, -0.9, 0.45), m["wood"], (0.12, 0, 0))
    cyl(0.18, 0.06, (0.2, -1.4, 0.18), m["darkwood"], (0, math.pi / 2, 0), 16)
    export("dig_crew")

def steam_shovel():
    reset(); m = M()
    # tracked base
    for sx in (-1, 1):
        box((0.38, 1.9, 0.4), (sx * 0.72, 0, 0.22), m["black"], 0.08)
        for i in range(5): cyl(0.13, 0.4, (sx * 0.72, -0.7 + i * 0.35, 0.2), m["iron"], (0, math.pi / 2, 0), 12)
    box((1.6, 1.6, 0.25), (0, 0, 0.5), m["iron"], 0.03)
    # cab + boiler
    wb((1.5, 1.2, 1.1), (0, -0.25, 1.2), m["wood"])
    box((1.6, 1.3, 0.08), (0, -0.25, 1.8), m["red"], 0.02)
    cyl(0.35, 1.1, (0, -0.45, 1.2), m["iron"], (math.pi / 2, 0, 0), 24)
    cyl(0.12, 1.2, (0, -0.5, 2.3), m["black"], verts=16)
    cyl(0.17, 0.12, (0, -0.5, 2.92), m["black"], verts=16)
    for i in range(3): cyl(0.06, 0.06, (0.5, 0.36, 1.3 + i * 0.18), m["brass"], (math.pi / 2, 0, 0), 12)
    export("steam_shovel")
    # boom + dipper, pivot at origin so Bevy can swing it
    reset(); m = M()
    for sx in (-1, 1): box((0.1, 2.6, 0.14), (sx * 0.16, 1.2, 0.55), m["iron"], 0.01, (0.45, 0, 0))
    box((0.5, 0.12, 0.5), (0, 2.45, 1.0), m["iron"], 0.02)
    box((0.7, 0.6, 0.55), (0, 2.6, 0.55), m["iron"], 0.04)
    for i in range(4): cone(0.04, 0.0, 0.16, (-0.24 + i * 0.16, 2.95, 0.35), m["iron"], (-math.pi / 2, 0, 0), 8)
    tube([(0, 0.1, 0.4), (0, 2.5, 1.3)], 0.025, m["rope"])
    export("steam_shovel_arm")

def dredge():
    reset(); m = M()
    wb((1.9, 1.9, 0.7), (0, -0.1, 0.35), m["wood"])
    wb((1.5, 1.2, 1.4), (0, -0.4, 1.4), m["wood"])
    box((1.7, 1.4, 0.1), (0, -0.4, 2.15), m["green"], 0.02, (0.1, 0, 0))
    for sx in (-1, 1): box((0.1, 2.9, 0.16), (sx * 0.35, 1.1, 1.0), m["iron"], 0.01, (0.55, 0, 0))
    for i in range(9):
        t = i / 8; y = -0.1 + t * 2.4; z = 1.75 - t * 1.6
        box((0.55, 0.28, 0.24), (0, y, z), m["iron"], 0.03, (0.55, 0, 0))
    for sx in (-1, 1): cyl(0.1, 2.0, (sx * 0.55, -0.6, 2.2), m["black"], verts=12)
    cyl(0.2, 0.75, (0, -0.4, 2.6), m["iron"], (0, math.pi / 2, 0), 16)
    export("dredge")

# ---------- transport ----------
def flume():
    reset(); m = M()
    # 2m wooden trough on trestles, carrying surface top at z=0.72
    wb((1.0, 2.0, 0.08), (0, 0, 0.64), m["wood"])
    for sx in (-1, 1): wb((0.08, 2.0, 0.26), (sx * 0.52, 0, 0.75), m["wood"])
    for y in (-0.75, 0.75):
        for sx in (-1, 1): wb((0.1, 0.1, 0.62), (sx * 0.45, y, 0.31), m["oak"], (0, sx * 0.12, 0))
        wb((1.1, 0.1, 0.08), (0, y, 0.25), m["oak"])
    wb((0.9, 2.0, 0.015), (0, 0, 0.69), m["water"], bev=0)
    for y in (-0.5, 0.5): box((0.04, 0.12, 0.04), (0.55, y, 0.9), m["iron"], 0.005)
    export("flume")

def conveyor():
    reset(); m = M()
    for sx in (-1, 1):
        box((0.1, 2.0, 0.22), (sx * 0.52, 0, 0.6), m["iron"], 0.01)
        for y in (-0.8, 0.8): box((0.08, 0.08, 0.55), (sx * 0.5, y, 0.27), m["iron"], 0.01)
    box((0.94, 2.0, 0.04), (0, 0, 0.7), mat("belt", (0.15, 0.12, 0.1), 0.9), 0.005)
    for i in range(6): cyl(0.05, 1.0, (0, -0.9 + i * 0.36, 0.64), m["iron"], (0, math.pi / 2, 0), 12)
    box((1.1, 0.1, 0.06), (0, 0, 0.2), m["iron"], 0.01)
    export("conveyor")

def arrow():
    reset()
    g = mat("arrow", (1, 0.85, 0.35), 0.4, emit=(1, 0.8, 0.3), strength=2)
    box((0.12, 0.6, 0.02), (0, -0.1, 0), g, 0)
    cone(0.25, 0.0, 0.35, (0, 0.35, 0), g, (-math.pi / 2, 0, 0), 3)
    export("arrow")

# ---------- washers ----------
def rocker():
    reset(); m = M()
    # cradle box on curved rockers with a screen hopper and a handle
    wb((0.9, 1.6, 0.4), (0, 0, 0.7), m["wood"], (0.12, 0, 0))
    for sx in (-1, 1):
        tube([(sx * 0.4, -0.85, 0.42), (sx * 0.4, 0, 0.28), (sx * 0.4, 0.85, 0.42)], 0.06, m["oak"])
    wb((0.95, 0.75, 0.3), (0, -0.45, 1.05), m["wood"])
    box((0.8, 0.6, 0.02), (0, -0.45, 1.2), m["iron"], 0)
    for i in range(4): wb((0.8, 0.05, 0.06), (0, 0.1 + i * 0.18, 0.62 + i * 0.02), m["darkwood"])
    wb((0.06, 0.06, 0.9), (0.5, -0.6, 1.2), m["oak"], (0.3, 0, 0))
    wb((0.4, 0.05, 0.05), (0.5, -0.75, 1.62), m["oak"])
    wb((0.4, 0.3, 0.2), (-0.65, 0.9, 0.15), m["wood"])  # catch box
    export("rocker")

def trommel():
    reset(); m = M()
    for y in (-0.7, 0.7):
        for sx in (-1, 1): wb((0.12, 0.12, 1.4 - y * 0.15), (sx * 0.7, y, 0.7 - y * 0.075), m["oak"])
        wb((1.6, 0.12, 0.14), (0, y, 1.35 - y * 0.15), m["oak"])
    wb((1.0, 0.8, 0.5), (0, -0.9, 1.55), m["wood"], (0.3, 0, 0))  # feed hopper
    wb((0.9, 0.6, 0.25), (0, 1.05, 0.5), m["wood"], (-0.2, 0, 0))  # out chute
    cyl(0.12, 0.3, (0.75, 0.0, 1.4), m["iron"], (0, math.pi / 2, 0), 16)
    export("trommel")
    reset(); m = M()
    # drum: perforated iron cylinder along Y (spins about its axis)
    d = cyl(0.55, 1.9, (0, 0, 0), m["iron"], (math.pi / 2, 0, 0), 24)
    wf = d.modifiers.new("holes", "WIREFRAME"); wf.thickness = 0.05; wf.use_replace = True
    for y in (-0.9, 0, 0.9): cyl(0.6, 0.1, (0, y, 0), m["brass"], (math.pi / 2, 0, 0), 24)
    export("trommel_drum")

def amalgam_table():
    reset(); m = M()
    plank_legs(m["oak"], 1.4, 1.8, 0.9)
    wb((1.5, 1.9, 0.08), (0, 0, 0.95), m["wood"], (0.12, 0, 0))
    box((1.3, 1.6, 0.02), (0, 0, 1.0), m["copper"], 0, (0.12, 0, 0))
    for i in range(6): box((1.3, 0.04, 0.04), (0, -0.7 + i * 0.28, 1.03 - i * 0.033), m["iron"], 0.005, (0.12, 0, 0))
    for sx in (-1, 1): wb((0.06, 1.9, 0.14), (sx * 0.72, 0, 1.03), m["oak"], (0.12, 0, 0))
    cyl(0.18, 0.4, (-0.55, -0.85, 1.35), m["iron"], verts=16)  # quicksilver flask
    sphere(0.12, (-0.55, -0.85, 1.6), mat("mercury", (0.8, 0.82, 0.85), 0.05, 1.0))
    export("amalgam_table")

# ---------- crushing / detection / smelting ----------
def stamp_mill():
    reset(); m = M()
    # timber frame, cam shaft and a feed box; pestles are a separate model
    for sx in (-1, 1):
        for y in (-0.55, 0.45): wb((0.18, 0.18, 3.4), (sx * 0.85, y, 1.7), m["oak"])
        wb((0.18, 1.3, 0.18), (sx * 0.85, -0.05, 3.3), m["oak"])
    wb((1.9, 0.18, 0.18), (0, -0.55, 3.3), m["oak"])
    wb((1.9, 0.18, 0.18), (0, 0.45, 3.3), m["oak"])
    for z in (1.6, 2.5): wb((1.9, 0.16, 0.16), (0, 0.25, z), m["oak"])
    cyl(0.08, 2.0, (0, 0.2, 2.95), m["iron"], (0, math.pi / 2, 0), 16)
    for i in range(5): box((0.08, 0.3, 0.1), (-0.6 + i * 0.3, 0.05 + (i % 2) * 0.1, 2.95), m["iron"], 0.01)
    cyl(0.5, 0.12, (1.05, 0.2, 2.95), m["iron"], (0, math.pi / 2, 0), 24)  # drive pulley
    wb((1.7, 0.9, 0.5), (0, 0, 0.25), m["iron"])   # mortar box
    wb((1.6, 0.7, 0.6), (0, -0.85, 1.0), m["wood"], (0.5, 0, 0))  # feed chute
    wb((1.0, 0.5, 0.1), (0, 0.8, 0.35), m["iron"], (-0.3, 0, 0))   # discharge apron
    export("stamp_mill")
    reset(); m = M()
    cyl(0.06, 2.1, (0, 0, 1.05), m["iron"], verts=12)
    cyl(0.13, 0.45, (0, 0, 0.22), m["iron"], verts=16, bev=0.02)
    box((0.08, 0.14, 0.08), (0, -0.1, 1.8), m["iron"], 0.01)
    export("stamp_pestle")

def detector():
    reset(); m = M()
    # copper-wound induction arch straddling a belt, with a brass gauge box
    tube([(-0.65, 0, 0.0), (-0.65, 0, 1.4), (-0.4, 0, 1.75), (0.4, 0, 1.75), (0.65, 0, 1.4), (0.65, 0, 0.0)], 0.08, m["copper"])
    for i in range(16):
        t = i / 15; x = -0.6 + 1.2 * t
        cyl(0.1, 0.05, (x, 0, 1.72 + 0.03 * math.sin(t * math.pi)), m["copper"], (0, math.pi / 2, 0), 12)
    wb((0.45, 0.25, 0.5), (0.95, 0, 1.0), m["darkwood"])
    cyl(0.17, 0.04, (0.95, -0.14, 1.05), m["brass"], (math.pi / 2, 0, 0), 24)
    cyl(0.14, 0.01, (0.95, -0.16, 1.05), mat("dial", (0.95, 0.92, 0.8), 0.5), (math.pi / 2, 0, 0), 24)
    cyl(0.12, 0.1, (0.95, 0, 1.4), m["brass"], verts=16)  # bell
    wb((0.08, 0.08, 1.0), (0.95, 0, 0.5), m["oak"])
    export("detector")
    reset()
    box((0.012, 0.01, 0.12), (0, 0, 0.05), mat("needle", (0.7, 0.05, 0.05), 0.4), 0)
    export("detector_needle")

def smelter():
    reset(); m = M()
    wb((1.7, 1.6, 1.5), (0, 0.1, 0.75), m["brick"])
    wb((1.8, 1.7, 0.15), (0, 0.1, 1.55), m["brick"])
    wb((0.7, 0.7, 2.2), (0.3, 0.4, 2.7), m["brick"])
    box((0.8, 0.8, 0.12), (0.3, 0.4, 3.85), m["iron"], 0.02)
    glow = mat("fire", (1, 0.45, 0.1), 0.5, emit=(1, 0.4, 0.08), strength=12)
    box((0.6, 0.06, 0.4), (0, -0.71, 0.6), glow, 0.02)
    wb((0.8, 0.06, 0.12), (0, -0.74, 0.88), m["iron"])
    # ingot mold tray out front
    wb((1.2, 0.5, 0.15), (0, -1.0, 0.45), m["iron"])
    for sx in (-1, 1): wb((0.08, 0.08, 0.4), (sx * 0.5, -1.0, 0.2), m["iron"])
    for i in range(3): box((0.25, 0.14, 0.05), (-0.35 + i * 0.35, -1.0, 0.55), m["gold"], 0.01)
    cyl(0.15, 0.3, (-0.65, -0.3, 1.75), m["iron"], verts=16)  # crucible
    export("smelter")

# ---------- shipping ----------
def depot():
    reset(); m = M()
    wb((1.9, 1.9, 0.3), (0, 0, 0.15), m["wood"])
    for sx in (-1, 1): wb((0.14, 0.14, 2.6), (sx * 0.85, 0.85, 1.3), m["oak"])
    s = box((1.9, 0.08, 0.5), (0, 0.85, 2.5), mat("sign", (1, 1, 1), 0.7, image=tex_sign("sign_mint", "CHARLOTTE MINT")), 0)
    uv_fit(s)
    for i, (x, y) in enumerate(((-0.5, -0.3), (0.45, -0.45), (-0.1, 0.35))):
        wb((0.5, 0.5, 0.45), (x, y, 0.52), m["wood"])
        box((0.52, 0.06, 0.06), (x, y, 0.62), m["iron"], 0.005)
    wb((0.5, 0.5, 0.45), (0.0, -0.4, 0.97), m["wood"])
    cyl(0.22, 0.55, (0.7, 0.4, 0.57), m["oak"], verts=16)
    export("depot")

def wagon():
    reset(); m = M()
    wb((1.1, 2.0, 0.7), (0, 0, 1.0), m["green"])
    box((1.15, 2.05, 0.06), (0, 0, 1.38), m["iron"], 0.01)
    for y in (-0.6, 0, 0.6): box((1.14, 0.06, 0.72), (0, y, 1.0), m["iron"], 0.005)
    box((0.3, 0.05, 0.3), (0, -1.03, 1.05), m["brass"], 0.01)
    for sx in (-1, 1):
        for y in (-0.7, 0.7):
            cyl(0.42, 0.08, (sx * 0.62, y, 0.45), m["darkwood"], (0, math.pi / 2, 0), 20)
            cyl(0.1, 0.12, (sx * 0.62, y, 0.45), m["iron"], (0, math.pi / 2, 0), 12)
            for k in range(6):
                a = k * math.pi / 6
                box((0.04, 0.04, 0.78), (sx * 0.62, y, 0.45), m["oak"], 0, (a, 0, 0))
    wb((0.06, 1.6, 0.06), (0.2, -1.8, 0.75), m["oak"]); wb((0.06, 1.6, 0.06), (-0.2, -1.8, 0.75), m["oak"])
    # horse (stylised)
    hide = mat("horse", (0.32, 0.2, 0.12), 0.8); mane = mat("mane", (0.08, 0.06, 0.05), 0.9)
    sphere(0.32, (0, -2.6, 1.3), hide, (0.8, 1.9, 0.95))
    tube([(0, -3.1, 1.45), (0, -3.35, 1.85), (0, -3.45, 2.05)], 0.14, hide)
    sphere(0.14, (0, -3.62, 2.0), hide, (0.9, 1.9, 0.9))
    box((0.05, 0.5, 0.2), (0, -3.3, 1.95), mane, 0.02, (-0.6, 0, 0))
    for sx in (-1, 1):
        for y in (-2.2, -3.0):
            cyl(0.06, 1.0, (sx * 0.16, y, 0.55), hide, verts=10)
            cyl(0.075, 0.1, (sx * 0.16, y, 0.05), mane, verts=10)
        cone(0.04, 0.0, 0.12, (sx * 0.07, -3.5, 2.17), hide, verts=8)
    tube([(0, -2.0, 1.5), (0, -1.9, 1.0)], 0.04, mane)
    export("wagon")

# ---------- items ----------
def lump(r, m, seed, sc=(1, 1, 0.8)):
    o = sphere(r, (0, 0, r * sc[2]), m, sc, seg=12)
    rr = np.random.default_rng(seed)
    for v in o.data.vertices: v.co *= 0.8 + 0.35 * rr.random()
    return o

def items():
    reset(); clay = mat("clay", (0.62, 0.24, 0.12), 0.95)
    lump(0.16, clay, 1); lump(0.1, clay, 2).location = (0.12, 0.05, 0)
    export("item_dirt")
    reset(); clay2 = mat("sap", (0.78, 0.48, 0.25), 0.95)
    lump(0.17, clay2, 3); export("item_clay")
    reset(); q = mat("quartzm", (1, 1, 1), 0.35, image=once("quartz", tex_quartz))
    o = sphere(0.26, (0, 0, 0.22), q, (1, 0.85, 0.8), seg=8); uv_box(o, 1.5)
    rr = np.random.default_rng(5)
    for v in o.data.vertices: v.co *= 0.85 + 0.3 * rr.random()
    export("item_quartz")
    reset(); s = mat("sulfide", (0.45, 0.42, 0.3), 0.4, 0.6)
    lump(0.17, s, 7, (1, 1, 0.7)); export("item_sulfide")
    reset(); m = M()
    for i in range(7):
        sphere(0.035 + 0.02 * RNG.random(), (RNG.normal(0, 0.06), RNG.normal(0, 0.06), 0.03 + 0.02 * i / 7), m["gold"], (1, 1, 0.5), seg=8)
    export("item_flakes")
    reset(); m = M()
    o = box((0.3, 0.14, 0.09), (0, 0, 0.045), m["gold"], 0.02)
    export("item_ingot")
    reset(); m = M()
    lump(0.12, m["gold"], 11); export("item_nugget")

# ---------- scenery ----------
def pine():
    reset(); m = M()
    cyl(0.18, 2.0, (0, 0, 1.0), m["darkwood"], verts=10)
    needles = mat("pine", (0.12, 0.3, 0.14), 0.85)
    for i, (r, z) in enumerate(((1.6, 1.8), (1.3, 2.9), (1.0, 3.9), (0.65, 4.8), (0.35, 5.5))):
        o = cone(r, 0.05, 1.6, (0, 0, z), needles, verts=10)
        rr = np.random.default_rng(i)
        for v in o.data.vertices: v.co.x *= 0.9 + 0.2 * rr.random(); v.co.y *= 0.9 + 0.2 * rr.random()
    export("pine")

def oak_tree():
    reset(); m = M()
    tube([(0, 0, 0), (0.1, 0, 1.5), (0.0, 0.1, 2.6)], 0.22, m["darkwood"])
    tube([(0.05, 0, 2.0), (0.8, 0.3, 3.0)], 0.1, m["darkwood"])
    leaves = mat("leaves", (0.22, 0.38, 0.14), 0.85)
    for (x, y, z, r) in ((0, 0, 3.4, 1.4), (0.9, 0.3, 3.2, 1.0), (-0.7, 0.4, 3.0, 1.0), (0.2, -0.8, 3.1, 1.0), (0.1, 0.3, 4.2, 0.9)):
        o = sphere(r, (x, y, z), leaves, seg=12)
        rr = np.random.default_rng(int(abs(x) * 10 + z))
        for v in o.data.vertices: v.co *= 0.85 + 0.3 * rr.random()
    export("oak_tree")

def cabin():
    reset(); m = M()
    for i in range(9):
        z = 0.15 + i * 0.28
        for (sx, sy, L, rot) in ((0, -1.5, 4.4, (0, math.pi / 2, 0)), (0, 1.5, 4.4, (0, math.pi / 2, 0)), (-2.0, 0, 3.4, (math.pi / 2, 0, 0)), (2.0, 0, 3.4, (math.pi / 2, 0, 0))):
            cyl(0.15, L, (sx, sy, z), m["oak"], rot, 10)
    for sx in (-1, 1):
        wb((4.6, 2.0, 0.1), (0, sx * 0.85, 2.95), m["darkwood"], (-sx * 0.6, 0, 0))
    wb((0.8, 0.1, 1.6), (0.6, -1.62, 0.8), m["darkwood"])
    s = box((1.6, 0.06, 0.4), (-0.9, -1.68, 1.9), mat("sign2", (1, 1, 1), 0.7, image=tex_sign("sign_assay", "ASSAY OFFICE")), 0); uv_fit(s)
    wb((0.6, 0.6, 1.8), (1.4, 0.6, 3.2), m["brick"])
    export("cabin")

def waterwheel():
    reset(); m = M()
    for sx in (-1, 1): wb((0.2, 1.8, 0.2), (sx * 0.7, 0, 1.6), m["oak"], (0, 0, 0)); wb((0.2, 0.2, 3.2), (sx * 0.7, 0, 1.6), m["oak"])
    wb((0.5, 2.6, 0.4), (0, -0.4, 3.4), m["wood"])
    export("waterwheel")
    reset(); m = M()
    for sx in (-1, 1):
        o = cyl(1.5, 0.1, (sx * 0.4, 0, 0), m["oak"], (0, math.pi / 2, 0), 24)
        w = o.modifiers.new("ring", "WIREFRAME"); w.thickness = 0.12
    for k in range(12):
        a = k * math.tau / 12
        box((0.9, 0.06, 0.4), (0, math.cos(a) * 1.4, math.sin(a) * 1.4), m["wood"], 0.01, (a, 0, 0))
        box((0.9, 0.05, 0.05), (0, math.cos(a) * 0.7, math.sin(a) * 0.7), m["oak"], 0, (a + math.pi / 2, 0, 0))
    cyl(0.15, 1.2, (0, 0, 0), m["iron"], (0, math.pi / 2, 0), 16)
    export("waterwheel_wheel")

def rock():
    reset(); g = mat("granite", (0.48, 0.46, 0.44), 0.85)
    o = sphere(0.8, (0, 0, 0.3), g, (1.2, 1, 0.7), seg=10)
    rr = np.random.default_rng(3)
    for v in o.data.vertices: v.co *= 0.8 + 0.4 * rr.random()
    export("rock")

def fence():
    reset(); m = M()
    for x in (-0.95, 0.95): wb((0.1, 0.1, 1.1), (x, 0, 0.55), m["oak"])
    for z in (0.45, 0.85): wb((2.0, 0.06, 0.12), (0, 0, z), m["oak"])
    export("fence")

def barrel():
    reset(); m = M()
    o = cyl(0.3, 0.8, (0, 0, 0.4), m["oak"], verts=16)
    for v in o.data.vertices:
        k = 1 + 0.12 * math.cos((v.co.z - 0.4) / 0.4 * math.pi / 2); v.co.x *= k; v.co.y *= k
    for z in (0.15, 0.65): cyl(0.34, 0.04, (0, 0, z), m["iron"], verts=16)
    export("barrel")

def sluice_bridge():
    """Decorative long flume carrying creek water to the wheel."""
    reset(); m = M()
    wb((0.8, 6.0, 0.08), (0, 0, 3.6), m["wood"])
    for sx in (-1, 1): wb((0.06, 6.0, 0.3), (sx * 0.42, 0, 3.75), m["wood"])
    wb((0.7, 6.0, 0.02), (0, 0, 3.7), m["water"], bev=0)
    for y in (-2.5, 0, 2.5):
        for sx in (-1, 1): wb((0.12, 0.12, 3.6), (sx * 0.4, y, 1.8), m["oak"])
    export("sluice_bridge")

# ---------- people ----------
def PM():
    return dict(
        skin=mat("skin", (0.78, 0.58, 0.44), 0.7),
        coat=mat("coat", (0.36, 0.25, 0.16), 0.85),
        shirt=mat("shirt", (0.72, 0.68, 0.58), 0.9),
        trousers=mat("trousers", (0.22, 0.24, 0.3), 0.9),
        boot=mat("boot", (0.12, 0.08, 0.05), 0.6),
        hat=mat("hat", (0.3, 0.24, 0.17), 0.9),
        beard=mat("beard", (0.33, 0.2, 0.1), 1.0),
        dress=mat("dress", (0.28, 0.32, 0.42), 0.9),
        apron=mat("apron", (0.86, 0.83, 0.74), 0.9),
        bonnet=mat("bonnet", (0.9, 0.86, 0.75), 0.9),
        hair=mat("hair", (0.25, 0.15, 0.08), 1.0),
        tin=mat("tin", (0.55, 0.55, 0.56), 0.35, 0.9),
        dirt=mat("pan_dirt", (0.5, 0.36, 0.24), 1.0),
        gold=mat("gold", (1.0, 0.72, 0.22), 0.18, 0.98),
        oak=mat("oak", (0.42, 0.28, 0.16), 0.75),
        iron=mat("iron_plain", (0.3, 0.3, 0.32), 0.5, 0.9),
        book=mat("ledger", (0.45, 0.12, 0.08), 0.7),
        paper=mat("paper", (0.92, 0.88, 0.76), 0.9),
    )

def head(m, z, beard=True):
    sphere(0.115, (0, 0, z), m["skin"], (1, 1, 1.1), 24)
    sphere(0.025, (0, 0.11, z), m["skin"], seg=12)  # nose
    for sx in (-1, 1): sphere(0.014, (sx * 0.04, 0.1, z + 0.03), m["boot"], seg=8)
    if beard:
        sphere(0.1, (0, 0.05, z - 0.07), m["beard"], (1.0, 0.8, 0.9), 16)

def prospector_torso():
    """Origin at the hips; the body faces Blender +Y."""
    reset(); m = PM()
    o = cyl(0.17, 0.58, (0, 0, 0.29), m["coat"], verts=20, bev=0.02)
    for v in o.data.vertices:
        v.co.y *= 0.72; v.co.x *= 1.0 + 0.12 * max(0.0, v.co.z - 0.3)
    box((0.12, 0.04, 0.4), (0, 0.12, 0.32), m["shirt"], 0.01)
    cyl(0.175, 0.05, (0, 0, 0.06), m["boot"], verts=20).scale = (1, 0.74, 1)
    box((0.06, 0.03, 0.05), (0, 0.13, 0.06), m["gold"], 0.005)
    cyl(0.05, 0.08, (0, 0, 0.62), m["skin"], verts=12)
    head(m, 0.76)
    sphere(0.105, (0, -0.03, 0.78), m["hair"], (1, 1, 0.85), 18)  # back of the head under the hat
    cyl(0.21, 0.015, (0, 0, 0.86), m["hat"], verts=28)
    cyl(0.12, 0.14, (0, 0, 0.93), m["hat"], verts=24, bev=0.02)
    cyl(0.122, 0.025, (0, 0, 0.88), m["boot"], verts=24)
    tube([(-0.15, 0.1, 0.5), (0.0, -0.13, 0.3), (0.15, -0.1, 0.05)], 0.012, m["oak"])  # pack strap
    box((0.26, 0.12, 0.28), (0, -0.17, 0.32), m["apron"], 0.03)  # bedroll pack
    export("prospector_torso")

def prospector_arm():
    """Origin at the shoulder, hangs down Blender -Z."""
    reset(); m = PM()
    cyl(0.055, 0.56, (0, 0, -0.28), m["coat"], verts=14, bev=0.01)
    sphere(0.05, (0, 0.01, -0.6), m["skin"], (0.9, 1, 1.1), 12)
    export("prospector_arm")

def prospector_leg():
    """Origin at the hip joint, hangs down Blender -Z."""
    reset(); m = PM()
    cyl(0.07, 0.72, (0, 0, -0.36), m["trousers"], verts=14, bev=0.01)
    box((0.11, 0.24, 0.13), (0, 0.04, -0.82), m["boot"], 0.03)
    cyl(0.075, 0.12, (0, 0, -0.72), m["boot"], verts=14)
    export("prospector_leg")

def abigail():
    """Abigail Reed, the partner who keeps the ledger. One piece, origin at her feet."""
    reset(); m = PM()
    cone(0.36, 0.17, 0.95, (0, 0, 0.475), m["dress"], verts=28)
    cone(0.27, 0.15, 0.7, (0, 0.07, 0.5), m["apron"], verts=24).scale = (1, 0.6, 1)
    o = cyl(0.15, 0.48, (0, 0, 1.18), m["dress"], verts=20); o.scale = (1, 0.7, 1)
    cyl(0.045, 0.08, (0, 0, 1.45), m["skin"], verts=12)
    head(m, 1.58, beard=False)
    sphere(0.125, (0, -0.02, 1.62), m["hair"], (1, 1, 0.9), 20)
    sphere(0.15, (0, -0.03, 1.63), m["bonnet"], (1, 1.05, 0.95), 20).scale = (1, 1, 1)
    for sx in (-1, 1):
        tube([(sx * 0.17, 0, 1.36), (sx * 0.2, 0.06, 1.12), (sx * 0.08, 0.22, 1.08)], 0.045, m["dress"])
        sphere(0.045, (sx * 0.07, 0.24, 1.08), m["skin"], seg=12)
    box((0.26, 0.05, 0.2), (0, 0.27, 1.12), m["book"], 0.01, (0.35, 0, 0))
    box((0.24, 0.04, 0.18), (0, 0.28, 1.125), m["paper"], 0.005, (0.35, 0, 0))
    export("abigail")

def fp_pan():
    """First-person view: two forearms holding a gold pan. Origin at the pan; the eye looks along +Y."""
    reset(); m = PM()
    o = cone(0.2, 0.13, 0.06, (0, 0, 0), m["tin"], verts=40)
    cyl(0.135, 0.012, (0, 0, -0.022), m["dirt"], verts=32)
    for i in range(7):
        a = i * 2.1; r = 0.03 + (i % 3) * 0.03
        sphere(0.008 + 0.004 * (i % 2), (math.cos(a) * r, math.sin(a) * r, -0.012), m["gold"], seg=8)
    for sx in (-1, 1):
        tube([(sx * 0.28, -0.42, -0.2), (sx * 0.2, -0.08, -0.04)], 0.045, m["coat"])
        sphere(0.05, (sx * 0.19, -0.03, -0.02), m["skin"], (0.9, 1.1, 0.8), 12)
    export("fp_pan")

def fp_hammer():
    """First-person view: a hand holding a builder's mallet. Origin at the hand."""
    reset(); m = PM()
    tube([(0.08, -0.4, -0.18), (0, -0.04, 0)], 0.045, m["coat"])
    sphere(0.055, (0, 0, 0), m["skin"], (0.9, 1.1, 1.0), 12)
    cyl(0.018, 0.42, (0, 0.02, 0.12), m["oak"], verts=10)
    o = cyl(0.05, 0.2, (0, 0.02, 0.34), m["iron"], (0, math.pi / 2, 0), 16)
    export("fp_hammer")

def _hat(name, felt, band, flat=False):
    """A chunky cartoon hat for a Kenney Mini Character's head bone; origin at the bottom centre.
    Sized in the characters' own units (their heads are about 0.3 wide)."""
    reset()
    fm = mat(name + "_felt", felt, 0.8); bm = mat(name + "_band", band, 0.6)
    brim = cyl(0.27, 0.025, (0, 0, 0.012), fm, verts=32, bev=0.008)
    if not flat:  # curl the brim up at the sides
        for v in brim.data.vertices:
            v.co.z += 0.09 * (abs(v.co.x) / 0.27) ** 3
    crown = cyl(0.165, 0.16 if not flat else 0.1, (0, 0, 0.09 if not flat else 0.06), fm, verts=24, bev=0.02)
    if not flat:  # pinch the top
        for v in crown.data.vertices:
            if v.co.z > 0.0:
                v.co.x *= 0.85; v.co.y *= 0.92
                if abs(v.co.x) < 0.05: v.co.z -= 0.035
    cyl(0.168, 0.035, (0, 0, 0.04), bm, verts=24)
    export(name)

def cowboy_hat():
    _hat("cowboy_hat", (0.55, 0.3, 0.14), (0.85, 0.12, 0.1))

def straw_hat():
    _hat("straw_hat", (0.95, 0.78, 0.3), (0.15, 0.35, 0.85), flat=True)

JOBS = [cowboy_hat, straw_hat, prospector_torso, prospector_arm, prospector_leg, abigail, fp_pan, fp_hammer, dig_crew, steam_shovel, dredge, flume, conveyor, arrow, rocker, trommel, amalgam_table, stamp_mill,
        detector, smelter, depot, wagon, items, pine, oak_tree, cabin, waterwheel, rock, fence, barrel, sluice_bridge]

if __name__ == "__main__":
    which = sys.argv[1:]
    for j in JOBS:
        if not which or j.__name__ in which:
            j()
