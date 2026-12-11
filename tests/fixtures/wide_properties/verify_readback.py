"""Read back authored-sets.sculta's IFC output using optional IfcOpenShell."""

import sys

import ifcopenshell
import ifcopenshell.validate


def target(model, tail):
    return model.by_guid("0" * (22 - len(tail)) + tail)


def properties(definition):
    return {entry.Name: entry for entry in definition.HasProperties}


def inspect(path):
    model = ifcopenshell.open(path)
    assert model.schema_identifier == "IFC4X3_ADD2"
    for express in (False, True):
        logger = ifcopenshell.validate.json_logger()
        ifcopenshell.validate.validate(model, logger, express_rules=express)
        assert not logger.statements, logger.statements

    slab = target(model, "10")
    spare = target(model, "20")
    slab_type = target(model, "30")
    mixed = target(model, "100")
    relation = target(model, "101")
    authored = target(model, "200")
    type_only = target(model, "300")

    assert mixed.Name == "Pset_SlabCommon"
    assert mixed.Description == "An authored set"
    assert relation.RelatingPropertyDefinition == mixed
    assert set(relation.RelatedObjects) == {slab, spare}
    assert set(slab_type.HasPropertySets) == {mixed, type_only}
    assert type_only.DefinesOccurrence == ()
    assert all(x.IsTypedBy[0].RelatingType == slab_type for x in (slab, spare))
    assert properties(mixed)["IsExternal"].NominalValue.wrappedValue is False
    assert properties(mixed)["LoadBearing"].NominalValue.wrappedValue is True

    p = properties(authored)
    assert p["Drawing"].NominalValue.is_a("IfcIdentifier")
    assert p["Drawing"].NominalValue.wrappedValue == "S-451"
    assert p["Description"].NominalValue.wrappedValue == "L’élément d'essai"
    assert p["Description"].Specification == "Source text"
    assert p["Reviewed"].NominalValue.is_a("IfcLogical")
    assert p["Reviewed"].NominalValue.wrappedValue == "UNKNOWN"
    assert p["Batch"].NominalValue.wrappedValue == -9
    assert p["Ratio"].NominalValue.is_a("IfcNormalisedRatioMeasure")
    assert p["Ratio"].NominalValue.wrappedValue == 0.95
    assert p["Energy"].NominalValue.wrappedValue == 12.5
    assert p["Energy"].Unit.ConversionFactor.ValueComponent.wrappedValue == 3_600_000
    assert p["Temperature"].NominalValue.wrappedValue == -15
    assert p["Temperature"].Unit.Name == "DEGREE_CELSIUS"
    assert p["Conductivity"].NominalValue.wrappedValue == 0.18
    assert p["Conductivity"].Unit.UserDefinedType == "Thermal conductivity"
    assert {(item.Unit.Name, item.Exponent) for item in p["Conductivity"].Unit.Elements} == {
        ("WATT", 1), ("METRE", -1), ("KELVIN", -1)
    }
    assert p["Unset"].NominalValue is None
    assert p["Unset"].Unit.Prefix == "MILLI"
    assert [x.wrappedValue for x in p["NominalProfile"].ListValues] == [8, 24, 12]
    assert p["NominalProfile"].Unit.Prefix == "MILLI"
    bounds = p["PressureRange"]
    assert tuple(
        x.wrappedValue for x in (
            bounds.UpperBoundValue, bounds.LowerBoundValue, bounds.SetPointValue
        )
    ) == (30, 15, 20)
    assert bounds.Unit.Prefix == "KILO"
    enum = p["Condition"].EnumerationReference
    assert len(model.by_type("IfcPropertyEnumeration")) == 1
    assert [x.wrappedValue for x in enum.EnumerationValues] == ["PASS", "REVIEW", "N/A"]
    assert [x.wrappedValue for x in p["Condition"].EnumerationValues] == ["REVIEW"]
    attachment = p["Attachment"]
    assert attachment.UsageName == "ReviewGroup"
    children = properties(attachment)
    assert children["Result"].EnumerationReference == enum
    assert [x.wrappedValue for x in children["Result"].EnumerationValues] == ["PASS"]
    assert children["Count"].NominalValue.is_a("IfcCountMeasure")
    assert children["Count"].NominalValue.wrappedValue == 7
    assert not model.by_type("IfcMaterial")
    print("IFC4X3_ADD2 property-set readback passed with zero schema and EXPRESS diagnostics")


if __name__ == "__main__":
    inspect(sys.argv[1])
