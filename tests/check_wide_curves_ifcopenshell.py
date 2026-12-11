#!/usr/bin/env python3
"""Verify the synthetic native curve fixture using the independent IFC reader."""

import math
import sys

import ifcopenshell
import ifcopenshell.geom
import ifcopenshell.validate


def close(actual, expected):
    assert math.isclose(actual, expected, rel_tol=0.0, abs_tol=1.0e-12), (actual, expected)


def local_coordinates(point, expected):
    assert len(point) == len(expected)
    for value, reference in zip(point, expected):
        close(value, 0.3048 * reference)


def main(path):
    model = ifcopenshell.open(path)
    assert model.schema_identifier == "IFC4X3_ADD2"
    logger = ifcopenshell.validate.json_logger()
    ifcopenshell.validate.validate(model, logger, express_rules=True)
    assert not logger.statements, logger.statements

    objects = model.by_type("IfcBuildingElementProxy")
    assert len(objects) == 3, objects
    assert not model.by_type("IfcBuilding")
    assert not model.by_type("IfcBuildingStorey")
    assert len(model.by_type("IfcProductDefinitionShape")) == 3
    by_id = {obj.GlobalId: obj for obj in objects}
    part = by_id["0000000000000000000101"]
    curve_only = by_id["0000000000000000000102"]
    untagged = next(obj for obj in objects if obj.Name == "untagged")
    assert [r.RepresentationIdentifier for r in untagged.Representation.Representations] == ["Body"]
    assert part.ObjectPlacement and curve_only.ObjectPlacement
    assert [r.RepresentationIdentifier for r in curve_only.Representation.Representations] == [
        "Reference"
    ]

    reps = {r.RepresentationIdentifier: r for r in part.Representation.Representations}
    assert set(reps) == {"Body", "Axis", "FootPrint", "Reference"}
    assert reps["Body"].RepresentationType == "Tessellation"
    settings = ifcopenshell.geom.settings()
    triangulation = ifcopenshell.geom.create_shape(settings, reps["Body"])
    vertices = tuple(triangulation.verts)
    for dimension, expected in enumerate((8, 5, 3)):
        coords = vertices[dimension::3]
        close(max(coords) - min(coords), 0.3048 * expected)

    axis = reps["Axis"]
    assert axis.RepresentationType == "Curve2D"
    assert axis.ContextOfItems.TargetView == "GRAPH_VIEW"
    indexed, = axis.Items
    assert indexed.is_a("IfcIndexedPolyCurve")
    assert indexed.Points.is_a("IfcCartesianPointList2D")
    assert indexed.SelfIntersect is False
    assert tuple(segment.is_a() for segment in indexed.Segments) == (
        "IfcLineIndex", "IfcArcIndex", "IfcLineIndex"
    )
    assert tuple(segment.wrappedValue for segment in indexed.Segments) == (
        (1, 2), (2, 3, 4), (4, 5)
    )
    for point, expected in zip(indexed.Points.CoordList, ((0, 0), (4, 0), (5, 1), (4, 2), (0, 2))):
        local_coordinates(point, expected)

    footprint = reps["FootPrint"]
    assert footprint.RepresentationType == "GeometricCurveSet"
    subcontext = footprint.ContextOfItems
    assert subcontext.ContextType == "Plan"
    assert subcontext.TargetView == "PLAN_VIEW"
    assert subcontext.ParentContext.CoordinateSpaceDimension == 2
    project, = model.by_type("IfcProject")
    assert subcontext.ParentContext in project.RepresentationContexts
    curve_set, = footprint.Items
    assert curve_set.is_a("IfcGeometricCurveSet")
    circle = next(item for item in curve_set.Elements if item.is_a("IfcCircle"))
    assert circle.Position.is_a("IfcAxis2Placement2D")
    close(circle.Radius, 0.3048 * 0.75)
    local_coordinates(circle.Position.Location.Coordinates, (1, 1))
    assert circle.Position.RefDirection.DirectionRatios == (0.0, 1.0)
    polyline = next(item for item in curve_set.Elements if item.is_a("IfcPolyline"))
    assert polyline.Points[0] == polyline.Points[-1]

    reference = reps["Reference"]
    assert reference.RepresentationType == "Curve3D"
    ellipse = next(item for item in reference.Items if item.is_a("IfcEllipse"))
    assert ellipse.Position.is_a("IfcAxis2Placement3D")
    assert ellipse.Position.Axis.DirectionRatios == (0.0, 1.0, 1.0)
    assert ellipse.Position.RefDirection.DirectionRatios == (1.0, 0.0, 0.0)
    close(ellipse.SemiAxis1, 4 * 0.3048)
    close(ellipse.SemiAxis2, 2 * 0.3048)
    local_coordinates(ellipse.Position.Location.Coordinates, (0, 0, 2))
    bare = next(item for item in reference.Items if item.is_a("IfcIndexedPolyCurve"))
    assert bare.Segments is None and bare.SelfIntersect is None
    print("IFC4X3_ADD2 schema/EXPRESS, native Body geometry and authored curve readback: PASS")


if __name__ == "__main__":
    main(sys.argv[1])
