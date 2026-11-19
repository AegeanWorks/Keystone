"""Transform math helpers for the local web console.

These pure functions compute parent inverses, basis-derived rotations and
group transforms. They are kept separate from the large scene-edit module.
"""

from __future__ import annotations

import math

from keystone.math3d import Quat, Vec3
from keystone.scene import Node, Transform


def _parent_linear_inverse(node: Node) -> tuple[tuple[float, ...], ...]:
    if node.parent is None:
        return ((1.0, 0.0, 0.0), (0.0, 1.0, 0.0), (0.0, 0.0, 1.0))
    matrix = list(node.parent.world_matrix().flat())
    a, b, c = matrix[0], matrix[4], matrix[8]
    d, e, f = matrix[1], matrix[5], matrix[9]
    g, h, i = matrix[2], matrix[6], matrix[10]
    determinant = a * (e * i - f * h) - b * (d * i - f * g) + c * (d * h - e * g)
    if abs(determinant) < 1e-12:
        raise ValueError("cannot move a node below a zero-scale parent")
    inverse = 1.0 / determinant
    return (
        (
            (e * i - f * h) * inverse,
            (c * h - b * i) * inverse,
            (b * f - c * e) * inverse,
        ),
        (
            (f * g - d * i) * inverse,
            (a * i - c * g) * inverse,
            (c * d - a * f) * inverse,
        ),
        (
            (d * h - e * g) * inverse,
            (b * g - a * h) * inverse,
            (a * e - b * d) * inverse,
        ),
    )


def _world_position(node: Node) -> Vec3:
    matrix = list(node.world_matrix().flat())
    return Vec3(matrix[12], matrix[13], matrix[14])


def _quat_from_basis(x: Vec3, y: Vec3, z: Vec3) -> Quat:
    m00, m01, m02 = x.x, y.x, z.x
    m10, m11, m12 = x.y, y.y, z.y
    m20, m21, m22 = x.z, y.z, z.z
    trace = m00 + m11 + m22
    if trace > 0.0:
        scale = math.sqrt(trace + 1.0) * 2.0
        return Quat(
            0.25 * scale,
            (m21 - m12) / scale,
            (m02 - m20) / scale,
            (m10 - m01) / scale,
        ).normalized()
    if m00 > m11 and m00 > m22:
        scale = math.sqrt(1.0 + m00 - m11 - m22) * 2.0
        return Quat(
            (m21 - m12) / scale,
            0.25 * scale,
            (m01 + m10) / scale,
            (m02 + m20) / scale,
        ).normalized()
    if m11 > m22:
        scale = math.sqrt(1.0 + m11 - m00 - m22) * 2.0
        return Quat(
            (m02 - m20) / scale,
            (m01 + m10) / scale,
            0.25 * scale,
            (m12 + m21) / scale,
        ).normalized()
    scale = math.sqrt(1.0 + m22 - m00 - m11) * 2.0
    return Quat(
        (m10 - m01) / scale,
        (m02 + m20) / scale,
        (m12 + m21) / scale,
        0.25 * scale,
    ).normalized()


def _parent_rotation(node: Node) -> Quat:
    if node.parent is None:
        return Quat()
    matrix = list(node.parent.world_matrix().flat())
    x = Vec3(matrix[0], matrix[1], matrix[2]).normalized()
    raw_y = Vec3(matrix[4], matrix[5], matrix[6])
    y = (raw_y - x * x.dot(raw_y)).normalized()
    z = x.cross(y).normalized()
    return _quat_from_basis(x, y, z)


def _world_to_local_position(node: Node, position: Vec3) -> Vec3:
    if node.parent is None:
        return position
    matrix = list(node.parent.world_matrix().flat())
    offset = [
        position.x - matrix[12],
        position.y - matrix[13],
        position.z - matrix[14],
    ]
    inverse = _parent_linear_inverse(node)
    return Vec3(
        inverse[0][0] * offset[0]
        + inverse[0][1] * offset[1]
        + inverse[0][2] * offset[2],
        inverse[1][0] * offset[0]
        + inverse[1][1] * offset[1]
        + inverse[1][2] * offset[2],
        inverse[2][0] * offset[0]
        + inverse[2][1] * offset[1]
        + inverse[2][2] * offset[2],
    )


def _apply_group_transform(
    node: Node,
    pivot: Vec3,
    rotation: Quat | None,
    scale: tuple[float, float, float] | None,
) -> None:
    world = _world_position(node)
    offset = world - pivot
    if rotation is not None:
        offset = rotation.rotate(offset)
    if scale is not None:
        offset = Vec3(
            offset.x * scale[0],
            offset.y * scale[1],
            offset.z * scale[2],
        )
    new_world = pivot + offset
    transform = node.transform
    rotation_value = transform.rotation
    if rotation is not None:
        parent_rotation = _parent_rotation(node)
        rotation_value = (
            parent_rotation.conjugate()
            * rotation
            * parent_rotation
            * transform.rotation
        ).normalized()
    scale_value = transform.scale
    if scale is not None:
        scale_value = Vec3(
            scale_value.x * scale[0],
            scale_value.y * scale[1],
            scale_value.z * scale[2],
        )
    node.transform = Transform(
        _world_to_local_position(node, new_world),
        rotation_value,
        scale_value,
    )
