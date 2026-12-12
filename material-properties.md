# Additional properties on an IFC material

`materials[].property_sets` is an optional exporter input. It attaches
`IfcMaterialProperties` to the exact native `IfcMaterial` identified by the
enclosing material record. A direct assignment, material layer,
constituent or profile that refers to that material still uses the same
IFC entity. This attachment does not add another material, create an occurrence
property set, change the Body, or look up missing material data.

This is an exporter contract, not an agent metadata editor. The schema
discovery command `sculta-ifc schema` is read-only. This feature does not
provide metadata-writing commands or change Sculta-Pipe or the base
Sculta MCP server.

## Input and IFC mapping

| Input | Meaning |
| --- | --- |
| `materials[].property_sets` | Omit, use `null`, or supply an empty array for no extra sets. |
| `property_sets[].name` | Optional `IfcIdentifier` up to 255 Unicode characters. An empty string is distinct from absence. |
| `property_sets[].description` | Optional `IfcText`. Preserved as supplied. |
| `property_sets[].properties` | Nonempty IFC `SET` of properties. This native input supports only `kind: "single"`, written as `IfcPropertySingleValue`. |
| `properties[].name` | Required property identifier, 1–255 characters. Match standardized names exactly. |
| `properties[].specification` | Optional literal `IfcText`. |
| `properties[].value` | Optional typed nominal value, using the existing single-value `type` and `value` fields. Missing or `null` leaves the IFC slot unset. |
| `properties[].unit` | Optional explicit unit compatible with the typed value. Missing or `null` leaves the IFC slot unset without adding a unit default. |

The record has no GlobalId, related occurrence IDs, or material-association
ID of its own. `name` and `description` may independently be omitted or set
to `null`. The exporter checks both the general numeric/unit domains and
STEP text encoding in addition to the [authoring schema](schema/model-data-v1.json).
For `description`, `specification`, and nominal values of type `text`, the
encoded STEP field is limited to 32,769 bytes, including its quoting
apostrophes.

## Standard members qualified in this input

