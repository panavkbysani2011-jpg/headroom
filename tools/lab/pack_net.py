"""Makes the small language network small enough for the app.

Source: all-MiniLM-L6-v2 by sentence-transformers, Apache 2.0 licence,
https://huggingface.co/sentence-transformers/all-MiniLM-L6-v2 (model.safetensors, vocab.txt, config.json).
Only pieces of English letters and digits stay. Each weight becomes one byte, each number of the word table half a byte.

The file: pieces of words, one per line, then a zero byte. Then, for each table in the order of `ORDER`: small numbers
with one scale for each row, or plain numbers for the short ones.
Run: python pack_net.py <folder with the three files> [file]  (writes app/crates/headroom-net/src/net.bin)"""
import sys
from pathlib import Path
import numpy as np
from net import Net

FILE = Path(sys.argv[2]) if len(sys.argv) > 2 else Path(__file__).parents[2] / "app/crates/headroom-net/src/net.bin"
LONG = 32  # places of words in a sentence
SPECIAL = ["[UNK]", "[CLS]", "[SEP]"]


def order(layers):
    out = ["embeddings.LayerNorm"]
    for i in range(layers):
        p = f"encoder.layer.{i}."
        out += [p + "attention.self." + w for w in ("query", "key", "value")]
        out += [p + "attention.output.dense", p + "attention.output.LayerNorm", p + "intermediate.dense", p + "output.dense", p + "output.LayerNorm"]
    return out


def small(table, most):
    scale = np.abs(table).max(1) / most
    scale[scale == 0] = 1
    return scale.astype("<f4"), np.clip(np.round(table / scale[:, None]), -most, most).astype(np.int8)


def half(table):
    """Two numbers in one byte. The scale is tried for each row, because one far number would spoil the rest."""
    best = np.full(len(table), np.inf)
    keep, scales = np.zeros(table.shape, np.int8), np.zeros(len(table), np.float32)
    top = np.abs(table).max(1)
    for part in (1, 0.85, 0.7, 0.6, 0.5, 0.42):
        s = top * part / 7 + 1e-12
        q = np.clip(np.round(table / s[:, None]), -8, 7)
        miss = ((q * s[:, None] - table) ** 2).sum(1)
        better = miss < best
        best[better], keep[better], scales[better] = miss[better], q[better], s[better]
    return scales.astype("<f4"), keep


def pack(folder):
    net = Net(folder)
    t = dict(net.t)
    words = {w: i for w, i in net.vocab.items() if w in SPECIAL or (w.isascii() and w.removeprefix("##").isalnum())}
    names = SPECIAL + [w for w in words if w not in SPECIAL]
    rows = t["embeddings.word_embeddings.weight"][[words[w] for w in names]]
    out = ["\n".join(names).encode() + b"\0"]
    s, q = half(rows)
    pairs = (q[:, 0::2] + 8).astype(np.uint8) | ((q[:, 1::2] + 8).astype(np.uint8) << 4)
    out += [s.tobytes(), pairs.tobytes()]
    back = t["embeddings.word_embeddings.weight"].copy()
    back[[words[w] for w in names]] = q * s[:, None]
    t["embeddings.word_embeddings.weight"] = back
    # Where a word stands in the sentence, with the part that is the same for every word.
    place = t["embeddings.position_embeddings.weight"][:LONG] + t["embeddings.token_type_embeddings.weight"][0]
    out.append(place.astype("<f4").tobytes())
    for name in order(net.layers):
        w, b = t[name + ".weight"], t[name + ".bias"]
        if w.ndim == 2:
            s, q = small(w, 127)
            out += [s.tobytes(), q.tobytes()]
            t[name + ".weight"] = q * s[:, None]
        else:
            out.append(w.astype("<f4").tobytes())
        out.append(b.astype("<f4").tobytes())
    return b"".join(out), Net(folder, tensor=t)


if __name__ == "__main__":
    raw, after = pack(sys.argv[1])
    FILE.write_bytes(raw)
    before = Net(sys.argv[1])
    say = [s.split() for s in ("why is my laptop so slow", "the wifi keeps dropping", "make the text bigger", "my fan is loud")]
    print(len(raw), "bytes, the same meaning as before:", (before(say) * after(say)).sum(1).round(3))
