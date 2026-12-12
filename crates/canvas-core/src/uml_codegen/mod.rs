//! TypeScript and Python code generation from a canvas UML model.

pub mod language;
mod python;
mod shared;
mod typescript;

pub use language::UmlLanguage;

use crate::model::UmlModel;

/// Generate TypeScript or Python code from `model`.
#[must_use]
pub fn generate_code(model: &UmlModel, language: UmlLanguage) -> String {
    match language {
        UmlLanguage::Typescript => typescript::generate_typescript(model),
        UmlLanguage::Python => python::generate_python(model),
    }
}

#[cfg(test)]
mod tests {
    use super::{UmlLanguage, generate_code};
    use crate::model::{
        UmlAttribute, UmlClass, UmlClassKind, UmlLifeline, UmlMessage, UmlMessageKind, UmlModel,
        UmlOperation, UmlParam, UmlRelation, UmlRelationKind, UmlSequence, UmlState, UmlTransition,
    };

    #[allow(clippy::too_many_lines)]
    fn sample_model() -> UmlModel {
        UmlModel {
            classes: vec![
                UmlClass {
                    id: "c-entity".to_owned(),
                    kind: UmlClassKind::Interface,
                    name: "Entity".to_owned(),
                    stereotype: None,
                    attributes: vec![],
                    operations: vec![UmlOperation {
                        name: "id".to_owned(),
                        params: vec![],
                        returns: "string".to_owned(),
                        visibility: "+".to_owned(),
                        is_abstract: false,
                        is_static: false,
                    }],
                    values: vec![],
                    x: 0.0,
                    y: 0.0,
                },
                UmlClass {
                    id: "c-status".to_owned(),
                    kind: UmlClassKind::Enum,
                    name: "OrderStatus".to_owned(),
                    stereotype: None,
                    attributes: vec![],
                    operations: vec![],
                    values: vec!["Draft".to_owned(), "Placed".to_owned()],
                    x: 0.0,
                    y: 0.0,
                },
                UmlClass {
                    id: "c-order".to_owned(),
                    kind: UmlClassKind::Class,
                    name: "Order".to_owned(),
                    stereotype: Some("abstract".to_owned()),
                    attributes: vec![
                        UmlAttribute {
                            name: "id".to_owned(),
                            r#type: "string".to_owned(),
                            visibility: "+".to_owned(),
                            is_static: false,
                            optional: None,
                        },
                        UmlAttribute {
                            name: "note".to_owned(),
                            r#type: "string".to_owned(),
                            visibility: "-".to_owned(),
                            is_static: false,
                            optional: None,
                        },
                        UmlAttribute {
                            name: "label".to_owned(),
                            r#type: "string".to_owned(),
                            visibility: "+".to_owned(),
                            is_static: false,
                            optional: Some(true),
                        },
                    ],
                    operations: vec![
                        UmlOperation {
                            name: "place".to_owned(),
                            params: vec![
                                UmlParam {
                                    name: "item".to_owned(),
                                    r#type: "Item".to_owned(),
                                    optional: None,
                                },
                                UmlParam {
                                    name: "qty".to_owned(),
                                    r#type: "number".to_owned(),
                                    optional: Some(true),
                                },
                            ],
                            returns: "Order".to_owned(),
                            visibility: "+".to_owned(),
                            is_abstract: false,
                            is_static: false,
                        },
                        UmlOperation {
                            name: "validate".to_owned(),
                            params: vec![],
                            returns: "void".to_owned(),
                            visibility: "+".to_owned(),
                            is_abstract: true,
                            is_static: false,
                        },
                        UmlOperation {
                            name: "create".to_owned(),
                            params: vec![],
                            returns: "Order".to_owned(),
                            visibility: "+".to_owned(),
                            is_abstract: false,
                            is_static: true,
                        },
                    ],
                    values: vec![],
                    x: 0.0,
                    y: 0.0,
                },
                UmlClass {
                    id: "c-line".to_owned(),
                    kind: UmlClassKind::Class,
                    name: "OrderLine".to_owned(),
                    stereotype: None,
                    attributes: vec![UmlAttribute {
                        name: "sku".to_owned(),
                        r#type: "string".to_owned(),
                        visibility: "+".to_owned(),
                        is_static: false,
                        optional: None,
                    }],
                    operations: vec![],
                    values: vec![],
                    x: 0.0,
                    y: 0.0,
                },
            ],
            relations: vec![
                UmlRelation {
                    id: "r1".to_owned(),
                    kind: UmlRelationKind::Composition,
                    from: "c-order".to_owned(),
                    to: "c-line".to_owned(),
                    name: None,
                    from_mult: None,
                    to_mult: Some("0..*".to_owned()),
                    from_role: None,
                    to_role: Some("lines".to_owned()),
                },
                UmlRelation {
                    id: "r2".to_owned(),
                    kind: UmlRelationKind::Inheritance,
                    from: "c-order".to_owned(),
                    to: "c-entity".to_owned(),
                    name: None,
                    from_mult: None,
                    to_mult: None,
                    from_role: None,
                    to_role: None,
                },
                UmlRelation {
                    id: "r3".to_owned(),
                    kind: UmlRelationKind::Association,
                    from: "c-order".to_owned(),
                    to: "c-status".to_owned(),
                    name: None,
                    from_mult: None,
                    to_mult: Some("1".to_owned()),
                    from_role: None,
                    to_role: None,
                },
                UmlRelation {
                    id: "r4".to_owned(),
                    kind: UmlRelationKind::Aggregation,
                    from: "c-line".to_owned(),
                    to: "c-line".to_owned(),
                    name: None,
                    from_mult: None,
                    to_mult: Some("0..*".to_owned()),
                    from_role: None,
                    to_role: Some("children".to_owned()),
                },
            ],
            states: vec![
                UmlState {
                    id: "s1".to_owned(),
                    name: "Draft".to_owned(),
                    class_id: Some("c-order".to_owned()),
                    entry: None,
                    exit: None,
                    r#do: None,
                    initial: true,
                    r#final: false,
                    x: 0.0,
                    y: 0.0,
                },
                UmlState {
                    id: "s2".to_owned(),
                    name: "Placed".to_owned(),
                    class_id: Some("c-order".to_owned()),
                    entry: None,
                    exit: None,
                    r#do: None,
                    initial: false,
                    r#final: true,
                    x: 0.0,
                    y: 0.0,
                },
            ],
            transitions: vec![UmlTransition {
                id: "t1".to_owned(),
                from: "s1".to_owned(),
                to: "s2".to_owned(),
                event: Some("place".to_owned()),
                guard: Some("valid".to_owned()),
                action: Some("save()".to_owned()),
            }],
            sequences: vec![UmlSequence {
                id: "q1".to_owned(),
                name: "Checkout".to_owned(),
                lifelines: vec![
                    UmlLifeline {
                        id: "l1".to_owned(),
                        name: "Client".to_owned(),
                        class_id: None,
                    },
                    UmlLifeline {
                        id: "l2".to_owned(),
                        name: "Order".to_owned(),
                        class_id: Some("c-order".to_owned()),
                    },
                ],
                messages: vec![UmlMessage {
                    id: "m1".to_owned(),
                    from: "l1".to_owned(),
                    to: "l2".to_owned(),
                    name: "place(cart)".to_owned(),
                    kind: UmlMessageKind::Sync,
                }],
                fragments: vec![],
            }],
        }
    }