| Set and member | Input value type | IFC nominal type | Unit |
| --- | --- | --- | --- |
| `Pset_MaterialCommon.Porosity` | `normalised_ratio`, inclusive range `[0, 1]` | `IfcNormalisedRatioMeasure` | None. The value is a fraction, not a percent. |
| `Pset_MaterialThermal.BoilingPoint` | `thermodynamic_temperature` | `IfcThermodynamicTemperatureMeasure` | Optional `K`, `degC`, or `°C`. |
| `Pset_MaterialThermal.FreezingPoint` | `thermodynamic_temperature` | `IfcThermodynamicTemperatureMeasure` | Optional `K`, `degC`, or `°C`. |
| `Pset_MaterialThermal.ThermalConductivity` | `thermal_conductivity` | `IfcThermalConductivityMeasure` | Optional `W/(m*K)` or `W/(m·K)`. Do not also supply the dedicated field. |
| `Pset_MaterialMechanical.YoungModulus` | `modulus_of_elasticity` | `IfcModulusOfElasticityMeasure` | Optional `Pa`, `kPa`, or `MPa`. |
| `Pset_MaterialMechanical.ShearModulus` | `modulus_of_elasticity` | `IfcModulusOfElasticityMeasure` | Optional `Pa`, `kPa`, or `MPa`. |
| `Pset_MaterialMechanical.PoissonRatio` | `positive_ratio`, strictly greater than 0 | `IfcPositiveRatioMeasure` | None. |
| `Pset_MaterialMechanical.DynamicViscosity` | `dynamic_viscosity` | `IfcDynamicViscosityMeasure` | Optional `Pa*s` or `Pa·s`. |
| `Pset_MaterialMechanical.ThermalExpansionCoefficient` | `thermal_expansion_coefficient` | `IfcThermalExpansionCoefficientMeasure` | Optional `1/K`, `K^-1`, or `K⁻¹`. |
| `Pset_MaterialOptical.VisibleTransmittance` | `normalised_ratio`, inclusive range `[0, 1]` | `IfcNormalisedRatioMeasure` | Unset. |
| `Pset_MaterialOptical.SolarTransmittance` | `normalised_ratio`, inclusive range `[0, 1]` | `IfcNormalisedRatioMeasure` | Unset. |
| `Pset_MaterialOptical.ThermalIrTransmittance` | `normalised_ratio`, inclusive range `[0, 1]` | `IfcNormalisedRatioMeasure` | Unset. |
| `Pset_MaterialOptical.ThermalIrEmissivityFront` | `normalised_ratio`, inclusive range `[0, 1]` | `IfcNormalisedRatioMeasure` | Unset. |
| `Pset_MaterialOptical.ThermalIrEmissivityBack` | `normalised_ratio`, inclusive range `[0, 1]` | `IfcNormalisedRatioMeasure` | Unset. |
| `Pset_MaterialOptical.VisibleReflectanceFront` | `normalised_ratio`, inclusive range `[0, 1]` | `IfcNormalisedRatioMeasure` | Unset. |
| `Pset_MaterialOptical.VisibleReflectanceBack` | `normalised_ratio`, inclusive range `[0, 1]` | `IfcNormalisedRatioMeasure` | Unset. |
| `Pset_MaterialOptical.SolarReflectanceFront` | `normalised_ratio`, inclusive range `[0, 1]` | `IfcNormalisedRatioMeasure` | Unset. |
| `Pset_MaterialOptical.SolarReflectanceBack` | `normalised_ratio`, inclusive range `[0, 1]` | `IfcNormalisedRatioMeasure` | Unset. |
| `Pset_MaterialHygroscopic.UpperVaporResistanceFactor` | `positive_ratio`, strictly greater than 0 | `IfcPositiveRatioMeasure` | Unset. |
| `Pset_MaterialHygroscopic.LowerVaporResistanceFactor` | `positive_ratio`, strictly greater than 0 | `IfcPositiveRatioMeasure` | Unset. |
| `Pset_MaterialHygroscopic.IsothermalMoistureCapacity` | `isothermal_moisture_capacity` | `IfcIsothermalMoistureCapacityMeasure` | Optional `m3/kg`, `m³/kg`, or `m^3/kg`. |
| `Pset_MaterialHygroscopic.VaporPermeability` | `vapor_permeability` | `IfcVaporPermeabilityMeasure` | Optional `kg/(s*m*Pa)` or `kg/(s·m·Pa)`. |
| `Pset_MaterialHygroscopic.MoistureDiffusivity` | `moisture_diffusivity` | `IfcMoistureDiffusivityMeasure` | Optional `m3/s`, `m³/s`, or `m^3/s`. |

These type rules apply when a nominal value is supplied. The unit rules
also apply when the value is omitted. For an explicit temperature unit,
the supplied number is preserved without Celsius-to-kelvin conversion.
No threshold, phase order or unsupplied temperature unit is inferred.
The synthetic qualification values are 0.125 for porosity, 373.35 K for
boiling point, and -8.5 °C for freezing point. They are test values, not
data about an actual material.

### Mechanical material properties

- The modulus measure is an IFC `REAL`. A finite positive, zero, or
  negative value can be encoded. `IfcPressureMeasure` does not replace
  `IfcModulusOfElasticityMeasure` even though both can use pascals. An
  explicitly supplied unit retains its SI prefix and the supplied number,
  without conversion. An explicit `Pa` on a new modulus reuses an equivalent
  pascal unit if one is already assigned to the project. `kPa` and `MPa`
  retain their distinct prefixes. An omitted or null unit (or nominal value)
  stays unset. The exporter does not add a default project modulus unit.

- `IfcPositiveRatioMeasure.WR1` requires a value greater than zero and
  defines no upper limit. For example, 1.125 satisfies this IFC type rule.
  This is not a material suitability check. No relation between Young
  modulus, shear modulus and Poisson ratio is inferred or imposed.

- Dynamic viscosity and thermal expansion coefficient are IFC `REAL`
  measures. Each accepts a finite positive, zero, or negative value.
  The exporter writes the supplied number. It does not derive or convert it.

- An explicit viscosity unit writes `IfcDerivedUnit` with role
  `DYNAMICVISCOSITYUNIT` and two factors: pascal with exponent `1` and
  second with exponent `1`.

- An explicit expansion unit writes `IfcDerivedUnit` with role
  `THERMALEXPANSIONCOEFFICIENTUNIT` and one factor: kelvin with exponent `-1`.

- The nominal value and unit can each be omitted or set to `null`.
  Each unset input leaves its IFC slot unset. An explicit unit is permitted
  without a nominal value. Neither property adds a project unit default.

