"""Procedural sound effects for Reed's Creek (numpy -> 16-bit mono wav)."""
import numpy as np, wave, os, sys
SR = 44100
out = sys.argv[1] if len(sys.argv) > 1 else "assets/sounds"
os.makedirs(out, exist_ok=True)
rng = np.random.default_rng(5)
def t(d): return np.arange(int(SR * d)) / SR
def env(x, a=0.005, r=5):
    n = len(x); e = np.ones(n); k = max(1, int(a * SR)); e[:k] = np.linspace(0, 1, k)
    return x * e * np.exp(-np.linspace(0, 1, n) * r)
def noise(d, smooth=1):
    x = rng.normal(0, 1, int(SR * d))
    return np.convolve(x, np.ones(smooth) / smooth, "same") if smooth > 1 else x
def sweep(f0, f1, d):
    f = np.geomspace(f0, f1, int(SR * d)); return np.sin(2 * np.pi * np.cumsum(f) / SR)
def bell(f, d, r=3):
    tt = t(d); return env(np.sin(2*np.pi*f*tt) + 0.5*np.sin(2*np.pi*f*2.76*tt) + 0.25*np.sin(2*np.pi*f*5.4*tt), r=r)
def save(name, x, vol=0.5):
    x = x / (np.max(np.abs(x)) + 1e-9) * vol
    with wave.open(f"{out}/{name}.wav", "wb") as w:
        w.setnchannels(1); w.setsampwidth(2); w.setframerate(SR)
        w.writeframes((x * 32767).astype(np.int16).tobytes())
# shovel bite: gritty scrape + thump
save("dig", env(noise(0.22, 6) * np.linspace(1, 0.3, int(SR*0.22)) + 0.8*sweep(110, 50, 0.22), a=0.01, r=6), 0.22)
# water slosh through riffles
sl = noise(0.5, 40) * (0.6 + 0.4*np.sin(2*np.pi*5*t(0.5)))
save("wash", env(sl, a=0.06, r=3), 0.16)
# stamp: heavy wooden-iron thud
save("stamp", env(sweep(90, 38, 0.3) + 0.4*noise(0.3, 30), a=0.002, r=9), 0.4)
save("bell", bell(1180, 0.9), 0.3)
save("clink", np.concatenate([bell(2400, 0.12, 6), bell(3100, 0.3, 5)]), 0.3)
# pour: hiss + low roar
save("smelt", env(noise(0.7, 3) * 0.5 + 0.5*noise(0.7, 120)*4, a=0.04, r=3), 0.22)
# wagon leaving: hoof clops and a coin shimmer
clop = np.zeros(int(SR*1.0))
for i, s in enumerate((0.0, 0.18, 0.42, 0.6, 0.84)):
    k = int(s*SR); c = env(sweep(700, 300, 0.05) + noise(0.05, 4)*0.3, r=10); clop[k:k+len(c)] += c * (1 - i*0.12)
sh = np.concatenate([np.zeros(int(SR*0.3)), bell(1568, 0.7, 4)]); sh = np.pad(sh, (0, max(0, len(clop)-len(sh))))[:len(clop)]
save("wagon", clop + 0.4*sh, 0.35)
save("buy", np.concatenate([env(np.sin(2*np.pi*n*t(0.08)), r=3) for n in (523, 659, 784, 1046)]), 0.3)
save("deny", env(sweep(200, 150, 0.2) + 0.3*np.sign(sweep(200, 150, 0.2)), r=4), 0.18)
save("place", env(sweep(260, 120, 0.12) + noise(0.12, 8)*0.6, a=0.002, r=10), 0.3)
save("spill", env(noise(0.4, 20) * 2 + sweep(400, 120, 0.4)*0.3, a=0.01, r=5), 0.2)
save("contract", np.concatenate([bell(n, 0.35, 3) for n in (784, 988, 1175, 1568)]), 0.32)
# footstep on packed dirt: short low thump with grit
save("step", env(sweep(140, 60, 0.09) + noise(0.09, 10)*0.8, a=0.002, r=14), 0.16)
# gold pan swirl: water sloshing round a tin pan
sw = noise(0.6, 25) * (0.5 + 0.5*np.sin(2*np.pi*3*t(0.6))) + 0.15*sweep(900, 700, 0.6)
save("swish", env(sw, a=0.05, r=3), 0.14)
print("ok", sorted(os.listdir(out)))
