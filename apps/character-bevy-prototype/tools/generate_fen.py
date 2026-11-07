#!/usr/bin/env python3
"""Generate the editable first 3D blockout of Fen as a self-contained GLB."""

import argparse
import json
import math
import struct
from pathlib import Path


DEFAULT_OUTPUT = Path(__file__).resolve().parents[1] / "assets" / "fen-blockout.glb"


class GlbBuilder:
    def __init__(self):
        self.data = bytearray()
        self.views = []
        self.accessors = []
        self.geometries = {}
        self.materials = []
        self.meshes = []
        self.mesh_cache = {}
        self.nodes = []

    def accessor(self, values, component_type, kind, target, bounds=False):
        while len(self.data) % 4:
            self.data.append(0)
        offset = len(self.data)
        width = {"SCALAR": 1, "VEC3": 3, "VEC4": 4}[kind]
        flattened = [item for value in values for item in (value if width > 1 else [value])]
        code = {5123: "H", 5126: "f"}[component_type]
        self.data.extend(struct.pack(f"<{len(flattened)}{code}", *flattened))
        view = len(self.views)
        self.views.append(
            {
                "buffer": 0,
                "byteOffset": offset,
                "byteLength": len(self.data) - offset,
                "target": target,
            }
        )
        accessor = {
            "bufferView": view,
            "componentType": component_type,
            "count": len(values),
            "type": kind,
        }
        if bounds:
            accessor["min"] = [min(value[i] for value in values) for i in range(width)]
            accessor["max"] = [max(value[i] for value in values) for i in range(width)]
        index = len(self.accessors)
        self.accessors.append(accessor)
        return index

    def geometry(self, name, positions, normals, indices, colors=None):
        if len(positions) != len(normals) or (colors and len(colors) != len(positions)):
            raise ValueError(f"{name}: mismatched vertex attributes")
        if max(indices) >= len(positions) or len(positions) > 65535:
            raise ValueError(f"{name}: invalid indices")
        attributes = {
            "POSITION": self.accessor(positions, 5126, "VEC3", 34962, bounds=True),
            "NORMAL": self.accessor(normals, 5126, "VEC3", 34962),
        }
        if colors is not None:
            attributes["COLOR_0"] = self.accessor(colors, 5126, "VEC4", 34962)
        self.geometries[name] = (
            attributes,
            self.accessor(indices, 5123, "SCALAR", 34963),
        )

    def material(self, name, color, *, unlit=False, emissive=None, blend=False):
        material = {
            "name": name,
            "pbrMetallicRoughness": {
                "baseColorFactor": [*color, 1.0],
                "metallicFactor": 0.0,
                "roughnessFactor": 0.9,
            },
        }
        if unlit:
            material["extensions"] = {"KHR_materials_unlit": {}}
        if emissive:
            material["emissiveFactor"] = emissive
        if blend:
            material["alphaMode"] = "BLEND"
            material["doubleSided"] = True
        index = len(self.materials)
        self.materials.append(material)
        return index

    def mesh(self, geometry, material):
        key = (geometry, material)
        if key not in self.mesh_cache:
            attributes, indices = self.geometries[geometry]
            self.mesh_cache[key] = len(self.meshes)
            self.meshes.append(
                {
                    "name": f"{geometry}_{self.materials[material]['name']}",
                    "primitives": [
                        {"attributes": attributes, "indices": indices, "material": material}
                    ],
                }
            )
        return self.mesh_cache[key]

    def node(
        self,
        name,
        parent=None,
        *,
        geometry=None,
        material=None,
        position=None,
        scale=None,
        rotation=None,
    ):
        node = {"name": name}
        if geometry is not None:
            node["mesh"] = self.mesh(geometry, material)
        if position is not None:
            node["translation"] = list(position)
        if scale is not None:
            node["scale"] = list(scale)
        if rotation is not None:
            node["rotation"] = list(rotation)
        index = len(self.nodes)
        self.nodes.append(node)
        if parent is not None:
            self.nodes[parent].setdefault("children", []).append(index)
        return index

    def write(self, output):
        document = {
            "asset": {"version": "2.0", "generator": "character Fen blockout"},
            "extensionsUsed": ["KHR_materials_unlit"],
            "scene": 0,
            "scenes": [{"name": "Fen", "nodes": [0]}],
            "nodes": self.nodes,
            "meshes": self.meshes,
            "materials": self.materials,
            "buffers": [{"byteLength": len(self.data)}],
            "bufferViews": self.views,
            "accessors": self.accessors,
        }
        text = json.dumps(document, separators=(",", ":"), ensure_ascii=False).encode("utf-8")
        text += b" " * (-len(text) % 4)
        binary = bytes(self.data) + b"\0" * (-len(self.data) % 4)
        length = 12 + 8 + len(text) + 8 + len(binary)
        output.parent.mkdir(parents=True, exist_ok=True)
        with output.open("wb") as file:
            file.write(struct.pack("<4sII", b"glTF", 2, length))
            file.write(struct.pack("<II", len(text), 0x4E4F534A))
            file.write(text)
            file.write(struct.pack("<II", len(binary), 0x004E4942))
            file.write(binary)


