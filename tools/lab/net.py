"""A small language network (BERT) that turns a sentence into 384 numbers, read straight from its file, without torch.
Only for teaching and comparing: the app has its own reader in Rust."""
import json, struct
from pathlib import Path
import numpy as np


def tensors(path):
    raw = Path(path).read_bytes()
    n = struct.unpack("<Q", raw[:8])[0]
    head = json.loads(raw[8 : 8 + n])
    kind = {"F32": "<f4", "F16": "<f2", "I64": "<i8"}
    out = {}
    for name, t in head.items():
        if name != "__metadata__":
            a, e = t["data_offsets"]
            v = np.frombuffer(raw[8 + n + a : 8 + n + e], kind[t["dtype"]]).reshape(t["shape"])
            out[name.removeprefix("bert.")] = v if t["dtype"] == "I64" else v.astype(np.float32)
    return out


def gelu(x):
    from scipy.special import erf
    return 0.5 * x * (1 + erf(x / np.float32(2**0.5)))


class Net:
    def __init__(self, folder, first=False, tensor=None):
        folder = Path(folder)
        self.t = tensor or tensors(folder / "model.safetensors")
        self.vocab = {w: i for i, w in enumerate((folder / "vocab.txt").read_text(encoding="utf-8").split("\n"))}
        shape = json.loads((folder / "config.json").read_text())
        self.layers, self.heads = shape["num_hidden_layers"], shape["num_attention_heads"]
        self.first = first

    def pieces(self, words):
        out = []
        for word in words:
            at, own = 0, []
            while at < len(word):
                for end in range(len(word), at, -1):
                    piece = ("##" if at else "") + word[at:end]
                    if piece in self.vocab:
                        own.append(self.vocab[piece])
                        at = end
                        break
                else:
                    own = [100]
                    break
            out += own
        return [101] + out[:30] + [102]

    def norm(self, x, name):
        x = x - x.mean(-1, keepdims=True)
        x /= np.sqrt((x * x).mean(-1, keepdims=True) + 1e-12)
        return x * self.t[name + ".weight"] + self.t[name + ".bias"]

    def line(self, x, name):
        return x @ self.t[name + ".weight"].T + self.t[name + ".bias"]

    def same_length(self, ids):
        t = self.t
        n, long = ids.shape
        x = t["embeddings.word_embeddings.weight"][ids] + t["embeddings.position_embeddings.weight"][:long] + t["embeddings.token_type_embeddings.weight"][0]
        x = self.norm(x, "embeddings.LayerNorm")
        for i in range(self.layers):
            p = f"encoder.layer.{i}."
            q, k, v = [self.line(x, p + "attention.self." + w).reshape(n, long, self.heads, -1).transpose(0, 2, 1, 3) for w in ("query", "key", "value")]
            a = q @ k.transpose(0, 1, 3, 2) / np.float32(q.shape[-1] ** 0.5)
            a = np.exp(a - a.max(-1, keepdims=True))
            a /= a.sum(-1, keepdims=True)
            y = (a @ v).transpose(0, 2, 1, 3).reshape(n, long, -1)
            x = self.norm(x + self.line(y, p + "attention.output.dense"), p + "attention.output.LayerNorm")
            y = self.line(gelu(self.line(x, p + "intermediate.dense")), p + "output.dense")
            x = self.norm(x + y, p + "output.LayerNorm")
        return x[:, 0] if self.first else x.mean(1)

    def __call__(self, sentences):
        """`sentences` are lists of words. Always the same distance from zero."""
        ids = [self.pieces(s) for s in sentences]
        out = np.zeros((len(ids), self.t["embeddings.word_embeddings.weight"].shape[1]), np.float32)
        by = {}
        for i, x in enumerate(ids):
            by.setdefault(len(x), []).append(i)
        for own in by.values():
            for a in range(0, len(own), 256):
                part = own[a : a + 256]
                out[part] = self.same_length(np.array([ids[i] for i in part]))
        return out / np.maximum(np.linalg.norm(out, axis=1, keepdims=True), 1e-9)
