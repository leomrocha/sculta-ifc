#!/usr/bin/env python3
"""Check typed SI unit dimensions and physical precalculated wall/slab reference bounds."""

import numpy as np

import ifcopenshell.geom

import check_whole as whole


formal=whole.formal
UNIT_DIMS={
    "METRE":((1,0,0,0,0,0,0),1.0,1),
    "SQUARE_METRE":((2,0,0,0,0,0,0),1.0,2),
    "CUBIC_METRE":((3,0,0,0,0,0,0),1.0,3),
    "GRAM":((0,1,0,0,0,0,0),0.001,1),
    "SECOND":((0,0,1,0,0,0,0),1.0,1),
    "KELVIN":((0,0,0,0,1,0,0),1.0,1),
    "WATT":((2,1,-3,0,0,0,0),1.0,1),
    "JOULE":((2,1,-2,0,0,0,0),1.0,1),
}
PREFIX={None:1.0,"KILO":1000.0,"MILLI":0.001,"CENTI":0.01}
FIELDS={
    "MassDensity":("IfcMassDensityMeasure",(-3,1,0,0,0,0,0),"MASSDENSITYUNIT",None),
    "ThermalConductivity":("IfcThermalConductivityMeasure",(1,1,-3,0,-1,0,0),"USERDEFINED","ThermalConductivity"),
    "SpecificHeatCapacity":("IfcSpecificHeatCapacityMeasure",(2,0,-2,0,-1,0,0),"SPECIFICHEATCAPACITYUNIT",None),
    "ThermalTransmittance":("IfcThermalTransmittanceMeasure",(0,1,-3,0,-1,0,0),"THERMALTRANSMITTANCEUNIT",None),
    **{x:("IfcNormalisedRatioMeasure",(0,0,0,0,0,0,0),None,None) for x in
       ("SolarHeatGainTransmittance","VisibleLightTransmittance","SolarTransmittance")},
}


def dimension(unit):
    if unit.is_a()=="IfcSIUnit":
        formal.require(unit.Name in UNIT_DIMS and unit.Prefix in PREFIX,f"Unexpected SI unit basis {unit}")
        dims,scale,degree=UNIT_DIMS[unit.Name]
        return np.asarray(dims,dtype=int),scale*PREFIX[unit.Prefix]**degree
    formal.require(unit.is_a()=="IfcDerivedUnit","Expected explicit physical derived unit")
    dims=np.zeros(7,dtype=int)
    scale=1.0
    for element in unit.Elements:
        vector,base=dimension(element.Unit)
        dims+=vector*element.Exponent
        scale*=base**element.Exponent
    return dims,scale


def thermal_fields(props,want):
    vals={p.Name:p for p in props}
    formal.require(len(vals)==len(props) and set(vals)==set(want),"Missing, extra, or duplicate authored material property")
    report={}
    for key,number in want.items():
        spec,dims,kind,user=FIELDS[key]
        prop=vals[key]
        formal.require(prop.is_a()=="IfcPropertySingleValue" and prop.NominalValue.is_a()==spec,
                       f"Wrong typed IFC measure for {key}")
        whole.eq(prop.NominalValue.wrappedValue,number,f"Exact authored {key}",1e-10)
        unit=prop.Unit
        if kind is None:
            formal.require(unit is None and 0.0<=prop.NominalValue.wrappedValue<=1.0,"Optical ratio has unit or nonratio value")
        else:
            formal.require(unit is not None and unit.is_a()=="IfcDerivedUnit" and unit.UnitType==kind and unit.UserDefinedType==user,
                           f"Wrong explicit SI unit role for {key}")
            exponent,factor=dimension(unit)
            whole.eq(exponent,dims,f"Dimensions of authored {key}",0)
            whole.eq(factor,1.0,f"Scale of authored {key}",1e-10)
        report[key]={"ifc_measure":spec,"value":prop.NominalValue.wrappedValue,"si_dimension_vector":list(dims)}
    return report


def read_materials(model,expected):
    actual=model.by_type("IfcMaterial")
    by_name={material.Name:material for material in actual}
    formal.require(len(actual)==len(by_name) and set(by_name)=={row["name"] for row in expected},
                   "Missing, extra, or duplicate authored IfcMaterial")
    report={}
    for row in expected:
        material=by_name[row["name"]]
        sets={p.Name:p for p in material.HasProperties}
        formal.require(len(sets)==len(material.HasProperties) and set(sets)==set(row["properties"]),
                       "Missing, extra, or duplicate authored IfcMaterialProperties sets")
        report[row["name"]]={}
        for key,want in row["properties"].items():
            p=sets[key]
            formal.require(p.is_a()=="IfcMaterialProperties" and p.Material==material,
                           "Thermal property set is not attached to its material")
            report[row["name"]][key]=thermal_fields(p.Properties,want)
    return report


def measure_reference_and_shape(obj,axis,geom_scale):
    body=whole.product_body(obj)
    formal.require(body.RepresentationType in ("SweptSolid","Clipping"),
                   f"{obj.Name} layered occurrence has no standard swept Body")
    item=formal.exactly_one(list(body.Items),"Expected layered body sweep item")
    while item.is_a("IfcBooleanClippingResult"):
        item=item.FirstOperand
    formal.require(item.is_a()=="IfcExtrudedAreaSolid","Layered Body not based on explicit extrusion")
    if axis=="AXIS2":
        line=formal.exactly_one([r for r in obj.Representation.Representations if r.RepresentationIdentifier=="Axis"],
                                "Layered wall missing its Axis")
        curve=formal.exactly_one(list(line.Items),"Layered reference line needs one curve")
        if curve.is_a()=="IfcPolyline":
            pts=[q.Coordinates for q in curve.Points]
        elif curve.is_a()=="IfcIndexedPolyCurve":
            pts=curve.Points.CoordList
        else:
            raise formal.CheckError("Wall layer reference Axis is not a linear point curve")
        points=np.asarray(pts,dtype=float)*geom_scale
        whole.eq(points[:,1:],np.zeros_like(points[:,1:]),"Wall layer reference axis is at y=z=0")
        line_length=[float(points[:,0].min()),float(points[:,0].max())]
        ref=0.0
        direction=1
    else:
        formal.require(axis=="AXIS3","Unexpected authored layer axis")
        ref=float(item.Position.Location.Coordinates[2])*geom_scale if item.Position else 0.0
        line_length=None
        direction=2
    settings=ifcopenshell.geom.settings()
    settings.set("use-world-coords",False)
    settings.set("disable-opening-subtractions",True)
    settings.set("convert-back-units",False)
    shape=ifcopenshell.geom.create_shape(settings,obj,repr=body,geometry_library="opencascade")
    xyz=np.asarray(shape.geometry.verts,dtype=float).reshape((-1,3))
    bounds=[float(xyz[:,direction].min()),float(xyz[:,direction].max())]
    return ref,line_length,bounds,body.RepresentationType