def lerp(a, b, t):
    return tuple(x + (y - x) * t for x, y in zip(a, b))


def sphere(segments=40, rings=24, *, gradient=False):
    positions, normals, indices, colors = [], [], [], []
    for row in range(rings + 1):
        theta = math.pi * row / rings
        for column in range(segments + 1):
            phi = 2.0 * math.pi * column / segments
            point = (math.sin(theta) * math.cos(phi), math.cos(theta), math.sin(theta) * math.sin(phi))
            positions.append(point)
            normals.append(point)
            if gradient:
                color = lerp((0.42, 0.24, 0.95), (0.08, 0.9, 0.92), (point[1] + 1.0) / 2.0)
                colors.append((*color, 1.0))
    for row in range(rings):
        for column in range(segments):
            a = row * (segments + 1) + column
            b = a + segments + 1
            if row:
                indices.extend((a, a + 1, b))
            if row < rings - 1:
                indices.extend((b, a + 1, b + 1))
    return positions, normals, indices, colors if gradient else None


def fox_face():
    source_positions, _, indices, _ = sphere()
    shaped = []
    for x, y, z in source_positions:
        cheek_fullness = math.exp(-(((y + 0.08) / 0.32) ** 2))
        width = 1.0 - 0.24 * max(-y, 0.0) + 0.04 * cheek_fullness
        snout = 0.25 * math.exp(-((x / 0.55) ** 2) - (((y + 0.34) / 0.29) ** 2))
        snout *= max(z, 0.0) ** 2
        shaped.append((x * width, y, z * width + snout))

    accumulated = [[0.0, 0.0, 0.0] for _ in shaped]
    for a, b, c in zip(indices[::3], indices[1::3], indices[2::3]):
        ab = tuple(shaped[b][i] - shaped[a][i] for i in range(3))
        ac = tuple(shaped[c][i] - shaped[a][i] for i in range(3))
        normal = (
            ab[1] * ac[2] - ab[2] * ac[1],
            ab[2] * ac[0] - ab[0] * ac[2],
            ab[0] * ac[1] - ab[1] * ac[0],
        )
        for index in (a, b, c):
            for axis in range(3):
                accumulated[index][axis] += normal[axis]
    normals = []
    for normal, fallback in zip(accumulated, source_positions):
        length = math.sqrt(sum(component * component for component in normal))
        if length <= 1e-12:
            normal = fallback
            length = math.sqrt(sum(component * component for component in normal))
        normals.append(tuple(component / length for component in normal))
    return shaped, normals, indices, None


def triangulate(points):
    def cross(a, b, c):
        return (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])

    def inside(point, a, b, c):
        return all(
            cross(start, end, point) >= -1e-10
            for start, end in ((a, b), (b, c), (c, a))
        )

    remaining = list(range(len(points)))
    triangles = []
    while len(remaining) > 3:
        for i, current in enumerate(remaining):
            previous = remaining[i - 1]
            following = remaining[(i + 1) % len(remaining)]
            a, b, c = points[previous], points[current], points[following]
            if cross(a, b, c) <= 1e-10:
                continue
            if any(
                inside(points[index], a, b, c)
                for index in remaining
                if index not in (previous, current, following)
            ):
                continue
            triangles.append((previous, current, following))
            del remaining[i]
            break
        else:
            raise ValueError("Cannot triangulate the outline")
    triangles.append(tuple(remaining))
    return triangles


