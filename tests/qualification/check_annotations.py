#!/usr/bin/env python3
"""Verify optional authoring layers without leaking across shared source shapes."""

import numpy as np

import check_whole as whole
import thermal_readback


formal=whole.formal


def set_equal(entities,expected,what,id_=lambda x:x.GlobalId):
    seen=[id_(item) for item in entities]
    formal.require(len(seen)==len(set(seen)) and set(seen)==set(expected),
                   f"{what}: expected {sorted(expected)}; got {sorted(seen)}")


def presentation(model,expected_products,layers):
    actual=model.by_type("IfcPresentationLayerAssignment")
    by_name={layer.Name:layer for layer in actual}
    formal.require(len(by_name)==len(actual) and set(by_name)=={row["name"] for row in layers},
                   "Authored presentation layer names/count differ")
    bodies={}
    bybody={}
    for spec in expected_products:
        p=model.by_guid(spec["ifc_id"]) if "ifc_id" in spec else None
        if p:
            body=whole.product_body(p)
            formal.require(body.id() not in bybody,"Shared Body container hides distinct layer memberships")
            bodies[p.GlobalId]=body
            bybody[body.id()]=p.GlobalId
    expected_inverse={key:set() for key in bodies}
    report={}
    for row in layers:
        layer=by_name[row["name"]]
        formal.require(layer.is_a()=="IfcPresentationLayerAssignment" and layer.Identifier==row.get("identifier")
                       and layer.Description==row.get("description"),"Authored presentation layer metadata differs")
        for item in layer.AssignedItems:
            formal.require(item.is_a()=="IfcShapeRepresentation" and item.RepresentationIdentifier=="Body"
                           and item.id() in bybody,
                           "Layer assignment is not the selected occurrence's whole Body")
        set_equal(layer.AssignedItems,row["product_ids"],"Layer authored occurrence set",id_=lambda i:bybody[i.id()])
        for key in row["product_ids"]:
            expected_inverse[key].add(layer.Name)
        report[layer.Name]=sorted(bybody[i.id()] for i in layer.AssignedItems)
    inverse={}
    for product in model.by_type("IfcProduct"):
        if product.Representation is None:
            continue
        body=whole.product_body(product)
        names={x.Name for x in body.LayerAssignments}
        formal.require(names==expected_inverse.get(product.GlobalId,set()),
                       f"Layer leaks or missing membership on {product.GlobalId}/{product.Name}")
        inverse[product.GlobalId]=sorted(names)
        for item in body.Items:
            formal.require(not item.LayerAssignment,"Layer leaked to geometric item or shared prototype")
            if item.is_a()=="IfcMappedItem":
                source=item.MappingSource.MappedRepresentation
                formal.require(not source.LayerAssignments and all(not i.LayerAssignment for i in source.Items),
                               "Layer assignment leaked to the shared prototype")
    return {"selected_ids_by_layer":report,"inverse_by_occurrence_id":inverse}


def placement(obj,expected,scale):
    m=whole.ifcopenshell.util.placement.get_local_placement(obj.ObjectPlacement)
    if "translation_m" in expected:
        whole.eq(m[:3,3]*scale,expected["translation_m"],"Authored IFC rebased origin")
    if "rotation_deg" in expected:
        ang=np.deg2rad(expected["rotation_deg"])
        expect=np.array([[np.cos(ang),-np.sin(ang),0],[np.sin(ang),np.cos(ang),0],[0,0,1]])
        whole.eq(m[:3,:3],expect,"Authored IFC rebased yaw")


