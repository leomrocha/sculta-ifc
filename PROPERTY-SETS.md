# Authored IFC property sets

Property sets are optional model metadata. They do not select the geometry to
export. Author the data in the existing `# sculta-ifc:begin v1` annotation.

A `property_sets` entry contains a `name`, `object_ids`, and `properties`.
Each object ID identifies an authored occurrence or reusable type. A set can
serve both: occurrence assignment uses `IfcRelDefinesByProperties`; type
assignment uses the type's `HasPropertySets`. `id`, `description`, and the
occurrence `relationship_id` are optional. A type-only set has no relationship ID.

## Property forms

| `kind` | Payload | IFC record |
| --- | --- | --- |
| `single` | Optional `value`, optional `unit` | `IfcPropertySingleValue` |
| `list` | Optional ordered `values`, optional `unit` | `IfcPropertyListValue` |
| `bounded` | Optional `upper`, `lower`, `set_point`, `unit` | `IfcPropertyBoundedValue` |
| `table` | Optional ordered `defining_values` and `defined_values`; optional `expression`, `defining_unit`, `defined_unit`, `curve_interpolation` | `IfcPropertyTableValue` |
| `reference` | Optional `usage_name` text and `property_reference` object with one `ref` key | `IfcPropertyReferenceValue` |
| `enumerated` | Optional selected `values`; `enumeration` with `name`, ordered choices `values`, optional `unit` | `IfcPropertyEnumeratedValue` and `IfcPropertyEnumeration` |
| `complex` | `usage_name` and nested `properties` | `IfcComplexProperty` |

Every property has a `name` and optional `specification`. A supplied list is
nonempty. A set or complex property has unique member names. IFC treats set
members as unordered, although the writer emits them in author order. Native
list properties and enumeration choices preserve list order. Enumeration
names are unique within the model: identical definitions share one record,
while conflicting definitions of one name are rejected.

A value is `{"type":"label","value":"Example"}`. Supported types are
`label`, `text`, `identifier`, `boolean`, `logical`, `integer`, `real`,
`count`, `ratio`, `positive_ratio`, `normalised_ratio`, `length`, `positive_length`,
`non_negative_length`, `area`, `volume`, `mass`, `time`, `plane_angle`, `positive_plane_angle`,
`force`, `pressure`, `modulus_of_elasticity`, `dynamic_viscosity`,
`thermal_expansion_coefficient`, `energy`, `power`, `thermodynamic_temperature`,
`thermal_transmittance`, `thermal_conductivity`, `isothermal_moisture_capacity`,
`vapor_permeability`, `moisture_diffusivity`, `volumetric_flow_rate`,
`mass_flow_rate`, `heat_flux_density`, `torque`, `frequency`, `rotational_frequency`,
`linear_velocity`, `sound_pressure`, `sound_power_level`, `ph`, `electric_current`, and `electric_resistance`. Logical values use the strings
`"true"`, `"false"`, or `"unknown"`; use a JSON Boolean for `type: "boolean"`.
Omission leaves a nullable IFC value unset.

Explicit units use one of the symbols below and must match the measure.
An explicit unit does not alter the given number. Omit the unit only if the
number already uses the IFC project unit for its dimension or no unit applies.

- Length: `m`, `mm`, `cm`, `um`, `km`, `ft`, `in`.
- Area: `m2`, `mm2`, `cm2`, `ft2`, `in2`. Volume uses suffix `3`.
- Mass: `g`, `kg`, `t`, `lb`. Time: `s`, `min`, `h`, `d`.
- Angle: `rad`, `deg`. Force: `N`, `kN`. Pressure and modulus of elasticity:
  `Pa`, `kPa`, `MPa`. A positive ratio has no unit.
