# Authored doorway filling relationship text

This fixture uses the existing synthetic door, wall opening and separate transom. One door is supplied through `openings[].filling` and the transom through `openings[].fillings[]`.

- The optional `name` and `description` name or describe each exact [IfcRelFillsElement](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRelFillsElement.htm). [IfcRoot](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcRoot.htm) supplies those two inherited fields.
- The relationship text is distinct from the opening, door and transom product labels. No default relationship label, physical property, new object, geometry or cut is inferred.
- Name is an IFC label. Description is IFC text. Omission or null leaves each field unset. An authored empty string stays empty.
- Existing native world and relative placements, opening, two distinct filling links, explicit containment and bodies are unchanged. Existing schema-record associations remain available.

From the staged add-on:

```sh
cargo test --locked --test opening_filling_text --test multiple_opening_fillings
sculta-ifc export --script tests/fixtures/opening-filling-text/door-transom.sculta --out filling-text.ifc
```

This fixture checks export fidelity, not building suitability, weather-resistance, required openings or code compliance.