    #[test]
    fn generates_typescript_from_uml() {
        let code = generate_code(&sample_model(), UmlLanguage::Typescript);
        assert!(code.contains("export enum OrderStatus {\n  Draft = \"Draft\",\n  Placed = \"Placed\",\n}"));
        assert!(code.contains("export interface Entity {\n  id(): string;\n}"));
        assert!(code.contains("export abstract class Order extends Entity {"));
        assert!(code.contains("  id: string;"));
        assert!(code.contains("  private note: string;"));
        assert!(code.contains("  label?: string;"));
        assert!(code.contains("  children: OrderLine[];"));
        assert!(code.contains("  lines: OrderLine[];"));
        assert!(code.contains("  orderStatus: OrderStatus;"));
        assert!(code.contains(
            "  place(item: Item, qty?: number): Order {\n    throw new Error(\"not implemented\");\n  }"
        ));
        assert!(code.contains("  abstract validate(): void;"));
        assert!(code.contains("  static create(): Order {"));
        assert!(code.contains("export type OrderState = \"Draft\" | \"Placed\";"));
        assert!(code.contains("export const orderTransitions: Record<OrderState, OrderTransition[]> = {"));
        assert!(code.contains("  \"Draft\": [{ event: \"place\", to: \"Placed\", guard: \"valid\", action: \"save()\" }],"));
        assert!(code.contains("  \"Placed\": [],"));
        assert!(code.contains(" * Sequence: Checkout"));
        assert!(code.contains(" *   Client -> Order: place(cart)"));
    }

    #[test]
    fn generates_python_from_uml() {
        let code = generate_code(&sample_model(), UmlLanguage::Python);
        assert!(code.contains("class OrderStatus(Enum):"));
        assert!(code.contains("@dataclass\nclass Order(Entity):"));
        assert!(code.contains("    id: str"));
        assert!(code.contains("    _note: str"));
        assert!(code.contains("    lines: list[OrderLine] = field(default_factory=list)"));
        assert!(code.contains("    orderStatus: OrderStatus"));
        assert!(code.contains(
            "    def place(self, item: Item, qty: Optional[float] = None) -> Order:\n        raise NotImplementedError"
        ));
        assert!(code.contains(
            "    id: str\n    _note: str\n    orderStatus: OrderStatus\n    label: Optional[str] = None\n    lines: list[OrderLine] = field(default_factory=list)"
        ));
        assert!(code.contains("OrderState = Literal[\"Draft\", \"Placed\"]"));
        assert!(code.contains("from typing import Any, Literal, Optional"));
        assert!(code.contains("order_transitions: dict[str, list[dict[str, Any]]] = {"));
        assert!(code.contains(
            "    \"Draft\": [{\"event\": \"place\", \"to\": \"Placed\", \"guard\": \"valid\", \"action\": \"save()\"}],"
        ));
    }

    #[test]
    fn empty_model_still_generates_header() {
        assert!(
            generate_code(&UmlModel::default(), UmlLanguage::Typescript)
                .contains("Generated from the UML model")
        );
    }
}