def extruded_shape(points, depth):
    if len(points) < 3 or depth <= 0:
        raise ValueError("An extruded outline needs at least three points and positive depth")
    area = sum(
        x1 * y2 - x2 * y1
        for (x1, y1), (x2, y2) in zip(points, points[1:] + points[:1])
    )
    if abs(area) <= 1e-10:
        raise ValueError("Cannot extrude an outline with zero area")
    if area < 0:
        points = list(reversed(points))
    triangles = triangulate(points)
    positions, normals, indices = [], [], []
    for sign in (1, -1):
        start = len(positions)
        positions.extend((x, y, sign * depth / 2) for x, y in points)
        normals.extend([(0.0, 0.0, float(sign))] * len(points))
        for a, b, c in triangles:
            indices.extend(
                (start + a, start + b, start + c)
                if sign == 1
                else (start + a, start + c, start + b)
            )
    for (x1, y1), (x2, y2) in zip(points, points[1:] + points[:1]):
        dx, dy = x2 - x1, y2 - y1
        length = math.hypot(dx, dy)
        normal = (dy / length, -dx / length, 0.0)
        start = len(positions)
        positions.extend(
            [(x1, y1, depth / 2), (x2, y2, depth / 2), (x1, y1, -depth / 2), (x2, y2, -depth / 2)]
        )
        normals.extend([normal] * 4)
        indices.extend((start, start + 2, start + 1, start + 1, start + 2, start + 3))
    return positions, normals, indices, None


def rounded_extruded_shape(points, depth):
    if len(points) < 3 or depth <= 0:
        raise ValueError("A rounded outline needs at least three points and positive depth")
    area = sum(
        x1 * y2 - x2 * y1
        for (x1, y1), (x2, y2) in zip(points, points[1:] + points[:1])
    )
    if abs(area) <= 1e-10:
        raise ValueError("Cannot round an outline with zero area")
    if area < 0:
        points = list(reversed(points))

    center = (
        sum(point[0] for point in points) / len(points),
        sum(point[1] for point in points) / len(points),
    )
    bevel = min(depth * 0.22, 0.045)
    layers = (
        (-depth / 2, 0.82),
        (-depth / 2 + bevel, 0.97),
        (depth / 2 - bevel, 1.0),
        (depth / 2, 0.90),
    )

    def rounded_vertex(x, y, scale, z):
        depth_taper = max(0.18, 1.0 - 0.75 * max(y, 0.0) / 0.78)
        return (
            center[0] + (x - center[0]) * scale,
            center[1] + (y - center[1]) * scale,
            z * depth_taper,
        )

    positions, normals, indices = [], [], []
    for z, scale in layers:
        for x, y in points:
            positions.append(rounded_vertex(x, y, scale, z))
            normals.append((0.0, 0.0, 0.0))

    count = len(points)
    triangles = triangulate(points)
    for z, scale, normal_z in (
        (layers[0][0], layers[0][1], -1.0),
        (layers[-1][0], layers[-1][1], 1.0),
    ):
        start = len(positions)
        positions.extend(rounded_vertex(x, y, scale, z) for x, y in points)
        normals.extend([(0.0, 0.0, normal_z)] * count)
        for a, b, c in triangles:
            indices.extend(
                (start + a, start + c, start + b)
                if normal_z < 0
                else (start + a, start + b, start + c)
            )

    for layer in range(len(layers) - 1):
        upper = layer * count
        lower = (layer + 1) * count
        for index, (x1, y1) in enumerate(points):
            x2, y2 = points[(index + 1) % count]
            length = math.hypot(x2 - x1, y2 - y1)
            side_normal = ((y2 - y1) / length, -(x2 - x1) / length, 0.0)
            start = len(positions)
            positions.extend(
                (
                    positions[lower + index],
                    positions[upper + index],
                    positions[lower + (index + 1) % count],
                    positions[upper + (index + 1) % count],
                )
            )
            normals.extend([side_normal] * 4)
            indices.extend((start, start + 1, start + 2, start + 2, start + 1, start + 3))
    return positions, normals, indices, None


