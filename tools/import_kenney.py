"""Copy the Kenney models Reed's Creek uses into assets/kenney/, with the cartoon colour boost.

Run: python3 tools/import_kenney.py PATH_TO/kenney-assets
Source: github.com/linuxgroove/kenney-assets (Kenney, www.kenney.nl, CC0 1.0). See CREDITS.md.
Textured kits share one colormap.png per kit, which gets the same saturation boost as our own
models; the Nature Kit uses plain material colours, which are boosted (and its teal leaves turned
a brighter green) inside the .glb.
"""
import colorsys, json, os, shutil, struct, sys

from PIL import Image, ImageEnhance

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT = os.path.join(ROOT, "assets", "kenney")
SAT, VAL = 1.4, 1.08

KITS = {
    # dest folder: (source folder under "3D assets", file names without .glb)
    "characters": ("Mini Characters/Models/GLB format", [
        "character-male-a", "character-male-b", "character-male-c", "character-male-d", "character-male-e",
        "character-male-f", "character-female-a", "character-female-b", "character-female-c", "character-female-d",
    ]),
    "nature": ("Nature Kit/Models/GLTF format", [
        "tree_pineTallA", "tree_pineTallB", "tree_pineTallC", "tree_pineTallD", "tree_pineRoundC", "tree_pineRoundE",
        "tree_oak", "tree_default", "tree_fat", "tree_detailed", "tree_cone",
        "rock_largeA", "rock_largeB", "rock_largeC", "rock_largeD", "rock_largeE", "rock_tallB", "rock_tallE",
        "rock_smallA", "rock_smallC", "rock_smallFlatA",
        "plant_bush", "plant_bushLarge", "plant_bushSmall", "grass", "grass_large", "grass_leafs",
        "flower_redA", "flower_redB", "flower_yellowA", "flower_yellowB", "flower_purpleA", "flower_purpleB",
        "mushroom_red", "mushroom_redGroup", "mushroom_tanGroup", "log", "log_stack", "stump_round", "stump_old",
        "lily_large", "lily_small",
    ]),
    "survival": ("Survival Kit/Models/GLB format", [
        "tent-canvas", "tent", "campfire-pit", "campfire-stand", "barrel", "barrel-open", "box", "box-large",
        "box-large-open", "bucket", "chest", "tool-pickaxe", "tool-shovel", "tool-axe", "tool-hammer",
        "workbench", "workbench-anvil", "bedroll-packed", "resource-wood", "resource-planks", "resource-stone",
        "signpost", "signpost-single",
    ]),
    "town": ("Fantasy Town Kit/Models/GLB format", [
        "cart", "cart-high", "stall-red", "stall-green", "stall-bench", "lantern", "banner-red", "banner-green",
        "fence", "fence-gate", "wheel",
    ]),
}


def boost(rgb):
    h, s, v = colorsys.rgb_to_hsv(*rgb)
    if 0.38 < h < 0.52 and s > 0.4:
        h = 0.3  # teal leaves -> bright grass green
    return colorsys.hsv_to_rgb(h, min(1.0, s * SAT), min(1.0, v * VAL))


def rewrite_glb(src, dst):
    b = open(src, "rb").read()
    jlen = struct.unpack("<I", b[12:16])[0]
    j = json.loads(b[20:20 + jlen])
    rest = b[20 + jlen:]
    for m in j.get("materials", []):
        pbr = m.get("pbrMetallicRoughness", {})
        if "baseColorFactor" in pbr and "baseColorTexture" not in pbr:
            r, g, bl, a = pbr["baseColorFactor"]
            if os.path.basename(src).startswith("rock_") and m.get("name") == "dirt":
                # grey stone reads better than Kenney's terracotta next to the red-clay mound
                r, g, bl = 0.58, 0.58, 0.64
            pbr["baseColorFactor"] = [*boost((r, g, bl)), a]
    js = json.dumps(j, separators=(",", ":")).encode()
    js += b" " * ((4 - len(js) % 4) % 4)
    body = struct.pack("<I", len(js)) + b"JSON" + js + rest
    open(dst, "wb").write(b"glTF" + struct.pack("<II", 2, 12 + len(body)) + body)


def main(src_root):
    base = os.path.join(src_root, "3D assets")
    for dest, (folder, names) in KITS.items():
        d = os.path.join(OUT, dest)
        os.makedirs(d, exist_ok=True)
        sdir = os.path.join(base, folder)
        for n in names:
            rewrite_glb(os.path.join(sdir, n + ".glb"), os.path.join(d, n + ".glb"))
        cm = os.path.join(sdir, "Textures", "colormap.png")
        if os.path.exists(cm):
            os.makedirs(os.path.join(d, "Textures"), exist_ok=True)
            img = Image.open(cm).convert("RGBA")
            rgb = ImageEnhance.Brightness(ImageEnhance.Color(img.convert("RGB")).enhance(SAT)).enhance(VAL)
            rgb.putalpha(img.getchannel("A"))
            rgb.save(os.path.join(d, "Textures", "colormap.png"))
        lic = [f for f in os.listdir(os.path.join(base, folder.split("/")[0])) if f.lower().startswith("license")]
        for f in lic:
            shutil.copy(os.path.join(base, folder.split("/")[0], f), os.path.join(d, "License.txt"))
        print(dest, len(names), "models")


if __name__ == "__main__":
    main(sys.argv[1] if len(sys.argv) > 1 else "/home/claude/kenney-assets")