- For `modulus_of_elasticity`, `positive_ratio`, `dynamic_viscosity`, and
  `thermal_expansion_coefficient`, the exporter checks the source decimal
  in the script. It rejects literals that would change value when written,
  including underflow or rounding. Equivalent spellings such as `0.100`
  and `1e-1` are accepted. A rejection identifies the exact input path, for
  example `materials[0].property_sets[0].properties[0].value.value`.
  This check does not change other nominal types or raw `ifc_records`.

Example: put this set in `materials[].property_sets`. Numbers use a dot as
the decimal separator. These values demonstrate input syntax.

```json
{
  "name": "Pset_MaterialMechanical",
  "properties": [
    {
      "kind": "single",
      "name": "DynamicViscosity",
      "value": {"type": "dynamic_viscosity", "value": 0.125},
      "unit": "Pa*s"
    },
    {
      "kind": "single",
      "name": "ThermalExpansionCoefficient",
      "value": {"type": "thermal_expansion_coefficient", "value": -0.000012},
      "unit": "1/K"
    }
  ]
}
```

### Optical material transmittance

| Exact member of `Pset_MaterialOptical` | Fraction transmitted |
| --- | --- |
| `VisibleTransmittance` | The visible portion of incident solar radiation, at normal incidence. |
| `SolarTransmittance` | Incident solar radiation that passes through directly. |
| `ThermalIrTransmittance` | Incident thermal infrared energy, at normal incidence. |

- Supply a dimensionless fraction from `0` to `1`, including both
  endpoints. For example, `0.72` represents 72 percent. The exporter
  does not convert percent input. Omit `unit` or set it to `null`.
  Any explicit unit fails in this input, even if the value is absent.

- A supplied property can omit `value` or use `null` to leave its IFC
  nominal slot unset. An unset slot is distinct from numeric zero.
  Omit a member from the list to leave its property record unwritten.
  No member is required by another member.

- The exporter checks the source decimal for each of these three
  exact names in this exact set. If IFC output would change its value,
  export fails. For example, `1.000000000000000001` cannot become `1`.
  An equivalent spelling such as `31e-2` for `0.31` is valid.

- The three fractions are independent. The exporter does not use them
  to derive another fraction, reflectance, emissivity, absorption, or
  solar heat gain. Thermal infrared transmittance is distinct from the
  thermal U-value in W/(m²·K). The separate glazing template
  [`Pset_DoorWindowGlazingType`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/Pset_DoorWindowGlazingType.htm)
  is unchanged. Custom sets and raw `ifc_records` keep their previous behavior.

Example: put this set in `materials[].property_sets`. Numbers use a dot
as the decimal separator. These values demonstrate input syntax.

```json
{
  "name": "Pset_MaterialOptical",
  "properties": [
    {
      "kind": "single",
      "name": "VisibleTransmittance",
      "value": {"type": "normalised_ratio", "value": 0.72}
    },
    {
      "kind": "single",
      "name": "SolarTransmittance",
      "value": {"type": "normalised_ratio", "value": 0.31},
      "unit": null
    },
    {
      "kind": "single",
      "name": "ThermalIrTransmittance",
      "value": {"type": "normalised_ratio", "value": 0}
    }
  ]
}
```

### Optical material emissivity

In [IFC 4.3.2.0 `Pset_MaterialOptical`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/Pset_MaterialOptical.htm),
thermal infrared emissivity compares energy emitted per unit area with
energy emitted per unit area by a blackbody at the same temperature.

| Exact member | Side defined by the material source |
| --- | --- |
| `ThermalIrEmissivityFront` | Front. |
| `ThermalIrEmissivityBack` | Back. |

- The exporter keeps each label and its value on the specified material.
  It does not map a label to a model face, layer order, surface normal,
  exterior or interior. Rotating or mirroring an occurrence does not
  swap these material fields. No geometry or placement is required for
  an otherwise valid material property set.

- Use `normalised_ratio` in the inclusive range `[0, 1]`. Omit `unit`
  or use `null`; an explicit unit fails even when the value is absent.
  The exporter checks the source decimal and rejects a value that would
  change when written.

- A supplied property with `value` omitted or `null` retains an unset
  nominal slot. Numeric zero stays zero. Omitting a member leaves no
  record for that member. Supply either side, both, or neither.

