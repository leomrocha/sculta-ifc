# Connecting an authored classification reference to house occurrences

This synthetic fragment is combined with the unchanged pitched-roof fixture. It uses no real address, project, product catalog, or simulator data; the reserved `example.invalid` domain is text only.

- The existing inline classification puts the fascia in its flat finish register.
- Four explicit IFC resource records give the renovation inventory, the envelope parent code, the retained-fabric code, and an unassigned sibling.
- One association links the exact retained-fabric reference to the existing roof and skylight. It does not assign the parent or sibling or add a new class, title, source or classification code.
- The west/east panel bodies, their reference solids, material layers, storey placement and the existing skylight opening and filling remain as authored.

The native tests merge the fragment into the optional metadata block of `../pitched-roof/model.sculta` without modifying that fixture. From the staged add-on, run `cargo test --locked --test classification_reference_associations`. See [the author's reference attachment contract](../../../model-data.md#authored-classification-reference-associations).
