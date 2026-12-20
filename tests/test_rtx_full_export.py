import unittest
from importlib.util import find_spec

from vision.rtx_ball_export import reference
from vision.rtx_full_export import ADAPTERS, adapt


class NativeAdaptersTests(unittest.TestCase):
    def test_full_size_camera_inputs_use_existing_model_keys(self):
        self.assertEqual(
            {file: (view, key, shape) for file, view, _, key, shape in ADAPTERS},
            {
                "PortraitSetup": ("behind", "pixels", (1, 1, 32, 32)),
                "PortraitDense": ("behind", "pixels", (1, 2, 96, 232)),
                "PortraitPrecision": ("behind", "pixels", (1, 2, 32, 32)),
                "BallNet": ("trail", "patch", (1, 3, 32, 32)),
                "DenseBall": ("trail", "pair", (1, 6, 270, 480)),
                "PrecisionNet": ("trail", "pair", (1, 6, 32, 32)),
            },
        )

    @unittest.skipUnless(find_spec("torch"), "Requires Torch")
    def test_color_and_grayscale_adapters_match_native_forward_pass(self):
        import torch

        from vision.models.active.ball import BallNet, DenseBall, PrecisionNet

        torch.set_num_threads(2)
        classes = dict(
            Setup=BallNet,
            BallNet=BallNet,
            DenseBall=DenseBall,
            PrecisionNet=PrecisionNet,
        )
        with torch.no_grad():
            for file, view, name, _, shape in ADAPTERS:
                with self.subTest(file=file):
                    net = classes[name]().eval()
                    pixels = torch.randint(0, 256, shape).float()
                    expected = pixels
                    if shape[1] == 2:
                        expected = pixels.repeat_interleave(3, 1)
                    result = adapt(net, view, name)(pixels)
                    if name == "PrecisionNet":
                        result[:, 3:] = result[:, 3:].clamp(-4.5, 2)
                    torch.testing.assert_close(result, reference(net, name, expected))
