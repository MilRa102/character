import json
import math
import struct
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import generate_fen


def read_glb(path):
    data = path.read_bytes()
    magic, version, length = struct.unpack_from("<4sII", data)
    if (magic, version, length) != (b"glTF", 2, len(data)):
        raise ValueError(f"{path} is not a valid GLB 2.0 container")
    json_length, json_type = struct.unpack_from("<II", data, 12)
    if json_type != 0x4E4F534A:
        raise ValueError("Missing GLB JSON chunk")
    document = json.loads(data[20 : 20 + json_length])
    binary_offset = 20 + json_length
    binary_length, binary_type = struct.unpack_from("<II", data, binary_offset)
    if binary_type != 0x004E4942:
        raise ValueError("Missing GLB binary chunk")
    binary = data[binary_offset + 8 : binary_offset + 8 + binary_length]
    return document, binary


def accessor_data(document, binary, accessor):
    view = document["bufferViews"][accessor["bufferView"]]
    offset = view.get("byteOffset", 0) + accessor.get("byteOffset", 0)
    components = {"SCALAR": 1, "VEC3": 3, "VEC4": 4}[accessor["type"]]
    code = {5123: "H", 5126: "f"}[accessor["componentType"]]
    return struct.unpack_from(f"<{accessor['count'] * components}{code}", binary, offset)


class FenGeneratorTests(unittest.TestCase):
    def assert_model_value_equal(self, actual, expected):
        if isinstance(actual, dict) and isinstance(expected, dict):
            self.assertEqual(actual.keys(), expected.keys())
            for key in actual:
                self.assert_model_value_equal(actual[key], expected[key])
        elif isinstance(actual, list) and isinstance(expected, list):
            self.assertEqual(len(actual), len(expected))
            for first, second in zip(actual, expected):
                self.assert_model_value_equal(first, second)
        elif isinstance(actual, float) or isinstance(expected, float):
            self.assertTrue(math.isclose(actual, expected, rel_tol=1e-6, abs_tol=1e-7))
        else:
            self.assertEqual(actual, expected)

    def test_generated_geometry_matches_checked_in_model(self):
        test = self

        class CheckedBuilder(generate_fen.GlbBuilder):
            def geometry(self, name, positions, normals, indices, colors=None):
                test.assertEqual(len(indices) % 3, 0, name)
                for a, b, c in zip(indices[::3], indices[1::3], indices[2::3]):
                    u = [positions[b][i] - positions[a][i] for i in range(3)]
                    v = [positions[c][i] - positions[a][i] for i in range(3)]
                    cross = (
                        u[1] * v[2] - u[2] * v[1],
                        u[2] * v[0] - u[0] * v[2],
                        u[0] * v[1] - u[1] * v[0],
                    )
                    area = math.sqrt(sum(value * value for value in cross))
                    test.assertGreater(area, 1e-10, name)
                    facing = sum(
                        cross[i] * (normals[a][i] + normals[b][i] + normals[c][i])
                        for i in range(3)
                    )
                    test.assertGreater(facing, 0.0, name)
                super().geometry(name, positions, normals, indices, colors)

        with tempfile.TemporaryDirectory() as directory:
            generated_path = Path(directory) / "fen.glb"
            with patch.object(generate_fen, "GlbBuilder", CheckedBuilder):
                generate_fen.build_fen(generated_path)
            actual, actual_binary = read_glb(generated_path)

        expected, expected_binary = read_glb(generate_fen.DEFAULT_OUTPUT)
        self.assert_model_value_equal(actual, expected)
        for actual_accessor, expected_accessor in zip(actual["accessors"], expected["accessors"]):
            actual_values = accessor_data(actual, actual_binary, actual_accessor)
            expected_values = accessor_data(expected, expected_binary, expected_accessor)
            for index, (first, second) in enumerate(zip(actual_values, expected_values)):
                self.assertTrue(
                    math.isclose(first, second, rel_tol=1e-6, abs_tol=1e-7),
                    f"Generated model differs at accessor value {index}",
                )

    def test_invalid_outline_is_rejected(self):
        with self.assertRaises(ValueError):
            generate_fen.extruded_shape([(0, 0), (1, 0), (2, 0)], 0.1)
        with self.assertRaises(ValueError):
            generate_fen.extruded_shape([(0, 0), (1, 0), (0, 1)], 0.0)


if __name__ == "__main__":
    unittest.main()
