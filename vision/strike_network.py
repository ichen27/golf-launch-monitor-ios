"""Export small PyTorch networks for the post-burst Strike evaluator.

No pickle or Python runtime on device. The caller owns input normalization and
the physical units of each output. The Swift operator set is intentionally small.
"""

import math


def export_network(model, side=0, channels=1):
    from torch import nn

    if not isinstance(model, nn.Sequential):
        raise TypeError("Expected a sequential network")
    if not (0 <= side <= 128 and 1 <= channels <= 64):
        raise ValueError("Invalid image dimensions")
    layers = []
    width = side
    size = side * side * channels
    inputs = size
    for m in model:
        if isinstance(m, nn.Flatten):
            if m.start_dim != 1 or m.end_dim != -1:
                raise ValueError("Only batch-preserving flatten is supported")
            width = 0
            continue
        if isinstance(m, nn.Conv2d):
            k, stride, pad = m.kernel_size[0], m.stride[0], m.padding[0]
            if not (
                width
                and channels == m.in_channels
                and m.groups == 1
                and m.dilation == (1, 1)
                and m.padding_mode == "zeros"
                and m.kernel_size == (k, k)
                and k in (1, 3, 5)
                and m.stride == (stride, stride)
                and stride in (1, 2)
                and m.padding == (pad, pad)
                and pad in (0, k // 2)
            ):
                raise ValueError("Unsupported convolution")
            channels = m.out_channels
            width = (width + 2 * pad - k) // stride + 1
            size = width * width * channels
            layer = dict(op="conv", kernel=k, stride=stride, pad=pad)
        elif isinstance(m, (nn.MaxPool2d, nn.AvgPool2d)):
            if not (
                width >= 2
                and m.kernel_size in (2, (2, 2))
                and m.stride in (2, (2, 2))
                and m.padding in (0, (0, 0))
                and not m.ceil_mode
                and getattr(m, "dilation", 1) in (1, (1, 1))
                and not getattr(m, "return_indices", False)
                and getattr(m, "divisor_override", None) is None
            ):
                raise ValueError("Expected nonoverlapping 2x2 pools")
            width //= 2
            size = width * width * channels
            layer = dict(op="max" if isinstance(m, nn.MaxPool2d) else "avg")
        elif isinstance(m, nn.Linear):
            if not inputs:
                inputs = size = m.in_features
            if width or m.in_features != size:
                raise ValueError("Invalid linear input shape")
            size = m.out_features
            layer = dict(op="dense")
        elif isinstance(m, (nn.ReLU, nn.Tanh, nn.Sigmoid)):
            layer = dict(op=type(m).__name__.lower())
        else:
            raise ValueError(f"Unsupported layer: {type(m).__name__}")
        if isinstance(m, (nn.Conv2d, nn.Linear)):
            layer["weights"] = m.weight.detach().cpu().flatten().tolist()
            layer["bias"] = (
                m.bias.detach().cpu().tolist()
                if m.bias is not None
                else [0.0] * m.weight.shape[0]
            )
            if not all(math.isfinite(v) for v in layer["weights"] + layer["bias"]):
                raise ValueError("Nonfinite parameters")
        layers.append(layer)
    if not inputs or not layers or size < 1:
        raise ValueError("Empty network")
    return dict(version=1, inputs=inputs, side=side, outputs=size, layers=layers)
