# Structural line connection fixture

The original synthetic [point-connection frame](../structural-member-point/) supplies the timber-model and existing analytical member. The exact records in `line-records.json` add an explicitly authored analytical line connection and a separate member and raw link. The raw link remains in the omitted control because IFC requires at least one structural-member link at an authored connection.

The typed test writes one `IfcRelConnectsStructuralMember` from the existing member `0f00000000000000000080` to the existing `IfcStructuralCurveConnection` `0f00000000000000000088`. The scopes are the authored endpoints, existing edge, and unchanged physical model. The fixture does not model a load, boundary condition or structural adequacy.
