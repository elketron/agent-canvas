import { describe, expect, test } from "bun:test";
import * as store from "../src/store";
import { generateCode } from "../src/uml-codegen";

function model() {
  const c = store.createCanvas("Codegen", "uml");
  store.umlDefineClass(c.id, { name: "Entity", kind: "interface", operations: ["id(): string"] });
  store.umlDefineClass(c.id, { name: "OrderStatus", kind: "enum", values: ["Draft", "Placed"] });
  store.umlDefineClass(c.id, {
    name: "Order", stereotype: "abstract",
    attributes: ["+ id: string", "- note: string", "label?: string"],
    operations: ["place(item: Item, qty?: number): Order", "abstract validate(): void", "static create(): Order"],
  });
  store.umlDefineClass(c.id, { name: "OrderLine", attributes: ["sku: string"] });
  store.umlRelate(c.id, { from: "Order", to: "OrderLine", kind: "composition", to_mult: "0..*", to_role: "lines" });
  store.umlRelate(c.id, { from: "Order", to: "Entity", kind: "inheritance" });
  store.umlRelate(c.id, { from: "Order", to: "OrderStatus", kind: "association", to_mult: "1" });
  store.umlAddState(c.id, { name: "Draft", class: "Order", initial: true });
  store.umlAddState(c.id, { name: "Placed", class: "Order", final: true });
  store.umlAddTransition(c.id, { from: "Draft", to: "Placed", event: "place", guard: "valid", action: "save()" });
  store.umlAddSequence(c.id, { name: "Checkout", lifelines: ["Client", "Order"] });
  store.umlAddMessage(c.id, "Checkout", { from: "Client", to: "Order", name: "place(cart)" });
  store.umlRelate(c.id, { from: "OrderLine", to: "OrderLine", kind: "aggregation", to_mult: "0..*", to_role: "children" });
  return store.getUml(c.id);
}

describe("uml code generation", () => {
  test("typescript", () => {
    const code = generateCode(model(), "typescript");
    expect(code).toContain('export enum OrderStatus {\n  Draft = "Draft",\n  Placed = "Placed",\n}');
    expect(code).toContain("export interface Entity {\n  id(): string;\n}");
    expect(code).toContain("export abstract class Order extends Entity {");
    expect(code).toContain("  id: string;");
    expect(code).toContain("  private note: string;");
    expect(code).toContain("  label?: string;");
    expect(code).toContain("  children: OrderLine[];");
    expect(code).toContain("  lines: OrderLine[];");
    expect(code).toContain("  orderStatus: OrderStatus;");
    expect(code).toContain('  place(item: Item, qty?: number): Order {\n    throw new Error("not implemented");\n  }');
    expect(code).toContain("  abstract validate(): void;");
    expect(code).toContain("  static create(): Order {");
    expect(code).toContain('export type OrderState = "Draft" | "Placed";');
    expect(code).toContain("export const orderTransitions: Record<OrderState, OrderTransition[]> = {");
    expect(code).toContain('  "Draft": [{ event: "place", to: "Placed", guard: "valid", action: "save()" }],');
    expect(code).toContain('  "Placed": [],');
    expect(code).toContain(" * Sequence: Checkout");
    expect(code).toContain(" *   Client -> Order: place(cart)");
  });

  test("python", () => {
    const code = generateCode(model(), "python");
    expect(code).toContain("class OrderStatus(Enum):");
    expect(code).toContain("@dataclass\nclass Order(Entity):");
    expect(code).toContain("    id: str");
    expect(code).toContain("    _note: str");
    expect(code).toContain("    lines: list[OrderLine] = field(default_factory=list)");
    expect(code).toContain("    orderStatus: OrderStatus");
    expect(code).toContain("    def place(self, item: Item, qty: Optional[float] = None) -> Order:\n        raise NotImplementedError");
    // Fields with defaults come after the ones without, as a dataclass requires.
    expect(code).toContain("    id: str\n    _note: str\n    orderStatus: OrderStatus\n    label: Optional[str] = None\n    lines: list[OrderLine] = field(default_factory=list)");
    expect(code).toContain('OrderState = Literal["Draft", "Placed"]');
    expect(code).toContain("from typing import Any, Literal, Optional");
    expect(code).toContain("order_transitions: dict[str, list[dict[str, Any]]] = {");
    expect(code).toContain('    "Draft": [{"event": "place", "to": "Placed", "guard": "valid", "action": "save()"}],');
  });

  test("an empty model still generates a header", () => {
    expect(generateCode(store.EMPTY_UML)).toContain("Generated from the UML model");
  });
});