- The exporter does not calculate an opposite-side value, use
  transmittance or reflectance to derive emissivity, or supply a
  default. The three transmittance entries stay separate.

Example: put this set in `materials[].property_sets`. Numbers use a dot
as the decimal separator. The values and side labels demonstrate input syntax.

```json
{
  "name": "Pset_MaterialOptical",
  "properties": [
    {
      "kind": "single",
      "name": "ThermalIrEmissivityFront",
      "specification": "Source label: coated side",
      "value": {"type": "normalised_ratio", "value": 0.83}
    },
    {
      "kind": "single",
      "name": "ThermalIrEmissivityBack",
      "specification": "Source label: uncoated side",
      "value": {"type": "normalised_ratio", "value": 0.16},
      "unit": null
    }
  ]
}
```

### Optical material reflectance

In [IFC 4.3.2.0 `Pset_MaterialOptical`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/Pset_MaterialOptical.htm),
these four fields give the fraction of incident solar radiation reflected
at normal incidence. The `Visible` fields cover the visible spectrum. The
`Solar` fields are not restricted to the visible spectrum.

| Exact member | Band | Side defined by the material source |
| --- | --- | --- |
| `VisibleReflectanceFront` | Visible | Front |
| `VisibleReflectanceBack` | Visible | Back |
| `SolarReflectanceFront` | Solar | Front |
| `SolarReflectanceBack` | Solar | Back |

- Supply independent `normalised_ratio` values in `[0, 1]`. Both endpoints
  are valid. Omit `unit` or use `null`; an explicit unit fails even without
  a nominal value. The exporter checks the source decimal and rejects
  values it cannot write without changing their value.

- A supplied property may omit `value` or use `null`. Its nominal slot
  stays unset, distinct from numeric zero. A member omitted from the list
  has no property record. No corresponding side or band is required.

- The exporter retains each source label and keeps literal
  `specification` text when supplied. It does not derive front or back
  from geometry, layer order, or appearance. It does not generate an
  opposite-side value, calculate a complement or an energy balance,
  or supply a default.

- These material fields stay separate from the occurrence or type fields
  `VisibleLightReflectance` and `SolarReflectance` of
  [`Pset_DoorWindowGlazingType`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/Pset_DoorWindowGlazingType.htm).
  The exporter does not copy values between those property sets.

This input supports all nine published `Pset_MaterialOptical` members.
It does not require the set or every member, and does not cover all of IFC.

#### Runnable reflectance example

Save as `optical-reflectance.sculta` and run with a new output path:

```sh
sculta-ifc export --script optical-reflectance.sculta --out optical-reflectance.ifc
```

```text
units("mm")
panel = box(420, 280, 8, z0=0)
spacer = box(80, 60, 30, z0=0) | move(550, 0, 0)
# sculta-ifc:begin v1
# {
#   "objects": [{"id":"0000000000000000002201",
#     "select":{"kind":"part","name":"panel"}}],
#   "materials": [{"key":"panel-stock","name":"Synthetic sample",
#     "property_sets":[{"name":"Pset_MaterialOptical","properties":[
#       {"kind":"single","name":"VisibleReflectanceFront",
#        "value":{"type":"normalised_ratio","value":0.63}},
#       {"kind":"single","name":"VisibleReflectanceBack",
#        "value":{"type":"normalised_ratio","value":0.27}},
#       {"kind":"single","name":"SolarReflectanceFront",
#        "value":{"type":"normalised_ratio","value":0.89}},
#       {"kind":"single","name":"SolarReflectanceBack",
#        "value":{"type":"normalised_ratio","value":0.24},"unit":null}
#     ]}]}],
#   "material_assignments":[{"element_id":"0000000000000000002201",
#     "material_key":"panel-stock"}]
# }
# sculta-ifc:end
```

The example values illustrate syntax. They use a dot as the decimal
separator. Both parts export. Only `panel` uses the authored material,
and the four supplied values remain distinct.

### Vapor resistance factors

In [IFC 4.3.2.0 `Pset_MaterialHygroscopic`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/Pset_MaterialHygroscopic.htm),
the factor is the vapor permeability of air divided by the vapor
permeability of the material. RH means relative humidity.