def materials(model,expected,scale):
    sets=thermal_readback.read_materials(model,expected["materials"])
    formal.require(all(p.Name in whole.PROVENANCE_PROPERTY_SETS for p in model.by_type("IfcPropertySet")),
                   "Un-authored occurrence Pset fabricated")
    aliases=expected.get("material_associations",[])
    set_equal(model.by_type("IfcRelAssociatesMaterial"),[a["id"] for a in aliases],"Authored occurrence material associations")
    report={}
    for row in aliases:
        obj=model.by_guid(row["element_id"])
        edge=model.by_guid(row["id"])
        formal.require(edge.is_a()=="IfcRelAssociatesMaterial" and tuple(edge.RelatedObjects)==(obj,) and edge in obj.HasAssociations,
                       "Wrong per-occurrence material association")
        value=edge.RelatingMaterial
        if row.get("type")=="IfcMaterial":
            formal.require(value.is_a()=="IfcMaterial" and value.Name==row["material"],"Wrong explicitly named single material")
            formal.require(edge in value.AssociatedTo,"Wrong single material inverse")
            report[row["id"]]={"occurrence_id":obj.GlobalId,"ifc_class":obj.is_a(),"material":value.Name}
            continue
        use=row.get("usage")
        if use:
            formal.require(value.is_a()=="IfcMaterialLayerSetUsage" and tuple(value.AssociatedTo)==(edge,),
                           "Wrong material layer set usage or association inverse")
            formal.require(value.LayerSetDirection==use["axis"] and value.DirectionSense==use["sense"],
                           "Authored physical layer direction/sense differs")
            whole.eq(value.OffsetFromReferenceLine*scale,use["offset_m"],"Authored material layer offset in SI")
            ref,axis,limits,rep=thermal_readback.measure_reference_and_shape(obj,use["axis"],scale)
            if "axis_extent_m" in use:
                whole.eq(axis,use["axis_extent_m"],"Authored wall reference extent")
            whole.eq(limits,use["body_limits_m"],"Actual solid thickness extent")
            sequence=value.ForLayerSet
        else:
            formal.require(value.is_a()=="IfcMaterialLayerSet","Ordered-only assignment invented a spatial usage")
            formal.require(edge in value.AssociatedTo,"Wrong ordered material layer set inverse")
            sequence=value
            ref,limits,rep=0.0,None,None
        formal.require(sequence.LayerSetName==row.get("name") and len(sequence.MaterialLayers)==len(row["layers"]),
                       "Authored layer name/order count differs")
        stack=[]
        for spec,layer in zip(row["layers"],sequence.MaterialLayers):
            material=layer.Material.Name if layer.Material else None
            formal.require(material==spec["material"] and layer.Name==spec.get("name"),
                           "Authored layer material/name/order differs")
            thickness=float(layer.LayerThickness*scale)
            whole.eq(thickness,spec["thickness_m"],"Authored layer thickness in SI")
            logical=layer.IsVentilated
            if spec["is_ventilated"]=="UNKNOWN":
                formal.require(str(logical).upper() in ("UNKNOWN","U"),"Air gap lacks explicit UNKNOWN ventilation flag")
            else:
                formal.require(logical is spec["is_ventilated"],"Explicit solid/ventilated layer flag differs")
            stack.append({"name":layer.Name,"material":material,"thickness_m":thickness,
                          "ventilation":logical})
        if use:
            sign=1.0 if value.DirectionSense=="POSITIVE" else -1.0
            start=ref+value.OffsetFromReferenceLine*scale
            endpoint=start+sign*sum(item["thickness_m"] for item in stack)
            whole.eq([start,endpoint],use["ordered_endpoints_m"],"Orientation of physical material endpoints")
            whole.eq(sorted((start,endpoint)),limits,"Layer extent fits Body thickness, including explicit gaps")
        report[row["id"]]={"occurrence_id":obj.GlobalId,"ifc_class":obj.is_a(),"layers":stack,
                           "body_type":rep,"has_usage":bool(use)}
    return {"authored_material_properties":sets,"material_associations":report}


def visual(obj,want):
    pset=formal.exactly_one([r.RelatingPropertyDefinition for r in obj.IsDefinedBy
                             if r.is_a()=="IfcRelDefinesByProperties" and r.RelatingPropertyDefinition.is_a()=="IfcPropertySet"
                             and r.RelatingPropertyDefinition.Name=="ScultaSourceAppearance"],
                            "Missing per-occurrence source appearance")
    colors=[prop for prop in pset.HasProperties if prop.is_a()=="IfcComplexProperty" and prop.UsageName=="ScultaRenderMaterial"]
    render=formal.exactly_one(colors,"Expected one authored rendering material")
    fields={field.Name:field for field in render.HasProperties}
    formal.require(fields["Name"].NominalValue.wrappedValue==want["name"],"Authored visual style name changed")
    rgba=[value.wrappedValue for value in fields["DisplayRGBA"].ListValues]
    whole.eq(rgba,want["rgba"],"Authored source RGBA")
    native_colors=[]
    body=whole.product_body(obj)
    for item in body.Items:
        underlying=item.MappingSource.MappedRepresentation.Items if item.is_a()=="IfcMappedItem" else (item,)
        for geom in underlying:
            for indexed in getattr(geom,"HasColours",()):
                formal.require(indexed.MappedTo==geom and len(indexed.ColourIndex)==len(geom.Faces),
                               "Indexed style is not associated with all authored geometry faces")
                for index in indexed.ColourIndex:
                    c=indexed.Colours.ColourList[index-1]
                    actual=(*c,indexed.Opacity)
                    whole.eq(actual,want["rgba"],"Native indexed per-face RGBA")
                    native_colors.append(list(actual))
    formal.require(bool(native_colors),"No native IFC indexed colors on visually authored geometry")
    return {"name":want["name"],"rgba":rgba,"native_face_color_count":len(native_colors)}