def ellipsoid_surface_mark(points, center_y, radii, offset=0.005, thickness=0.003):
    triangles = triangulate(points)
    radius_x, radius_y, radius_z = radii

    def surface(x, y):
        y += center_y
        depth = max(1e-6, 1.0 - (x / radius_x) ** 2 - (y / radius_y) ** 2)
        z = radius_z * math.sqrt(depth)
        normal = (x / radius_x**2, y / radius_y**2, z / radius_z**2)
        length = math.sqrt(sum(component * component for component in normal))
        return z, tuple(component / length for component in normal)

    count = len(points)
    positions, normals, indices = [], [], []
    for front in (True, False):
        for x, y in points:
            z, normal = surface(x, y)
            positions.append((x, center_y + y, z + offset - (0.0 if front else thickness)))
            normals.append(normal if front else tuple(-component for component in normal))
        for a, b, c in triangles:
            indices.extend(
                (a, b, c) if front else (count + a, count + c, count + b)
            )

    for index, (x1, y1) in enumerate(points):
        x2, y2 = points[(index + 1) % count]
        length = math.hypot(x2 - x1, y2 - y1)
        side_normal = ((y2 - y1) / length, -(x2 - x1) / length, 0.0)
        start = len(positions)
        positions.extend(
            (positions[index], positions[count + index],
             positions[(index + 1) % count], positions[count + (index + 1) % count])
        )
        normals.extend([side_normal] * 4)
        indices.extend((start, start + 1, start + 2, start + 2, start + 1, start + 3))
    return positions, normals, indices, None


def soft_disc(segments=48):
    positions = [(0.0, 0.0, 0.0)]
    normals = [(0.0, 0.0, 1.0)]
    colors = [(0.25, 0.95, 1.0, 0.5)]
    indices = []
    for radius, alpha in ((0.35, 0.32), (0.7, 0.09), (1.0, 0.0)):
        for column in range(segments):
            angle = 2.0 * math.pi * column / segments
            positions.append((radius * math.cos(angle), radius * math.sin(angle), 0.0))
            normals.append((0.0, 0.0, 1.0))
            colors.append((0.25, 0.95, 1.0, alpha))
    for column in range(segments):
        next_column = (column + 1) % segments
        indices.extend((0, 1 + column, 1 + next_column))
        for ring in range(2):
            a = 1 + ring * segments + column
            b = 1 + (ring + 1) * segments + column
            c = 1 + ring * segments + next_column
            d = 1 + (ring + 1) * segments + next_column
            indices.extend((a, b, c, b, d, c))
    return positions, normals, indices, colors


def tail(segments=40, rings=32):
    control = [(0.34, 0.20, -0.24), (1.25, -0.08, -0.27), (1.55, 0.94, -0.30), (1.02, 1.57, -0.22)]
    positions, normals, indices, colors = [], [], [], []
    for row in range(rings + 1):
        t = row / rings
        u = 1.0 - t
        center = tuple(
            u**3 * control[0][i]
            + 3 * u * u * t * control[1][i]
            + 3 * u * t * t * control[2][i]
            + t**3 * control[3][i]
            for i in range(3)
        )
        dx, dy = (
            3 * u * u * (control[1][i] - control[0][i])
            + 6 * u * t * (control[2][i] - control[1][i])
            + 3 * t * t * (control[3][i] - control[2][i])
            for i in range(2)
        )
        length = math.hypot(dx, dy)
        sideways = (dy / length, -dx / length)
        radius = 0.12 * u + 0.43 * math.sin(math.pi * t) ** 0.8
        if t < 0.55:
            color = lerp((0.38, 0.16, 0.93), (0.12, 0.48, 0.95), t / 0.55)
        else:
            color = lerp((0.12, 0.48, 0.95), (0.08, 0.95, 0.86), (t - 0.55) / 0.45)
        for column in range(segments + 1):
            angle = 2.0 * math.pi * column / segments
            c, s = math.cos(angle), math.sin(angle)
            tufts = sum(max(0.0, 1.0 - abs(t - center) / 0.06) for center in (0.22, 0.40, 0.58))
            outer_radius = radius + 0.035 * tufts * max(c, 0.0) ** 4
            positions.append(
                (
                    center[0] + sideways[0] * outer_radius * c,
                    center[1] + sideways[1] * outer_radius * c,
                    center[2] + radius * 0.48 * s,
                )
            )
            normal_length = math.sqrt(c * c + 4.0 * s * s)
            normals.append(
                (sideways[0] * c / normal_length, sideways[1] * c / normal_length, 2.0 * s / normal_length)
            )
            highlight = max(0.0, s) * math.sin(math.pi * t) ** 2
            highlight *= 0.13 * math.exp(-((c - 0.35 * math.sin(7.0 * t)) / 0.26) ** 2)
            colors.append((*lerp(color, (0.65, 1.0, 1.0), highlight), 1.0))
    for row in range(rings):
        for column in range(segments):
            a = row * (segments + 1) + column
            b = a + segments + 1
            indices.extend((a, b, a + 1))
            if row < rings - 1:
                indices.extend((b, b + 1, a + 1))
    dx = control[1][0] - control[0][0]
    dy = control[1][1] - control[0][1]
    length = math.hypot(dx, dy)
    cap = len(positions)
    positions.append(control[0])
    normals.append((-dx / length, -dy / length, 0.0))
    colors.append((0.38, 0.16, 0.93, 1.0))
    for column in range(segments):
        indices.extend((cap, column, column + 1))
    return positions, normals, indices, colors