| Exact member | Test regime | Example RH pair in IFC |
| --- | --- | --- |
| `UpperVaporResistanceFactor` | High RH | 95% / 50% |
| `LowerVaporResistanceFactor` | Low RH | 0% / 50% |

- `Upper` and `Lower` label the source's test regimes. They do not
  specify a numeric order for the two factors. The RH pairs are examples;
  50% RH is not a required switch between the two values. Use literal
  `specification` text for test conditions supplied by the source.

- Use `positive_ratio`. The supplied value must be finite and greater
  than zero, with no upper limit. Values below, equal to, or above 1
  are valid when greater than zero. The exporter rejects a source decimal
  it cannot write without changing its value.

- Omit `unit` or use `null`; an explicit unit fails even when the value
  is absent. `value` can independently be omitted or set to `null` to
  leave the nominal slot unset. An omitted member has no IFC row.
  Supply either factor, both, or neither.

- The exporter does not supply a default, infer one factor from the
  other, or build a curve over humidity. Capacity, permeability, and
  diffusivity are separate members, not unit choices for these factors.

#### Runnable vapor resistance example

Save as `vapor-resistance.sculta` and run with a new output path:

```sh
sculta-ifc export --script vapor-resistance.sculta --out vapor-resistance.ifc
```

```text
units("mm")
sample = box(420, 280, 8, z0=0)
spacer = box(80, 60, 30, z0=0) | move(550, 0, 0)
# sculta-ifc:begin v1
# {
#   "objects": [{"id":"0000000000000000002301",
#     "select":{"kind":"part","name":"sample"}}],
#   "materials": [{"key":"sample-stock","name":"Synthetic sample",
#     "property_sets":[{"name":"Pset_MaterialHygroscopic","properties":[
#       {"kind":"single","name":"UpperVaporResistanceFactor",
#        "specification":"Source label: high humidity",
#        "value":{"type":"positive_ratio","value":0.75}},
#       {"kind":"single","name":"LowerVaporResistanceFactor",
#        "specification":"Source label: low humidity",
#        "value":{"type":"positive_ratio","value":12.5},"unit":null}
#     ]}]}],
#   "material_assignments":[{"element_id":"0000000000000000002301",
#     "material_key":"sample-stock"}]
# }
# sculta-ifc:end
```

The numbers use a dot as the decimal separator. The values illustrate
syntax, not material measurements. Both parts export. Only `sample`
uses the authored material.

### Isothermal moisture capacity

[IFC 4.3.2.0 `Pset_MaterialHygroscopic`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/Pset_MaterialHygroscopic.htm)
describes this property on the basis of water vapor density. The exact
[`IfcIsothermalMoistureCapacityMeasure`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcIsothermalMoistureCapacityMeasure.htm)
is a `REAL` normally expressed in m³/kg.

- Use `isothermal_moisture_capacity`. The exporter accepts finite
  positive, negative, and zero values that it can write exactly.
  No additional numeric range applies. The exporter refuses to change
  a source decimal through rounding or underflow.

- For an explicit unit, use `m3/kg`, `m³/kg`, or `m^3/kg`. The exporter
  writes `IfcDerivedUnit` with role `ISOTHERMALMOISTURECAPACITYUNIT`.
  Its factors are unprefixed cubic metre with exponent `+1` and
  `KILO` gram with exponent `-1`. The exporter does not scale the
  property using model length units or add a project unit default.
  The material and general property writers reuse the same authored
  unit record when both use it. They use the project cubic metre and
  an existing exact kilogram from the material writer, when available.

- Omit `unit` or use `null` to leave the property unit unset.
  Omit `value` or use `null` to leave the nominal slot unset. These
  choices are independent: a unit may be supplied with no nominal value.

- This property does not change the two vapor resistance factors.
  The exporter does not calculate capacity from other values.

Example: put this set in `materials[].property_sets`. The decimal point
is a dot. The signed value demonstrates syntax, not a material measurement.

```json
{
  "name": "Pset_MaterialHygroscopic",
  "properties": [
    {
      "kind": "single",
      "name": "IsothermalMoistureCapacity",
      "value": {"type": "isothermal_moisture_capacity", "value": -0.125},
      "unit": "m³/kg"
    }
  ]
}
```

### Vapor permeability