- Dynamic viscosity: `Pa*s`, `Pa·s`. Thermal expansion coefficient:
  `1/K`, `K^-1`, `K⁻¹`. These units apply to the supplied values and do not
  set project defaults. See [measure and decimal rules](material-properties.md#mechanical-material-properties).
- Energy: `J`, `kJ`, `kWh`. Power: `W`, `kW`.
- Torque: `N*m` (newton metre). Writes a separate `TORQUEUNIT` derived unit
  with NEWTON and METRE each to the first power. The number is unchanged.
- Temperature: `K`, `degC`. Thermal transmittance: `W/(m2*K)`.
  Thermal conductivity: `W/(m*K)`.
- Isothermal moisture capacity: `m3/kg`, `m³/kg`, `m^3/kg`. These symbols
  select the same explicit unit. The exporter does not set a project
  default for this measure. See the [capacity value and unit rules](material-properties.md#isothermal-moisture-capacity).
- Vapor permeability: `kg/(s*m*Pa)`, `kg/(s·m·Pa)`. These symbols select
  the same explicit unit. A duration unit such as `s` cannot replace it.
  See the [permeability value and unit rules](material-properties.md#vapor-permeability).
- Volumetric flow rate: `m3/s`, `m³/s`, `m^3/s`, `L/s`, `L/min` (alias
  `l/min`), `m3/h`, `m³/h` or `m^3/h`. With `volumetric_flow_rate`,
  the per-second spellings use metre cubed or decimetre cubed per second.
  `L/min` uses decimetre cubed per minute, with exactly 60 seconds per
  minute. The hour spellings use metre cubed per hour, with exactly
  3,600 seconds per hour. All write `VOLUMETRICFLOWRATEUNIT` with the
  supplied number unchanged.
- Mass flow rate: `kg/s`. Writes `MASSFLOWRATEUNIT` with the number
  unchanged. This unit is distinct from a volume-per-time or moisture unit.
- Heat flux density: `W/m2`, `W/m²`, or `W/m^2`. Writes
  `HEATFLUXDENSITYUNIT` with the number unchanged.
- Electric current: `A` (ampere). Writes an explicit named IFC SI unit
  with `ELECTRICCURRENTUNIT` and name `AMPERE`. The number is unchanged.
- Electric resistance: `ohm` or `Ω`. Writes one named IFC SI unit with
  `ELECTRICRESISTANCEUNIT` and name `OHM`. The number is unchanged.
- Frequency: `Hz` (hertz). Writes an explicit SI unit with
  `FREQUENCYUNIT` and name `HERTZ`. The number is unchanged.
- Rotational frequency: `rev/s` (revolutions per second). Writes
  `ROTATIONALFREQUENCYUNIT` using reciprocal SECOND. The number is unchanged.
- Linear velocity: `m/s` (metres per second). Writes
  `LINEARVELOCITYUNIT` using METRE and reciprocal SECOND without conversion.
- Sound pressure: `Pa` with explicit `sound_pressure`. Writes a separate
  `SOUNDPRESSUREUNIT` from NEWTON × METRE⁻² without changing the number.
  Ordinary `pressure` with `Pa` still uses `PRESSUREUNIT` and `PASCAL`.
- Moisture diffusivity: `m3/s`, `m³/s`, `m^3/s`. With the
  `moisture_diffusivity` measure these symbols keep their existing
  `MOISTUREDIFFUSIVITYUNIT` role, distinct from volumetric flow.
  See the [diffusivity value and unit rules](material-properties.md#moisture-diffusivity).

For a runnable example, see
[`authored-sets.sculta`](tests/fixtures/wide_properties/authored-sets.sculta).
The exporter writes the supplied names and values. It does not populate any
named set from a catalog or certify the contents against a use-specific template.

## Authored electrical resistance value

Use a `single` property `NetImpedance` in
[`Pset_DistributionSystemTypeElectrical`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/Pset_DistributionSystemTypeElectrical.htm)
on an existing electrical distribution system. Set the value to
`{"type":"electric_resistance","value":1.5625}` to write
[`IfcElectricResistanceMeasure`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcElectricResistanceMeasure.htm).
Use `"unit":"ohm"` or `"unit":"Ω"` to specify the unit on the property.
Omitted or null units remain unset. The exporter does not add a unit to the
project assignment, change current or voltage values, or calculate impedance.

## Authored fan flow-rate value

Use a `single` property named `NominalAirFlowRate` in
[`Pset_FanTypeCommon`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/Pset_FanTypeCommon.htm).
Give the occurrence or type ID of an existing `IfcFan` or `IfcFanType`.
Use `{"type":"volumetric_flow_rate","value":...}` to write
[`IfcVolumetricFlowRateMeasure`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcVolumetricFlowRateMeasure.htm).
Type-level properties stay on the type; occurrence-level properties stay on the
occurrence. No value is copied between them.

- Omit the property to leave it absent. Omit the unit or use `null` to leave
  its IFC unit unset. The exporter adds no project unit for this dimension.
- Only a supplied `volumetric_flow_rate` wrapper selects volumetric-flow
  meaning for the shared cubic-metre-per-second spelling. `real` stays
  `IfcReal`. If the nominal value is absent, `L/s`, `L/min` and `m3/h`
  still specify a flow unit. Use a schema-driven IFC record to explicitly identify
  metres cubed per second as a flow unit without a nominal value.
- Use an explicit `m3/h` when the authored number is in cubic metres
  per hour. This also applies to the bounded `AirFlowRateRange` in
  [Pset_AirTerminalTypeCommon](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/Pset_AirTerminalTypeCommon.htm).
  The unit factor describes the unit; it does not convert the number
  or change existing project units.
- Use `L/min` (alias `l/min`) when the number is supplied in litres per
  minute. For example,
  [Pset_FlowMeterTypeWaterMeter.MaximumFlowRate](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/Pset_FlowMeterTypeWaterMeter.htm)
  uses this same IFC measure. The unit applies to the property only. The
  exporter does not convert the number or add a project-level flow unit.
  Rust callers with exhaustive `PropertyUnit` matches must handle
  `PropertyUnit::LitrePerMinute`.
- The exporter passes along the authored finite IFC real. It does not derive
  a flow rate from shape or connections, calculate performance or insert
  a value into any other property.

## Authored damper sound-pressure table

[`Pset_DamperTypeCommon.RegeneratedSoundCurve`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/Pset_DamperTypeCommon.htm)
is an [`IfcPropertyTableValue`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcPropertyTableValue.htm).
Use `volumetric_flow_rate` in `defining_values` and `sound_pressure`
in `defined_values` on the existing authored damper occurrence or type.
The exporter retains the supplied paired-value order, values, and owner.

- A `defined_unit` of `Pa` with a supplied `sound_pressure` value writes
  the explicit sound-pressure unit. Omit the unit or set it to `null`
  to leave it unset. No project unit is added.
- [`IfcSoundPressureMeasure`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcSoundPressureMeasure.htm)
  is pressure in pascals, not decibel sound-pressure level. No
  conversion, interpolation, or acoustic calculation is performed.
- Existing `pressure` or `real` values keep their IFC types. The
  wrapper is explicit; naming a property does not change its value
  or unit. Standard table rules still apply to both authored columns.

### Sound power level

For [Pset_EnvironmentalEmissions §5.4.4.13](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/Pset_EnvironmentalEmissions.htm),
author `NoiseEmissions` with the `sound_power_level` value type on the
applicable occurrence, type, or both. Example member:

```json
{"kind":"single","name":"NoiseEmissions","value":{"type":"sound_power_level","value":47.125}}
```

The value writes [IfcSoundPowerLevelMeasure §8.11.2.89](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcSoundPowerLevelMeasure.htm).
This IFC measure denotes a level in decibels with a picowatt reference. It is
distinct from linear sound power in watts and sound pressure in pascals. Omit
`unit` or use `null` for no property-level override. This native value type
does not support an explicit unit override. It adds no project unit and
calculates no sound level. Existing generic IFC records keep their behavior.


## Authored pH sensor property

Use `{"type":"ph","value":6.875}` for an explicitly authored
[`IfcPHMeasure`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcPHMeasure.htm)
such as the bounded `SetPointPH` in
[`Pset_SensorTypePHSensor`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/Pset_SensorTypePHSensor.htm).
The IFC measure accepts values from 0 to 14 inclusive (WR21). This
range applies only to the explicit `ph` wrapper; `real` keeps its
existing IFC type and behavior.

- Supply only the existing authored `upper`, `lower`, or
  `set_point` values. Omitted or null slots stay unset. An authored
  zero is not omitted. The exporter derives no value or bound.
- Omit `unit` or set it to null for the native pH wrapper. No
  property or project unit is created. If your source explicitly
  provides a PHUNIT record, keep the unit and property together in
  the existing [schema-driven records](schema-records.md) route.
- An occurrence retains its authored property-set assignment. An
  authored type retains its own set directly. No sensor, port,
  system link, reading or control action is produced from the data.

## Authored pump mass-flow range

Use a `bounded` property named `FlowRateRange` in
[`Pset_PumpTypeCommon`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/Pset_PumpTypeCommon.htm).
Give the occurrence or type ID of an existing `IfcPump` or `IfcPumpType`.
Use `{"type":"mass_flow_rate","value":...}` in each supplied `upper`, `lower`,
or `set_point` slot. The released table specifies
[`IfcMassFlowRateMeasure`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcMassFlowRateMeasure.htm)
even though its description uses the word “volume”. Follow the declared
mass/time measure. A `volumetric_flow_rate` value is a different measure.

- Supply `kg/s` to write the explicit IFC mass-flow unit. Omit the unit or
  use `null` to leave it unset. No project unit or conversion is added.
- Omit a bound or use `null` to keep that slot open. The exporter also
  preserves an omitted `set_point`, property, or property set.
- Type-level properties stay on the type. Occurrence-level properties
  stay on the occurrence. The exporter does not copy values between them.
- Numeric tokens use the existing exact-decimal rules. The exporter does
  not reorder bounds, derive a value from the graph, or check pump sizing.
  An existing explicit `real` value remains `IfcReal`.

## Authored room load intensity

Use a `single` property named `LightingLoadIntensity` or
`ReceptacleLoadIntensity` in
[`Pset_ThermalLoad`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/Pset_ThermalLoad.htm).
Give the occurrence ID of an existing `IfcSpace` or `IfcSpatialZone`.
Use `{"type":"heat_flux_density","value":...}` to write
[`IfcHeatFluxDensityMeasure`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcHeatFluxDensityMeasure.htm).

- This measure is power per area. It is distinct from `power` and from
  `thermal_transmittance` (power per area per temperature difference).
- Supply `W/m2`, `W/m²`, or `W/m^2` for the same explicit unit.
  Omit the unit or use `null` to leave it unset. The exporter adds no
  project unit and converts no value.
- Omit a member or the property set to leave it absent. The exporter
  neither derives values from area nor transfers values between a room
  and a zone. An existing explicit `real` value remains `IfcReal`.

## Authored room lighting design illuminance

Use a `single` property named `Illuminance` in
[`Pset_SpaceLightingDesign`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/Pset_SpaceLightingDesign.htm).
Use `{"type":"illuminance","value":...}` to write
[`IfcIlluminanceMeasure`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcIlluminanceMeasure.htm).

- Supply `lx` for an explicit IFC lux unit or `klx` for lux with a KILO prefix.
  The exporter does not scale the number. Omit the unit or use `null` to leave it unset.
- Author `ArtificialLighting` separately as a Boolean if needed. The exporter adds
  no lighting property, fixture, target, or project unit by default.
- The value remains a design input and is not a daylighting or compliance result.
  This does not reinterpret existing explicit `real` values.
- Rust code that exhaustively matches `PropertyValue` or `PropertyUnit` needs
  arms for the new illuminance and lux unit variants.

## Authored tube bundle fouling factor

Use a `single` property named `FoulingFactor` in
[`Pset_TubeBundleTypeCommon`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/Pset_TubeBundleTypeCommon.htm).
Use `{"type":"thermal_resistance","value":...}` to write
[`IfcThermalResistanceMeasure`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcThermalResistanceMeasure.htm).

- Supply `m2*K/W` or `m²·K/W` to write the explicit IFC property unit.
  Omit the unit or use `null` to leave it unset. No project unit is added.
- An authored type property remains on the existing `IfcTubeBundleType`.
  An authored occurrence property remains attached to the existing `IfcTubeBundle`.
  The exporter adds no property or value on its own.
- The exporter preserves the authored decimal, including zero or a negative
  value. It performs no heat-exchanger calculation and does not reinterpret
  an existing explicit `real`.
- Rust code that exhaustively matches `PropertyValue` or `PropertyUnit` needs
  an arm for the new thermal resistance variant.

## Authored control damper torque

Use `{"type":"torque","value":...}` for
[`IfcTorqueMeasure`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcTorqueMeasure.htm)
in a property such as the bounded `TorqueRange` of
[`Pset_DamperTypeControlDamper`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/Pset_DamperTypeControlDamper.htm).
Attach the set to an existing applicable damper occurrence or type. Optional
`"unit":"N*m"` writes the torque unit only where supplied. An omitted or
null unit writes no explicit property or project unit; an open bound remains
unset. The value is not converted or calculated. Energy with `J` keeps its
existing `IfcEnergyMeasure` and `ENERGYUNIT`, even though the SI dimensions
are the same. A generic `real` remains `IfcReal`.

## Authored fitting bend angle

Use `positive_plane_angle` to export an explicitly supplied
[`IfcPositivePlaneAngleMeasure`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcPositivePlaneAngleMeasure.htm).
For example, IFC4X3_ADD2 specifies that type for the single property
[`Pset_FittingBend.BendAngle`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/Pset_FittingBend.htm)
on existing duct and pipe BEND occurrences or types.

The supplied number must be finite, preserved by the exact decimal writer,
and greater than zero (WR1). The wrapper imposes no upper angle range.
Only an explicit `rad` or `deg` is written as the optional existing plane-angle
unit; neither changes the supplied number. An omitted or null unit stays
unset and does not add a project unit. Generic `plane_angle`, including
zero and negative values, and schema-driven raw properties are unchanged.
No angle is obtained from or checked against the fitting geometry.

## Authored HVAC equipment frequency bounds

`Pset_ElectricalDeviceCommon.NominalFrequencyRange` is an
[`IfcPropertyBoundedValue`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcPropertyBoundedValue.htm)
using [`IfcFrequencyMeasure`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcFrequencyMeasure.htm).
Attach the set to an existing applicable equipment occurrence or type. Author
each supplied bound and set point as `{"type":"frequency","value":...}`.
Optional `"unit":"Hz"` writes the explicit hertz unit. An omitted or null unit
writes no property unit or project default. An open bound remains unset.
The supplied number is preserved; an unsupported decimal that would change
the supplied value is refused.

This is a property value type, not a catalog rule that creates, renames or checks
named equipment properties. A supplied generic `real` remains `IfcReal`, and
`rotational_frequency` with `rev/s` keeps its own IFC measure and unit role.

## Authored HVAC equipment voltage bounds

Released
[Pset_ElectricalDeviceCommon.RatedVoltage](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/Pset_ElectricalDeviceCommon.htm)
uses [IfcPropertyBoundedValue](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcPropertyBoundedValue.htm)
with [IfcElectricVoltageMeasure](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcElectricVoltageMeasure.htm).
Attach the property set to its authored distribution occurrence or type.
Supply each authored bound or set point as
`{"type":"electric_voltage","value":...}`. The same value type can be used
for a single property. Optional `"unit":"V"` writes one explicit named IFC SI
volt (`ELECTRICVOLTAGEUNIT` / `VOLT`). An omitted or null unit and an open
bound stay unset; the exporter does not add a project unit or default.

The supplied numeric value is preserved or the exporter reports that it
would change. Zero and signed values are not treated as missing. Existing
`real`, `frequency` with `Hz`, and `rotational_frequency` with `rev/s`
remain distinct. The option neither enforces the property name nor
calculates, converts, selects or verifies equipment ratings.

## Authored equipment current bounds

[Pset_ElectricalDeviceCommon.RatedCurrent](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/Pset_ElectricalDeviceCommon.htm)
uses an [IfcPropertyBoundedValue](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcPropertyBoundedValue.htm)
with [IfcElectricCurrentMeasure](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcElectricCurrentMeasure.htm).
Attach the set to its existing authored distribution occurrence or type.
Use `{"type":"electric_current","value":...}` for each supplied bound
or set point. An explicitly supplied `"unit":"A"` writes the local
ampere unit. An omitted or null unit and any missing bound or set point
stay unset. The exporter adds no project unit or default.

The exporter preserves the exact supplied number, including zero and
signed values, or rejects a decimal it cannot write unchanged. Existing
`electric_voltage`, `frequency`, and generic `real` keep their own
meanings. This option does not convert values, size equipment, or
verify an electrical rating.

## Authored fan or pump rotational frequency

Use `{"type":"rotational_frequency","value":...}` to write
[IfcRotationalFrequencyMeasure](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRotationalFrequencyMeasure.htm).
For example, the released
[Pset_FanTypeCommon](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/Pset_FanTypeCommon.htm)
and
[Pset_PumpTypeCommon](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/Pset_PumpTypeCommon.htm)
both define `NominalRotationSpeed` as a single value of this type.

- Use `object_ids` to attach the property set to its authored occurrence
  or type. The exporter keeps those owners distinct. No property set or
  value is created by default.
- Use `rev/s` only for an explicitly supplied value in revolutions per
  second. Omission or `null` leaves the unit unset. The exporter adds no
  project unit, converts no value, and does not infer a value from the graph.
- A time, angle, mass-flow, or volume-flow unit does not identify this
  measure. An existing explicit `real` remains `IfcReal`.
- The writer uses the existing exact native decimal check. A number whose
  value would change on export fails with a diagnostic. Zero and signed
  values have no added range restriction in this exchange path.

## Authored duct and pipe port velocity bounds

Use `{"type":"linear_velocity","value":...}` to write
[IfcLinearVelocityMeasure](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcLinearVelocityMeasure.htm).
For example, the released
[Pset_DistributionPortTypeDuct](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/Pset_DistributionPortTypeDuct.htm)
and
[Pset_DistributionPortTypePipe](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/Pset_DistributionPortTypePipe.htm)
both define `Velocity` as a bounded value of that type.

- Use the existing `kind: "bounded"` property and attach its property set
  to the authored port ID through `object_ids`. Supply the available
  `lower`, `upper`, or `set_point` values. Omitted values remain unset.
  An authored zero is a value.
- Use `m/s` only for an explicitly supplied value in metres per second.
  Omission or `null` leaves the unit unset. The exporter does not set a
  project unit or convert the values.
- Direction, port connectivity, volume flow and pressure are separate
  authored values. This writer uses neither geometry nor these values
  to calculate velocity, choose signs, or fill bounds. It adds no
  positive-only restriction to the IFC REAL measure.
- The existing exact native decimal check rejects a number that cannot
  be written without changing its value. An explicit `real` remains
  `IfcReal`. Rotational frequency and volumetric flow keep their own roles.

## Two-column tables

- `defining_values[i]` and `defined_values[i]` form one row. The exporter
  writes both columns in source order. It does not sort rows, add values,
  convert values, or change the model geometry.

- Supply two nonempty lists of equal length or leave both columns unset.
  Omission and `null` leave a column unset. An authored empty list or one
  populated column is an error (`IfcPropertyTableValue.WR21` covers pairing
  and matching counts).

- A column uses one IFC value type throughout (`WR22` for `defining_values`,
  `WR23` for `defined_values`). The two columns can use different IFC types.
  Defining values must be unique. Defined values can repeat.

- `defining_unit` and `defined_unit` are independent. If supplied, use a
  supported unit that matches the corresponding authored column. When a unit
  is omitted, the exporter leaves its slot unset. It does not supply or
  convert to a unit.

- `expression` is text. It is not parsed or evaluated. Quotes, spaces, and
  line breaks are preserved in Part 21 string encoding. `""` is an authored
  empty string; omission or `null` leaves the expression unset.

- `curve_interpolation` accepts exactly `LINEAR`, `LOG_LINEAR`, `LOG_LOG`,
  and `NOTDEFINED`. Omission or `null` leaves it unset. The exporter never
  runs an interpolation or selects an interpolation value.

[`Pset_ElementKinematics.LinearPath`](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/Pset_ElementKinematics.htm)
uses `IfcTimeMeasure` in the defining column and `IfcLengthMeasure` in the
defined column. The [runnable example](tests/fixtures/wide_properties/authored-table.sculta)
uses seconds and millimetres. It exports both model objects, including the
unannotated solid. It stores the motion data as a property; it does not move
either object.

## Resource references

Write a `reference` property inside `property_sets[].properties` and define
its target in [`ifc_records`](schema-records.md). Use the exact target key:

```json
{
  "kind": "reference",
  "name": "SupportDuringTransportDocReference",
  "usage_name": "Transport support procedure",
  "property_reference": { "ref": "transport-doc" }
}
```

- `property_reference.ref` is a case-sensitive file-local key. The exporter
  resolves it to an existing authored IFC record. An unknown key or an IFC
  class outside `IfcObjectReferenceSelect` is an error.

- More than one property or relationship can use the same resource key.
  Each link points to the same STEP record. It does not create another
  document, table, time series, or material.

- `usage_name` and `specification` are literal text. Omit a value or use
  `null` to leave its slot unset. An omitted or `null` `property_reference`
  leaves the reference slot unset; the exporter does not invent a target.

- A target may contain a local path or URI. The exporter writes the supplied
  text without reading or fetching that location. A path or URI is not an
  alternative to `{"ref":"author-key"}`. Keys for resources created by the
  separate native document/material annotations are not exposed here.

The [runnable example](tests/fixtures/wide_properties/authored-reference.sculta)
references one document from an occurrence property, a nested property, and
an authored document relationship. A type-only property references an authored
material. The example does not need the named PDF or a material catalog.

## Verification

Run from the [staged add-on directory](README.md#export-a-model):

```sh
cargo test --locked --offline --test wide_property_sets --test wide_property_tables --test wide_property_references
cargo build --locked --offline
fixture=tests/fixtures/wide_properties
out="$(mktemp -d)/authored-sets.ifc"
target/debug/sculta-ifc export --script "$fixture/authored-sets.sculta" --out "$out"
python "$fixture/verify_readback.py" "$out"
python "$fixture/verify_values.py" target/debug/sculta-ifc
```

The last command uses an existing Python environment with IfcOpenShell.
It reads the exported file, checks schema and EXPRESS rules, and compares
property values, units, ordered lists, enumeration references, and the IFC
type and occurrence attachments. The generated fixture exercises every
supported value type and unit symbol with independently calculated expected
values. Python is not an exporter dependency.

IFC4.3.2.0 references:
[IfcPropertySet](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcPropertySet.htm),
[IfcPropertyEnumeration](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcPropertyEnumeration.htm),
[IfcPropertyTableValue](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcPropertyTableValue.htm),
[IfcPropertyReferenceValue](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcPropertyReferenceValue.htm),
[IfcObjectReferenceSelect](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcObjectReferenceSelect.htm),
[IfcCurveInterpolationEnum](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcCurveInterpolationEnum.htm),
[IfcTypeObject](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcTypeObject.htm).
