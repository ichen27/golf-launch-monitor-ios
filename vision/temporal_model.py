"""Train on chronological measured RGB features. Export plain numerical trees."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import numpy as np
from sklearn.ensemble import ExtraTreesClassifier

from vision.temporal_features import HISTORY, STATES, STRIKE, peaks, window
from vision.temporal_sequences import PANELS, labels
from vision.temporal_stream import checksum, read, write

MODELS = {"single": (0,), "temporal": HISTORY}
THRESHOLDS = np.arange(15, 91, 5) / 100


def sample(state, rng):
    """Keep transitions dense, thin stationary periods without class repetition."""
    keep = []
    for label, limit in enumerate((12, 18, 16, 20, 16, 16)):
        k = np.flatnonzero(state == label)
        keep.extend(rng.choice(k, limit, replace=False) if len(k) > limit else k)
    # A ball lifted after a whiff resembles a launch. Retain the edges of
    # every placement/removal as hard negatives, even in long empty runs.
    empty = state == STATES.index("empty")
    boundary = np.flatnonzero(empty[1:] != empty[:-1]) + 1
    for offset in range(-5, 7):
        ids = boundary + offset
        ids = ids[(ids >= 0) & (ids < len(state))]
        keep.extend(ids[empty[ids]])
    return np.unique(keep).astype(int)


def sensor_floor(raw, rng):
    """Perturb training-only measurements to reduce reliance on identical holds.

    Mean and max absolute color changes have a nonzero noise floor in phone
    videos. These ranges are engineering assumptions, not calibrated noise.
    """
    if raw.shape[1] != 33:
        raise ValueError("Wrong camera feature layout")
    x = raw.copy()
    base = rng.uniform(0.002, 0.023)
    for columns, scale in (
        ([8, 14, 20, 22, 25, 27, 29, 31], 1),
        ([24, 26, 28, 30, 32], 3.5),
    ):
        floor = base * scale * rng.uniform(0.5, 1.5, (len(raw), len(columns)))
        x[:, columns] = np.hypot(x[:, columns], floor)
    jitter = rng.uniform(0.0005, 0.009)
    x[:, 4:22:6] += rng.normal(0, jitter, (len(raw), 3))
    x[:, 0] = np.maximum(0, x[:, 0] + rng.normal(0, jitter, len(raw)))
    return x


def training(root, index):
    rng = np.random.default_rng(3481)
    chunks = []
    states = []
    for code, meta in sorted(index.items()):
        if meta["split"] != "train":
            continue
        src = root / "streams/train" / (code + ".npz")
        actions = read(root / "keys/train" / (meta["family"] + ".json"))
        for panel in PANELS:
            with np.load(
                root / "features/train" / panel / src.name, allow_pickle=False
            ) as f:
                raw = f["raw"]
            state = labels(actions, panel, src)
            if len(raw) != len(state):
                raise ValueError("Wrong target length")
            if rng.random() < 0.6:
                raw = sensor_floor(raw, rng)
            pick = sample(state, rng)
            chunks.append(window(raw)[pick])
            states.append(state[pick])
    return np.concatenate(chunks), np.concatenate(states)


def export(path, forest):
    """Avoid pickle in the fitted artifact. Left/right links are local indices."""
    if forest.classes_.tolist() != list(range(len(STATES))):
        raise ValueError("Missing state")
    data = {}
    for i, tree in enumerate(forest.estimators_):
        node = tree.tree_
        data[str(i)] = np.column_stack(
            [
                node.children_left,
                node.children_right,
                node.feature,
                node.threshold,
                node.value[:, 0, :],
            ]
        )
    with path.open("xb") as file:
        np.savez_compressed(file, **data)


class Forest:
    def __init__(self, file):
        with np.load(file, allow_pickle=False) as weights:
            self.trees = [weights[str(j)] for j in range(len(weights.files))]
        if not self.trees:
            raise ValueError("Empty forest")
        nodes = []
        roots = []
        base = 0
        for data in self.trees:
            if (
                data.ndim != 2
                or data.shape[1] != 4 + len(STATES)
                or len(data) == 0
                or not np.isfinite(data).all()
            ):
                raise ValueError("Invalid nodes")
            n = len(data)
            children = data[:, :2]
            leaves = children[:, 0] == -1
            if (
                np.any(data[:, :3] != np.floor(data[:, :3]))
                or np.any(children[leaves] != -1)
                or np.any(children >= n)
                or np.any(children[~leaves] <= np.arange(n)[~leaves, None])
                or np.any(data[~leaves, 2] < 0)
                or np.any(data[leaves, 4:] < 0)
                or not np.allclose(data[leaves, 4:].sum(1), 1)
            ):
                raise ValueError("Invalid tree edges or values")
            roots.append(base)
            children[leaves] = np.arange(n)[leaves, None]
            data[leaves, 2] = 0
            children += base
            nodes.append(data)
            base += len(data)
        data = np.concatenate(nodes)
        self.roots = np.array(roots, dtype=np.int32)
        self.left, self.right, self.feature = data[:, :3].T.astype("i4")
        self.threshold = np.ascontiguousarray(data[:, 3])
        self.prob = np.ascontiguousarray(data[:, 4:])
        self.width = int(self.feature.max()) + 1

    def predict(self, x):
        if x.ndim != 2 or x.shape[1] < self.width or not np.isfinite(x).all():
            raise ValueError("Invalid temporal measurements")
        x = np.ascontiguousarray(x, dtype="f")
        rows = np.arange(len(x))[:, None]
        idx = np.broadcast_to(self.roots, (len(x), len(self.roots)))
        for _ in range(16):
            idx = np.where(
                x[rows, self.feature[idx]] <= self.threshold[idx],
                self.left[idx],
                self.right[idx],
            )
        if not np.all(idx == self.left[idx]):
            raise ValueError("Tree exceeds allowed depth")
        return self.prob[idx].mean(1)


def fit(root):
    from vision.scene_policy import deprecated

    deprecated("temporal_model.fit")


def _fit_archived(root):
    protocol = root / "protocol"
    if read(protocol / "coverage.json")["test_fraction"] != 0.15:
        raise ValueError("Expected a verified 15% holdout")
    index = read(protocol / "streams.json")
    if len(index) != 2340:
        raise ValueError("Incomplete feature audit")
    # Recheck held-out assignment and the actual input bytes used for fitting.
    for m in read(protocol / "features.json"):
        if m["split"] != "train":
            continue
        if (
            checksum(root / "features/train" / m["panel"] / (m["file"] + ".npz"))
            != m["features"]
        ):
            raise ValueError("Training measurements changed")
    model = root / "models"
    model.mkdir(exist_ok=False)
    x, y = training(root, index)
    if not np.isfinite(x).all():
        raise ValueError("Unusable observations")
    stats = dict(
        rows=len(y), states=dict(zip(STATES, np.bincount(y).tolist(), strict=True))
    )
    for name, h in MODELS.items():
        values = x if h == HISTORY else x[:, : x.shape[1] // (len(HISTORY) + 3)]
        learner = ExtraTreesClassifier(
            n_estimators=48,
            max_depth=16,
            min_samples_leaf=3,
            random_state=721,
            max_features="sqrt",
            n_jobs=2,
        )
        learner.fit(values, y)
        path = model / (name + ".npz")
        export(path, learner)
        restored = Forest(path)
        sample_x = values[::131]
        if not np.allclose(
            restored.predict(sample_x), learner.predict_proba(sample_x), atol=1e-10
        ):
            raise ValueError("Reload mismatch")
        stats[name] = dict(
            bytes=path.stat().st_size, features=values.shape[1], sha256=checksum(path)
        )
        print(name, stats[name], flush=True)
    write(model / "training.json", stats)


def tune(root):
    """Use only the synthetic development panel to choose a notification threshold."""
    index = read(root / "protocol/streams.json")
    results = {}
    for name, history in MODELS.items():
        model = Forest(root / "models" / (name + ".npz"))
        counts = np.zeros((len(THRESHOLDS), 3), int)
        for code, s in index.items():
            if s["split"] != "dev":
                continue
            actions = read(root / "keys/dev" / (s["family"] + ".json"))
            truth = []
            start = 0
            for a in actions:
                if a["kind"] == "strike":
                    truth.append(a["frame"] + start)
                start += a["frames"]
            for panel in PANELS:
                with np.load(
                    root / "features/dev" / panel / (code + ".npz"), allow_pickle=False
                ) as data:
                    prob = model.predict(window(data["raw"], history))[:, STRIKE]
                for j, threshold in enumerate(THRESHOLDS):
                    alerts = np.array(list(peaks(prob, threshold)))
                    detected = sum(
                        np.any((alerts >= k - 2) & (alerts <= k + 32)) for k in truth
                    )
                    counts[j] += [
                        detected,
                        len(truth) - detected,
                        len(alerts) - detected,
                    ]
        loss = counts[:, 1] + 3 * counts[:, 2]
        choice = np.where(loss == loss.min())[0][-1]
        results[name] = dict(
            threshold=float(THRESHOLDS[choice]),
            counts=counts.tolist(),
            selected=counts[choice].tolist(),
            grid=THRESHOLDS.tolist(),
        )
    write(root / "models/thresholds.json", results)
    return results


if __name__ == "__main__":
    import argparse
    from pathlib import Path

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    args = parser.parse_args()
    fit(args.root)
    print(tune(args.root))