[IFC 4.3.2.0 `Pset_MaterialHygroscopic`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/Pset_MaterialHygroscopic.htm)
describes vapor transmission under a pressure difference. The exact
[`IfcVaporPermeabilityMeasure`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcVaporPermeabilityMeasure.htm)
is a `REAL` normally expressed in kg/(s·m·Pa).

- Use `vapor_permeability`. The exporter keeps finite positive, negative,
  and zero values that it can write exactly. It rejects a source decimal
  that would change through rounding or underflow.

- The explicit unit symbols are `kg/(s*m*Pa)` and `kg/(s·m·Pa)`. They
  both select `IfcDerivedUnit` with role `VAPORPERMEABILITYUNIT` and these
  four factors:

| SI factor | Exponent |
| --- | ---: |
| Gram with prefix `KILO` | `+1` |
| Unprefixed second | `-1` |
| Unprefixed metre | `-1` |
| Unprefixed pascal | `-1` |

- `Pa = kg/(m·s²)`, so the unit has the same dimension as time.
  The quantity remains vapor permeability. The exporter rejects `s`
  as its unit. It also rejects area-based permeance in kg/(s·m²·Pa).
  It does not convert permeance using material thickness.

- Omit `unit` or use `null` to leave the property unit unset.
  Omit `value` or use `null` to leave the nominal slot unset. An
  explicit unit is permitted without a nominal value. The exporter
  does not add a project unit default, scale by model length units,
  infer test conditions, or calculate a value.

Example: put this set in `materials[].property_sets`. The decimal point
is a dot. The signed value demonstrates syntax, not a material measurement.

```json
{
  "name": "Pset_MaterialHygroscopic",
  "properties": [
    {
      "kind": "single",
      "name": "VaporPermeability",
      "value": {"type": "vapor_permeability", "value": -0.125},
      "unit": "kg/(s·m·Pa)"
    }
  ]
}
```

### Moisture diffusivity

[IFC 4.3.2.0 `Pset_MaterialHygroscopic`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/Pset_MaterialHygroscopic.htm)
defines this material property for moisture transport. Its exact
[`IfcMoistureDiffusivityMeasure`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcMoistureDiffusivityMeasure.htm)
is a `REAL` normally expressed in m³/s.

- Use `moisture_diffusivity`. The exporter keeps finite positive,
  negative, and zero values that it can write exactly. It rejects
  any rounding or underflow that would change the authored value.

- The explicit unit symbols are `m3/s`, `m³/s`, and `m^3/s`. They select
  `IfcDerivedUnit` with role `MOISTUREDIFFUSIVITYUNIT` and two factors:
  unprefixed cubic metre with exponent `+1`, and unprefixed second with
  exponent `-1`.

- [Volumetric flow rate](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcVolumetricFlowRateMeasure.htm)
  has the same dimensions, but it has a different IFC measure and unit
  role. The exporter keeps the moisture diffusivity role. A simulation
  coefficient in m²/s has a different length exponent and is not an
  accepted unit here. The exporter does not convert it to m³/s.

- Omit `unit` or use `null` to leave the property unit unset. Omit
  `value` or use `null` to leave the nominal slot unset. An explicit
  unit is permitted without a nominal value. The exporter does not add
  a project unit default, scale by model length units, or calculate
  this property from other values.

All five published `Pset_MaterialHygroscopic` members can be supplied
independently. No member requires another. Existing values in other
property sets and raw IFC records keep their previous behavior.

Example: put this set in `materials[].property_sets`. The decimal point
is a dot. The signed value demonstrates syntax, not a material measurement.

```json
{
  "name": "Pset_MaterialHygroscopic",
  "properties": [
    {
      "kind": "single",
      "name": "MoistureDiffusivity",
      "value": {"type": "moisture_diffusivity", "value": -0.125},
      "unit": "m³/s"
    }
  ]
}
```

## Molecular weight

Use the released [Pset_MaterialCommon](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/Pset_MaterialCommon.htm)
member `MolecularWeight` to retain a material's supplied molecular weight.
For example:

```json
{
  "kind": "single",
  "name": "MolecularWeight",
  "value": {"type": "molecular_weight", "value": 40.0125},
  "unit": "g/mol"
}
```

- Use `molecular_weight` for [IfcMolecularWeightMeasure](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcMolecularWeightMeasure.htm).
  The IFC type is REAL and has no separate sign or range rule. The exporter
  rejects a decimal it cannot write without changing its value.
