// Code generation from a canvas UML model: classes, interfaces, enums, relations, state machines and sequences.
import type { UmlClass, UmlModel, UmlOperation, UmlState } from "./store";

export type UmlLanguage = "typescript" | "python";

const lowerFirst = (s: string) => s.charAt(0).toLowerCase() + s.slice(1);
const plural = (s: string) => (s.endsWith("s") ? s : `${s}s`);
const byId = (m: UmlModel) => new Map(m.classes.map((c) => [c.id, c]));
const isMany = (mult: string | undefined, fallback: boolean) => (mult === undefined ? fallback : /\*|n|many/i.test(mult));

function ownedFields(c: UmlClass, m: UmlModel) {
  const out: Array<{ name: string; type: string; comment?: string }> = [];
  for (const r of m.relations) {
    if (r.from !== c.id || !["association", "composition", "aggregation"].includes(r.kind)) continue;
    const target = byId(m).get(r.to);
    if (!target) continue;
    const many = isMany(r.toMult, r.kind !== "association");
    out.push({
      name: r.toRole ?? (many ? plural(lowerFirst(target.name)) : lowerFirst(target.name)),
      type: many ? `${target.name}[]` : target.name,
      ...(r.name ? { comment: r.name } : {}),
    });
  }
  return out;
}

function machines(m: UmlModel): Array<{ base: string; states: UmlState[] }> {
  const groups = new Map<string, UmlState[]>();
  for (const s of m.states) {
    const key = s.classId ?? "";
    if (!groups.has(key)) groups.set(key, []);
    groups.get(key)!.push(s);
  }
  const ids = byId(m);
  return [...groups.entries()].map(([classId, states]) => ({ base: classId ? ids.get(classId)?.name ?? "Machine" : "Machine", states }));
}

// ---- TypeScript ------------------------------------------------------------------
const tsVis = (v: string) => (v === "-" ? "private " : v === "#" ? "protected " : "");
const tsParams = (o: UmlOperation) => o.params.map((p) => `${p.name}${p.optional ? "?" : ""}: ${p.type}`).join(", ");
const opt = (a: { optional?: boolean }) => (a.optional ? "?" : "");