def build_fen(output):
    builder = GlbBuilder()
    builder.geometry("sphere", *sphere())
    builder.geometry("fox_face", *fox_face())
    builder.geometry("iris", *sphere(gradient=True))
    builder.geometry("tail", *tail())
    builder.geometry("glow", *soft_disc())

    outer_ear = [
        (-0.19, 0.00), (0.14, 0.00), (0.17, 0.12), (0.14, 0.27),
        (0.08, 0.42), (-0.05, 0.59), (-0.25, 0.78), (-0.27, 0.46),
        (-0.28, 0.26), (-0.25, 0.09),
    ]
    inner_ear = [
        (-0.16, 0.08), (0.08, 0.08), (0.10, 0.19), (0.03, 0.36),
        (-0.19, 0.68), (-0.20, 0.40), (-0.21, 0.22),
    ]
    ear_tip = [(-0.25, 0.77), (-0.17, 0.69), (-0.05, 0.49), (-0.12, 0.52), (-0.20, 0.49), (-0.23, 0.43)]
    ear_fur = [(-0.16, 0.10), (0.06, 0.10), (0.02, 0.21), (-0.10, 0.33), (-0.08, 0.24), (-0.19, 0.28)]
    cheek_fan = [
        (-0.025, 0.075), (0.015, 0.115), (0.07, 0.14), (0.125, 0.13),
        (0.18, 0.10), (0.22, 0.065), (0.19, 0.035), (0.23, 0.005),
        (0.18, -0.025), (0.15, -0.065), (0.095, -0.09), (0.045, -0.075),
        (0.005, -0.045), (-0.025, 0.005),
    ]
    cheek_strand = [
        (-0.005, 0.045), (0.04, 0.075), (0.095, 0.09), (0.145, 0.075),
        (0.105, 0.05), (0.155, 0.035), (0.09, 0.025), (0.035, 0.015),
    ]
    eye = [
        (-0.19, -0.06), (-0.16, 0.03), (-0.12, 0.10), (-0.06, 0.15),
        (0.02, 0.16), (0.10, 0.12), (0.15, 0.05), (0.17, -0.05),
        (0.12, -0.11), (0.02, -0.15), (-0.09, -0.13), (-0.16, -0.10),
    ]
    for side, sign in (("left", 1), ("right", -1)):
        for name, points, depth in (
            ("ear", outer_ear, 0.20),
            ("inner_ear", inner_ear, 0.025),
            ("ear_tip", ear_tip, 0.01),
            ("ear_fur", ear_fur, 0.01),
            ("eye", eye, 0.015),
        ):
            make_shape = rounded_extruded_shape if name == "ear" else extruded_shape
            builder.geometry(f"{name}_{side}", *make_shape([(x * sign, y) for x, y in points], depth))
        builder.geometry(
            f"cheek_fan_{side}",
            *rounded_extruded_shape([(x * sign, y) for x, y in cheek_fan], 0.12),
        )
        builder.geometry(
            f"cheek_strand_{side}",
            *extruded_shape([(x * sign, y) for x, y in cheek_strand], 0.01),
        )
    chest = [
        (-0.16, 0.25), (-0.08, 0.29), (0.03, 0.27), (0.16, 0.25),
        (0.21, 0.16), (0.23, 0.08), (0.18, 0.02), (0.20, -0.05),
        (0.15, -0.12), (0.12, -0.19), (0.075, -0.15), (0.0, -0.37),
        (-0.055, -0.23), (-0.11, -0.28), (-0.13, -0.18),
        (-0.20, -0.12), (-0.17, -0.04), (-0.22, 0.04), (-0.19, 0.12),
    ]
    chest_highlight = [
        (-0.16, 0.12), (-0.07, 0.24), (0.10, 0.19), (0.02, 0.06),
        (0.08, 0.08), (0.02, -0.10), (-0.03, -0.26), (-0.09, -0.11),
        (-0.12, -0.14), (-0.14, 0.00),
    ]
    brow = [
        (-0.14, -0.01), (-0.08, 0.025), (0.0, 0.035), (0.09, 0.02),
        (0.14, -0.01), (0.04, 0.005), (-0.05, 0.0),
    ]
    mouth = [
        (-0.05, -0.012), (0.005, 0.008), (0.05, -0.01),
        (0.045, -0.02), (0.005, -0.005), (-0.045, -0.022),
    ]
    star = [
        (0.0, -0.11), (0.025, -0.025), (0.09, 0.0), (0.025, 0.025),
        (0.0, 0.11), (-0.025, 0.025), (-0.09, 0.0), (-0.025, -0.025),
    ]
    builder.geometry("chest", *extruded_shape(chest, 0.025))
    builder.geometry("chest_highlight", *extruded_shape(chest_highlight, 0.01))
    builder.geometry("brow", *extruded_shape(brow, 0.01))
    builder.geometry("mouth", *extruded_shape(mouth, 0.01))
    builder.geometry("star", *ellipsoid_surface_mark(star, 0.26, (0.62, 0.45, 0.39)))

    graphite = builder.material("graphite", (0.075, 0.085, 0.12))
    graphite_light = builder.material("graphite_light", (0.10, 0.11, 0.15))
    fur = builder.material("silver_fur", (0.58, 0.60, 0.70))
    fur_highlight = builder.material("silver_fur_highlight", (0.75, 0.78, 0.85))
    inner = builder.material("inner_ear", (0.37, 0.38, 0.48))
    cheek_detail = builder.material("cheek_detail", (0.16, 0.17, 0.21))
    dark = builder.material("eye_outline", (0.008, 0.014, 0.03))
    sclera = builder.material("eye_white", (0.62, 0.78, 0.83), unlit=True)
    pupil = builder.material("pupil", (0.012, 0.026, 0.06), unlit=True)
    white = builder.material("eye_glint", (1.0, 1.0, 1.0), unlit=True)
    iris = builder.material("iris", (1.0, 1.0, 1.0), unlit=True)
    tail_material = builder.material("tail_gradient", (1.0, 1.0, 1.0), emissive=(0.01, 0.04, 0.05))
    glow = builder.material("forehead_glow", (0.13, 0.95, 0.98), unlit=True)
    halo = builder.material("soft_halo", (1.0, 1.0, 1.0), unlit=True, blend=True)

    root = builder.node("Fen")
    builder.node("tail", root, geometry="tail", material=tail_material)
    builder.node(
        "body", root, geometry="sphere", material=graphite,
        position=(0, 0.58, -0.02), scale=(0.44, 0.55, 0.36),
    )
    for sign, side in ((-1, "left"), (1, "right")):
        builder.node(
            f"{side}_haunch", root, geometry="sphere", material=graphite_light,
            position=(sign * 0.31, 0.34, 0.00), scale=(0.29, 0.33, 0.30),
        )
        builder.node(
            f"{side}_front_upper_leg", root, geometry="sphere", material=graphite,
            position=(sign * 0.15, 0.53, 0.20), scale=(0.16, 0.27, 0.16),
            rotation=(-0.10, 0.0, 0.0, 0.995),
        )
        builder.node(
            f"{side}_front_lower_leg", root, geometry="sphere", material=graphite,
            position=(sign * 0.15, 0.27, 0.29), scale=(0.11, 0.20, 0.12),
            rotation=(-0.08, 0.0, 0.0, 0.997),
        )
        builder.node(
            f"{side}_front_paw", root, geometry="sphere", material=graphite_light,
            position=(sign * 0.15, 0.085, 0.36), scale=(0.16, 0.085, 0.21),
        )
        builder.node(
            f"{side}_back_paw", root, geometry="sphere", material=graphite,
            position=(sign * 0.37, 0.09, 0.17), scale=(0.17, 0.09, 0.19),
        )
    builder.node(
        "chest_volume", root, geometry="sphere", material=fur,
        position=(0, 0.81, 0.22), scale=(0.27, 0.34, 0.14),
    )
    builder.node("chest_fur", root, geometry="chest", material=fur, position=(0, 0.81, 0.35))
    builder.node(
        "chest_highlight", root, geometry="chest_highlight",
        material=fur_highlight, position=(0, 0.81, 0.37),
    )

    head = builder.node("head", root, position=(0, 1.25, 0.02))
    for sign, side in ((-1, "left"), (1, "right")):
        outward = -sign * math.radians(8)
        yaw = math.radians(-18)
        ear_rotation = (
            -math.sin(yaw / 2) * math.sin(outward / 2),
            math.sin(yaw / 2) * math.cos(outward / 2),
            math.cos(yaw / 2) * math.sin(outward / 2),
            math.cos(yaw / 2) * math.cos(outward / 2),
        )
        ear = builder.node(
            f"{side}_ear", head, position=(sign * 0.37, 0.19, -0.15),
            rotation=ear_rotation,
        )
        builder.node(f"{side}_ear_outer", ear, geometry=f"ear_{side}", material=graphite)
        builder.node(
            f"{side}_ear_inner", ear, geometry=f"inner_ear_{side}",
            material=inner, position=(0, 0, 0.11),
        )
        builder.node(f"{side}_ear_tip", ear, geometry=f"ear_tip_{side}", material=fur, position=(0, 0, 0.128))
        builder.node(f"{side}_ear_fur", ear, geometry=f"ear_fur_{side}", material=fur, position=(0, 0, 0.128))
    builder.node("face", head, geometry="fox_face", material=graphite_light, scale=(0.62, 0.45, 0.39))
    for sign, side in ((-1, "left"), (1, "right")):
        cheek = builder.node(
            f"{side}_cheek_fan", head, geometry=f"cheek_fan_{side}",
            material=graphite_light, position=(sign * 0.36, -0.13, 0.30),
        )
        builder.node(
            f"{side}_cheek_strand", cheek, geometry=f"cheek_strand_{side}",
            material=cheek_detail, position=(0, 0, 0.067),
        )
        eye = builder.node(f"{side}_eye", head, position=(sign * 0.23, 0.035, 0.39))
        builder.node(f"{side}_eye_outline", eye, geometry=f"eye_{side}", material=dark)
        builder.node(
            f"{side}_sclera", eye, geometry=f"eye_{side}", material=sclera,
            position=(0, -0.01, 0.012), scale=(0.86, 0.85, 1.0),
        )
        builder.node(
            f"{side}_iris", eye, geometry="iris", material=iris,
            position=(0, -0.015, 0.022), scale=(0.105, 0.12, 0.025),
        )
        builder.node(
            f"{side}_pupil", eye, geometry="sphere", material=pupil,
            position=(0, 0.005, 0.045), scale=(0.052, 0.085, 0.014),
        )
        builder.node(
            f"{side}_glint", eye, geometry="sphere", material=white,
            position=(-0.030, 0.065, 0.058), scale=(0.023, 0.023, 0.010),
        )
        builder.node(
            f"{side}_small_glint", eye, geometry="sphere", material=white,
            position=(0.035, -0.055, 0.056), scale=(0.010, 0.010, 0.008),
        )
        builder.node(
            f"{side}_brow", head, geometry="brow", material=fur,
            position=(sign * 0.23, 0.225, 0.37), scale=(0.8, 0.8, 1.0),
        )
    builder.node(
        "nose", head, geometry="sphere", material=dark,
        position=(0.035, -0.13, 0.49), scale=(0.05, 0.035, 0.027),
    )
    builder.node("mouth", head, geometry="mouth", material=dark, position=(0.035, -0.23, 0.405))
    builder.node(
        "forehead_halo", head, geometry="glow", material=halo,
        position=(0, 0.26, 0.32), scale=(0.14, 0.14, 1.0),
    )
    builder.node("forehead_star", head, geometry="star", material=glow)
    builder.write(output)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, default=DEFAULT_OUTPUT)
    arguments = parser.parse_args()
    build_fen(arguments.output)
    print(f"Generated {arguments.output}")


if __name__ == "__main__":
    main()