- Use `g/mol` or `kg/mol` for an explicit, property-scoped
  [IfcDerivedUnit](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcDerivedUnit.htm)
  with role `MOLECULARWEIGHTUNIT`. Both use the mole factor with exponent
  `-1`. The mass factor has exponent `+1` and uses GRAM with no prefix
  for `g/mol` or GRAM with KILO for `kg/mol`.
- Omit `unit` or set it to `null` to keep IFC `Unit` unset. IFC uses a
  matching project unit if one is declared. The exporter supplies neither
  a default molecular-weight unit nor a conversion, and does not add this
  unit to the project. Omit `value` or set it to `null` to leave
  `NominalValue` unset independently.
- This member describes the authored material. It does not assign a gas
  to a product, calculate gas properties, or change the raw IFC route.

## Existing material properties and conflicts

`Pset_MaterialCommon.MassDensity` and
`Pset_MaterialThermal.SpecificHeatCapacity` use the dedicated
`materials[].mass_density_kg_m3` and `materials[].specific_heat_capacity_j_kg_k`
fields, respectively. They are rejected as members in the additional
single-value input. The dedicated fields write the exact
`IfcMassDensityMeasure` in kg/m³ and `IfcSpecificHeatCapacityMeasure` in
J/(kg·K). Use either the dedicated `thermal_conductivity_w_m_k` field or
the typed `Pset_MaterialThermal.ThermalConductivity` member, not both.
The [explicit IFC record route](schema-records.md) remains available.
A native material key is not a raw IFC graph reference. These
member-specific restrictions apply only to the exact set and member names
above.

For one material, an explicit `Pset_MaterialCommon` merges with its
dedicated mass-density value, and an explicit `Pset_MaterialThermal`
merges with its dedicated conductivity and specific heat capacity. Each
matching name produces one material property set. A merge keeps the
supplied description, original dedicated values and units, and all
disjoint extra properties.

Set and member names are compared exactly and case-sensitively. Repeated
explicit set names on one material, repeated members in one set, and
members that compete with a supplied dedicated value in the matching set
are errors. The same set name can be used on different materials. Unnamed
sets remain distinct; an explicit empty name still participates in
duplicate-name checks. These are rules for this exporter input, not a
general IFC rule that material property set names are unique. Discovery
does not validate all Annex A material templates or claim support for all
property kinds.

Published IFC 4.3.2.0 references:
[Material Properties concept](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/concepts/Partial_Templates/Material_Properties/content.html),
[IfcMaterialProperties](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcMaterialProperties.htm),
[IfcExtendedProperties](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcExtendedProperties.htm),
[IfcPropertySingleValue](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcPropertySingleValue.htm),
[Pset_MaterialCommon](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/Pset_MaterialCommon.htm),
[Pset_MaterialThermal](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/Pset_MaterialThermal.htm),
[Pset_MaterialMechanical](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/Pset_MaterialMechanical.htm),
[Pset_MaterialOptical](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/Pset_MaterialOptical.htm),
[Pset_MaterialHygroscopic](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/Pset_MaterialHygroscopic.htm),
[IfcNormalisedRatioMeasure](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcNormalisedRatioMeasure.htm),
[IfcMolecularWeightMeasure](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcMolecularWeightMeasure.htm),
[IfcThermalConductivityMeasure](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcThermalConductivityMeasure.htm),
[IfcModulusOfElasticityMeasure](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcModulusOfElasticityMeasure.htm),
[IfcPositiveRatioMeasure](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcPositiveRatioMeasure.htm),
[IfcDynamicViscosityMeasure](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcDynamicViscosityMeasure.htm),
[IfcThermalExpansionCoefficientMeasure](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcThermalExpansionCoefficientMeasure.htm),
[IfcIsothermalMoistureCapacityMeasure](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcIsothermalMoistureCapacityMeasure.htm),
[IfcVaporPermeabilityMeasure](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcVaporPermeabilityMeasure.htm),
[IfcMoistureDiffusivityMeasure](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcMoistureDiffusivityMeasure.htm),
[IfcDerivedUnit](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcDerivedUnit.htm),
[IfcDerivedUnitEnum](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcDerivedUnitEnum.htm),
and [IfcThermodynamicTemperatureMeasure](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcThermodynamicTemperatureMeasure.htm).
