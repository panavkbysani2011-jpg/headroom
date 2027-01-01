"""Teaches the small model behind the ask box: which of the known meanings has a sentence?
Words, pairs of words and pieces of words are put into 4096 boxes, and each meaning has a weight for each box.
Beside that stands the place of the sentence among all sentences, from a small language network (net.py), so a sentence
in words that were never taught still helps. Fixed seeds, so it gives the same file each time.
Run: python teach_ask.py <folder of the network, see pack_net.py>   (writes app/crates/headroom-core/src/ask.bin)
The first time takes some minutes. After that the places are kept beside the network."""
import pickle, random, re, struct, sys, warnings
from pathlib import Path
import numpy as np
from scipy.sparse import csr_matrix, hstack
from sklearn.linear_model import LogisticRegression
from pack_net import pack

warnings.filterwarnings("ignore", category=FutureWarning)

HERE = Path(__file__).parent
BOXES = 4096
# How much each kind of sign counts.
WORD, PIECE, SAME_AS, PAIR = 1, 0.5, 1, 0.7
# How much the network counts beside the words.
NET = 3.0
APPS = "chrome edge brave firefox discord spotify teams zoom word excel powerpoint outlook steam minecraft valorant roblox photoshop whatsapp vscode onedrive notepad explorer obs vlc telegram slack canva blender unity figma".split()
LAPS = ["laptop", "pc", "computer", "it", "my laptop", "this laptop"]
BEFORE = ["", "", "", "", "hey ", "bro ", "please ", "can you tell me ", "help ", "um ", "ok so ", "hi "]
AFTER = ["", "", "", "", " please", " bro", " pls", " now", " today", " again", " help"]

SAME = {}
for n, line in enumerate((HERE.parents[1] / "app/crates/headroom-core/src/ask-same.txt").read_text(encoding="utf-8").split("\n")):
    for w in line.split():
        SAME.setdefault(w, []).append(n)

def split(text):
    text = text.lower().replace("'", "").replace("\u2019", "")
    return [w for w in re.split(r"[^a-z0-9]+", text) if w]

def box(text):
    h = 0x811C9DC5
    for b in text.encode():
        h = ((h ^ b) * 0x01000193) & 0xFFFFFFFF
    return (h ^ (h >> 15)) % BOXES

def boxes(text):
    words = split(text)
    out = {}
    def put(text, much):
        b = box(text)
        out[b] = max(out.get(b, 0.0), much)
    for w in words:
        put("w" + w, WORD)
        long = f"^{w}$"
        for i in range(len(long) - 2):
            put("c" + long[i : i + 3], PIECE)
    # Words that mean the same share a box, so a word that was never taught can still help.
    groups = [[f"s{n}" for n in SAME[w]] or [w] if w in SAME else [w] for w in words]
    for g in groups:
        for x in g:
            if x[0] == "s" and x[1:].isdigit():
                put(x, SAME_AS)
    for a, b in zip(groups, groups[1:]):
        put(f"q{a[0]} {b[0]}", PAIR)
    for a, b in zip(["^"] + words, words + ["$"]):
        put(f"p{a} {b}", PAIR)
    size = sum(v * v for v in out.values()) ** 0.5 or 1
    return sorted((b, v / size) for b, v in out.items())

def read(name):
    rows = []
    for line in (HERE / name).read_text(encoding="utf-8").splitlines():
        if line and not line.startswith("#"):
            meaning, rest = line.split(":", 1)
            rows += [(meaning, s.strip()) for s in rest.split("|")]
    return rows

def typo(rng, text):
    i = rng.randrange(len(text))
    if not text[i].isalpha() or len(text) < 5:
        return text
    kind = rng.randrange(3)
    if kind == 0:
        return text[:i] + text[i + 1 :]
    if kind == 1:
        return text[:i] + text[i] + text[i:]
    return text[:i] + text[i : i + 2][::-1] + text[i + 2 :]

def many(rows, seed=7, each=14):
    rng = random.Random(seed)
    for meaning, text in rows:
        for n in range(each):
            s = text
            while "{lap}" in s:
                s = s.replace("{lap}", rng.choice(LAPS), 1)
            s = s.replace("my my", "my").replace("my this", "this").replace("this this", "this")
            s = s.replace("{app}", "appname" if rng.random() < 0.65 else rng.choice(APPS))
            if n:
                s = rng.choice(BEFORE) + s + rng.choice(AFTER)
            if n > 7:
                s = typo(rng, s)
            if n > 3 and rng.random() < 0.3:
                words = s.split()
                if len(words) > 3:
                    words.pop(rng.randrange(len(words)))
                    s = " ".join(words)
            yield meaning, s

def frames(each=160, seed=3):
    """Sentences put together from pieces: at most `each` different ones for a meaning."""
    lists, makes = {}, {}
    for line in (HERE / "ask-frames.txt").read_text(encoding="utf-8").splitlines():
        if line.startswith("list ") or line.startswith("make "):
            name, rest = line[5:].split(":", 1)
            pieces = [p.strip() for p in rest.split("|")]
            (lists if line.startswith("list") else makes)[name] = pieces
    rng = random.Random(seed)
    fill = lambda s: re.sub(r"<(\w+)>", lambda m: rng.choice(lists[m[1]]), s)
    rows = []
    for meaning, pieces in makes.items():
        own = set()
        for n in range(each * 6):
            own.add(fill(fill(pieces[n % len(pieces)])))
            if len(own) == each:
                break
        rows += [(meaning, s) for s in sorted(own)]
    return rows

def table(sentences):
    at, col, val = [0], [], []
    for s in sentences:
        b = boxes(s)
        col += [i for i, _ in b]
        val += [v for _, v in b]
        at.append(len(col))
    return csr_matrix((val, col, at), shape=(len(sentences), BOXES))

def known(text):
    """What the app does before it asks: the name of a program becomes one word."""
    return " ".join("appname" if w in APPS + ["runtimebroker", "msedgewebview2", "anydesk"] else w for w in split(text))

def real(name):
    """Real questions: number | meaning, or several that are right | title."""
    rows = [l.split("|", 2) for l in (HERE / name).read_text(encoding="utf-8").splitlines() if l and l[0] != "#"]
    return [(m, s) for _, m, s in rows]

# Everything written by hand is taught. Only the exam of real questions never is, so it stays honest.
teach = read("ask-sentences.txt") + [(m, s.replace("<ago>", "today")) for m, s in read("ask-sentences-2.txt")]
for name in ("ask-exam.txt", "ask-exam-2.txt", "ask-exam-3.txt", "ask-exam-4.txt", "ask-exam-5.txt", "ask-exam-6.txt"):
    teach += read(name)
teach += real("ask-real.txt")
exam = [(m.split(","), s) for m, s in real("ask-real-exam.txt")]
names = list(dict.fromkeys(m for m, _ in teach))
assert {m for right, _ in exam for m in right if m != "changed"} <= set(names)
own = {" ".join(split(s)) for _, s in teach}
assert not [s for _, s in exam if " ".join(split(s)) in own], "an exam sentence is taught"
made = frames(60)
print(len(teach), "sentences,", len(made), "put together from pieces,", len(exam), "in the exam")

folder = Path(sys.argv[1])
_, net = pack(folder)
kept = folder / "places.pickle"
places = pickle.loads(kept.read_bytes()) if kept.exists() else {}

def place(texts):
    """Where each sentence stands. The same words as in the app: the name of a program is "app"."""
    said = [" ".join("app" if w == "appname" else w for w in split(s)) for s in texts]
    new = sorted(set(said) - set(places))
    if new:
        places.update(zip(new, net([s.split() for s in new]).astype("f2")))
        kept.write_bytes(pickle.dumps(places))
    return np.array([places[s] for s in said], np.float32)

def signs(texts):
    """Boxes and place next to each other, one row for each sentence."""
    return hstack([table(texts), csr_matrix(place(texts) * NET)]).tocsr()

number = {n: i for i, n in enumerate(names)}
pairs = list(many(teach, each=5)) + list(many(made, seed=11, each=2))
X, y = signs([s for _, s in pairs]), np.array([number[m] for m, _ in pairs])
model = LogisticRegression(C=1, max_iter=150, class_weight="balanced").fit(X, y)
W, b = model.coef_[:, :BOXES], model.intercept_
scale = np.abs(W).max() / 127
small = np.clip(np.round(W / scale), -127, 127).astype(np.int8)
places_of = (model.coef_[:, BOXES:] * NET).astype("<f4")
said = [known(s) for _, s in exam]
z = table(said) @ (small * scale).T + place(said) @ places_of.T + b
p = np.exp(z - z.max(1, keepdims=True)); p /= p.sum(1, keepdims=True)
order, sure = np.argsort(-p, 1), p.max(1)
right = np.array([names[o[0]] in m for o, (m, _) in zip(order, exam)])
three = np.array([any(names[i] in m for i in o[:3]) for o, (m, _) in zip(order, exam)])
print("right", right.mean().round(3), "in the first three", three.mean().round(3))
for limit in (0.2, 0.3, 0.4, 0.5, 0.8):
    s = sure >= limit
    print("  sure from", limit, "answers", s.mean().round(3), "right then", right[s].mean().round(3))
for (m, s), o, q, ok in zip(exam, order, sure, right):
    if not ok:
        print(f"  {'/'.join(m):24} -> {names[o[0]]:10} {q:.2f}  {s}")
out = HERE.parents[1] / "app/crates/headroom-core/src/ask.bin"
head = "\n".join(names).encode() + b"\0"
out.write_bytes(head + struct.pack("<f", scale) + b.astype("<f4").tobytes() + small.tobytes() + places_of.tobytes())
print(len(names), "meanings,", len(pairs), "sentences in all their forms,", out.stat().st_size, "bytes")