function typescript(m: UmlModel): string {
  const ids = byId(m);
  const stateById = new Map(m.states.map((s) => [s.id, s]));
  const out: string[] = ["// Generated from the UML model. Edit the model, not this file.", ""];

  if (m.sequences.length) {
    out.push("/*");
    for (const q of m.sequences) {
      const name = (id: string) => q.lifelines.find((l) => l.id === id)?.name ?? id;
      out.push(` * Sequence: ${q.name}`);
      for (const msg of q.messages) out.push(` *   ${name(msg.from)} -> ${name(msg.to)}: ${msg.name}${msg.kind === "return" ? " (return)" : msg.kind === "async" ? " (async)" : ""}`);
    }
    out.push(" */", "");
  }

  for (const c of m.classes.filter((x) => x.kind === "enum")) {
    out.push(`export enum ${c.name} {`);
    for (const v of c.values) out.push(`  ${v} = ${JSON.stringify(v)},`);
    out.push("}", "");
  }

  for (const c of m.classes.filter((x) => x.kind !== "enum")) {
    const parents = m.relations.filter((r) => r.from === c.id && r.kind === "inheritance").map((r) => ids.get(r.to)?.name).filter(Boolean);
    const ifaces = m.relations.filter((r) => r.from === c.id && r.kind === "realization").map((r) => ids.get(r.to)?.name).filter(Boolean);
    const fields = ownedFields(c, m);
    if (c.kind === "interface") {
      out.push(`export interface ${c.name}${parents.length ? ` extends ${parents.join(", ")}` : ""} {`);
      for (const a of c.attributes) out.push(`  ${a.name}${opt(a)}: ${a.type};`);
      for (const f of fields) out.push(`  ${f.name}: ${f.type};${f.comment ? ` // ${f.comment}` : ""}`);
      for (const o of c.operations) out.push(`  ${o.name}(${tsParams(o)}): ${o.returns};`);
      out.push("}", "");
      continue;
    }
    const abstract = c.stereotype === "abstract" ? "abstract " : "";
    const heritage = [parents.length ? `extends ${parents[0]}` : "", ifaces.length ? `implements ${ifaces.join(", ")}` : ""].filter(Boolean).join(" ");
    out.push(`export ${abstract}class ${c.name}${heritage ? ` ${heritage}` : ""} {`);
    for (const a of c.attributes) out.push(`  ${tsVis(a.visibility)}${a.isStatic ? "static " : ""}${a.name}${opt(a)}: ${a.type};`);
    for (const f of fields) out.push(`  ${f.name}: ${f.type};${f.comment ? ` // ${f.comment}` : ""}`);
    if (c.attributes.length || fields.length) out.push("");
    for (const o of c.operations) {
      const mods = `${tsVis(o.visibility)}${o.isStatic ? "static " : ""}${o.isAbstract ? "abstract " : ""}`;
      if (o.isAbstract) { out.push(`  ${mods}${o.name}(${tsParams(o)}): ${o.returns};`); continue; }
      out.push(`  ${mods}${o.name}(${tsParams(o)}): ${o.returns} {`, `    throw new Error("not implemented");`, "  }");
    }
    out.push("}", "");
  }

  for (const { base, states } of machines(m)) {
    const type = `${base}State`;
    out.push(`export type ${type} = ${states.map((s) => JSON.stringify(s.name)).join(" | ")};`, "");
    out.push(`export interface ${base}Transition { event: string; to: ${type}; guard?: string; action?: string }`, "");
    out.push(`export const ${lowerFirst(base)}Transitions: Record<${type}, ${base}Transition[]> = {`);
    for (const s of states) {
      const list = m.transitions.filter((t) => t.from === s.id).map((t) => {
        const to = stateById.get(t.to)?.name ?? "";
        return `{ event: ${JSON.stringify(t.event ?? "")}, to: ${JSON.stringify(to)}${t.guard ? `, guard: ${JSON.stringify(t.guard)}` : ""}${t.action ? `, action: ${JSON.stringify(t.action)}` : ""} }`;
      });
      out.push(`  ${JSON.stringify(s.name)}: [${list.join(", ")}],`);
    }
    out.push("};", "");
  }
  return out.join("\n");
}

// ---- Python ----------------------------------------------------------------------
const PY_TYPES: Record<string, string> = { string: "str", number: "float", int: "int", boolean: "bool", bool: "bool", any: "Any", void: "None", date: "date", datetime: "datetime" };
function pyType(t: string): string {
  const s = t.trim();
  if (PY_TYPES[s]) return PY_TYPES[s];
  const arr = /^(.+)\[\]$/.exec(s);
  if (arr) return `list[${pyType(arr[1])}]`;
  const opt = /^(.+)\s*\|\s*(null|None)$/.exec(s);
  if (opt) return `Optional[${pyType(opt[1])}]`;
  return s;
}
const pyVis = (v: string) => (v === "-" ? "_" : v === "#" ? "_" : "");

function python(m: UmlModel): string {
  const ids = byId(m);
  const stateById = new Map(m.states.map((s) => [s.id, s]));
  const out: string[] = [
    "# Generated from the UML model. Edit the model, not this file.",
    "from __future__ import annotations",
    "",
    "from dataclasses import dataclass, field",
    "from enum import Enum",
    "from typing import Any, Literal, Optional",
    "",
  ];
  if (m.sequences.length) {
    out.push('"""');
    for (const q of m.sequences) {
      const name = (id: string) => q.lifelines.find((l) => l.id === id)?.name ?? id;
      out.push(`Sequence: ${q.name}`);
      for (const msg of q.messages) out.push(`    ${name(msg.from)} -> ${name(msg.to)}: ${msg.name}${msg.kind === "return" ? " (return)" : ""}`);
    }
    out.push('"""', "");
  }
  for (const c of m.classes.filter((x) => x.kind === "enum")) {
    out.push(`class ${c.name}(Enum):`);
    for (const v of c.values) out.push(`    ${v} = ${JSON.stringify(v)}`);
    out.push("", "");
  }
  for (const c of m.classes.filter((x) => x.kind !== "enum")) {
    const parents = m.relations.filter((r) => r.from === c.id && r.kind === "inheritance").map((r) => ids.get(r.to)?.name).filter(Boolean);
    const ifaces = m.relations.filter((r) => r.from === c.id && r.kind === "realization").map((r) => ids.get(r.to)?.name).filter(Boolean);
    const bases = [...parents, ...ifaces];
    out.push("@dataclass", `class ${c.name}${bases.length ? `(${bases.join(", ")})` : ""}:`);
    const fields = ownedFields(c, m);
    // A dataclass wants every field without a default before the first one with a default.
    const required: string[] = [], defaulted: string[] = [];
    for (const a of c.attributes) {
      if (a.optional) defaulted.push(`    ${pyVis(a.visibility)}${a.name}: Optional[${pyType(a.type)}] = None`);
      else required.push(`    ${pyVis(a.visibility)}${a.name}: ${pyType(a.type)}`);
    }
    for (const f of fields) {
      const line = `    ${f.name}: ${pyType(f.type)}`;
      const note = f.comment ? `  # ${f.comment}` : "";
      if (f.type.endsWith("[]")) defaulted.push(`${line} = field(default_factory=list)${note}`);
      else required.push(`${line}${note}`);
    }
    const lines = [...required, ...defaulted];
    if (!lines.length && !c.operations.length) lines.push("    pass");
    out.push(...lines);
    for (const o of c.operations) {
      const params = o.params.map((p) => (p.optional ? `${p.name}: Optional[${pyType(p.type)}] = None` : `${p.name}: ${pyType(p.type)}`)).join(", ");
      out.push("", `    def ${o.name}(self${params ? `, ${params}` : ""}) -> ${pyType(o.returns)}:`, `        raise NotImplementedError`);
    }
    out.push("", "");
  }
  for (const { base, states } of machines(m)) {
    // Literal[...]: a bare "A" | "B" would apply | to two strings and fail when the module loads.
    out.push(`${base}State = Literal[${states.map((s) => JSON.stringify(s.name)).join(", ")}]`, "");
    out.push(`${lowerFirst(base)}_transitions: dict[str, list[dict[str, Any]]] = {`);
    for (const s of states) {
      const list = m.transitions.filter((t) => t.from === s.id).map((t) =>
        `{"event": ${JSON.stringify(t.event ?? "")}, "to": ${JSON.stringify(stateById.get(t.to)?.name ?? "")}${t.guard ? `, "guard": ${JSON.stringify(t.guard)}` : ""}${t.action ? `, "action": ${JSON.stringify(t.action)}` : ""}}`);
      out.push(`    ${JSON.stringify(s.name)}: [${list.join(", ")}],`);
    }
    out.push("}", "");
  }
  return out.join("\n");
}

export function generateCode(model: UmlModel, language: UmlLanguage = "typescript"): string {
  return language === "python" ? python(model) : typescript(model);
}
