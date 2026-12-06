// .acanvas bundles: a zip holding a set of related canvases, so they travel and load together.
//
//   manifest.json            { format: "agent-canvas-bundle", version: 1, root, canvases: [...], assets: [] }
//   canvases/<id>.json       one canvas (nodes, edges, layout, flows, UML, annotations, links, …)
//   canvases/<id>.shared.json  that canvas's shared UI state ({ key: value }), when it has any
//   assets/…                 reserved for images and other files boards refer to (none are written yet)
//
// Entries are only ever read into memory, never written to disk by name, and reading is bounded
// (entry count, sizes, CRC), so a hostile bundle cannot write files or exhaust memory.
import { deflateRawSync, inflateRawSync } from "node:zlib";
import * as store from "./store";

export const BUNDLE_FORMAT = "agent-canvas-bundle";
export const BUNDLE_VERSION = 1;
export const BUNDLE_EXTENSION = ".acanvas";

const MAX_BUNDLE_BYTES = 64 * 1024 * 1024; // the zip itself
const MAX_ENTRY_BYTES = 32 * 1024 * 1024; // one file, uncompressed
const MAX_TOTAL_BYTES = 128 * 1024 * 1024; // every file, uncompressed
const MAX_ENTRIES = 2000;

export interface ManifestCanvas { id: string; name: string; mode: string; file: string; sharedFile?: string }
export interface Manifest {
  format: typeof BUNDLE_FORMAT;
  version: number;
  generator: string;
  exportedAt: string;
  root: string;
  canvases: ManifestCanvas[];
  assets: string[];
}

// ---- zip ---------------------------------------------------------------------------
const enc = new TextEncoder();
const dec = new TextDecoder("utf-8", { fatal: true });
const crc32 = (data: Uint8Array) => Bun.hash.crc32(data) >>> 0;

function dosDateTime(d: Date) {
  const time = (d.getHours() << 11) | (d.getMinutes() << 5) | Math.floor(d.getSeconds() / 2);
  const date = ((Math.max(1980, d.getFullYear()) - 1980) << 9) | ((d.getMonth() + 1) << 5) | d.getDate();
  return { time, date };
}

/** Build a zip (deflate, or stored when deflate does not help) from in-memory files. */
export function zip(files: Array<{ name: string; data: Uint8Array }>, at = new Date()): Uint8Array {
  const { time, date } = dosDateTime(at);
  const locals: Uint8Array[] = [];
  const centrals: Uint8Array[] = [];
  let offset = 0;
  for (const f of files) {
    const name = enc.encode(f.name);
    const crc = crc32(f.data);
    const deflated = deflateRawSync(f.data);
    const stored = deflated.length >= f.data.length;
    const body = stored ? f.data : deflated;
    const method = stored ? 0 : 8;

    const local = new Uint8Array(30 + name.length);
    const lv = new DataView(local.buffer);
    lv.setUint32(0, 0x04034b50, true);
    lv.setUint16(4, 20, true); // version needed
    lv.setUint16(6, 0x0800, true); // UTF-8 names
    lv.setUint16(8, method, true);
    lv.setUint16(10, time, true);
    lv.setUint16(12, date, true);
    lv.setUint32(14, crc, true);
    lv.setUint32(18, body.length, true);
    lv.setUint32(22, f.data.length, true);
    lv.setUint16(26, name.length, true);
    lv.setUint16(28, 0, true);
    local.set(name, 30);

    const central = new Uint8Array(46 + name.length);
    const cv = new DataView(central.buffer);
    cv.setUint32(0, 0x02014b50, true);
    cv.setUint16(4, 20, true); // version made by
    cv.setUint16(6, 20, true); // version needed
    cv.setUint16(8, 0x0800, true);
    cv.setUint16(10, method, true);
    cv.setUint16(12, time, true);
    cv.setUint16(14, date, true);
    cv.setUint32(16, crc, true);
    cv.setUint32(20, body.length, true);
    cv.setUint32(24, f.data.length, true);
    cv.setUint16(28, name.length, true);
    cv.setUint32(42, offset, true);
    central.set(name, 46);

    locals.push(local, body);
    centrals.push(central);
    offset += local.length + body.length;
  }
  const centralSize = centrals.reduce((n, c) => n + c.length, 0);
  const end = new Uint8Array(22);
  const ev = new DataView(end.buffer);
  ev.setUint32(0, 0x06054b50, true);
  ev.setUint16(8, files.length, true);
  ev.setUint16(10, files.length, true);
  ev.setUint32(12, centralSize, true);
  ev.setUint32(16, offset, true);

  const out = new Uint8Array(offset + centralSize + end.length);
  let pos = 0;
  for (const part of [...locals, ...centrals, end]) { out.set(part, pos); pos += part.length; }
  return out;
}

const bad = (msg: string) => new store.HttpError(400, `not a valid ${BUNDLE_EXTENSION} bundle: ${msg}`);

/** Read every file of a zip into memory, with limits. Directories are skipped. */
export function unzip(bytes: Uint8Array): Map<string, Uint8Array> {
  if (bytes.length > MAX_BUNDLE_BYTES) throw new store.HttpError(413, `bundle is larger than ${MAX_BUNDLE_BYTES / 1024 / 1024} MB`);
  if (bytes.length < 22) throw bad("too short to be a zip file");
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);

  // The end-of-central-directory record sits at the end, after an optional comment of up to 64 KB.
  let eocd = -1;
  for (let i = bytes.length - 22; i >= Math.max(0, bytes.length - 22 - 0xffff); i--) {
    if (view.getUint32(i, true) === 0x06054b50) { eocd = i; break; }
  }
  if (eocd < 0) throw bad("no zip directory found");
  const count = view.getUint16(eocd + 10, true);
  const cdSize = view.getUint32(eocd + 12, true);
  const cdOffset = view.getUint32(eocd + 16, true);
  if (count === 0xffff || cdOffset === 0xffffffff) throw bad("zip64 archives are not supported");
  if (count > MAX_ENTRIES) throw new store.HttpError(413, `bundle has more than ${MAX_ENTRIES} files`);
  if (cdOffset + cdSize > eocd) throw bad("zip directory is out of bounds");

  const files = new Map<string, Uint8Array>();
  let total = 0;
  let p = cdOffset;
  for (let i = 0; i < count; i++) {
    if (p + 46 > eocd || view.getUint32(p, true) !== 0x02014b50) throw bad("corrupt zip directory");
    const flags = view.getUint16(p + 8, true);
    const method = view.getUint16(p + 10, true);
    const crc = view.getUint32(p + 16, true);
    const compSize = view.getUint32(p + 20, true);
    const size = view.getUint32(p + 24, true);
    const nameLen = view.getUint16(p + 28, true);
    const extraLen = view.getUint16(p + 30, true);
    const commentLen = view.getUint16(p + 32, true);
    const localOffset = view.getUint32(p + 42, true);
    if (p + 46 + nameLen > eocd) throw bad("corrupt zip directory");
    let name: string;
    try { name = dec.decode(bytes.subarray(p + 46, p + 46 + nameLen)); } catch { throw bad("a file name is not UTF-8"); }
    p += 46 + nameLen + extraLen + commentLen;

    if (name.endsWith("/")) continue; // directory
    if (flags & 0x1) throw bad(`"${name}" is encrypted`);
    if (method !== 0 && method !== 8) throw bad(`"${name}" uses an unsupported compression method`);
    if (!safeEntryName(name)) throw bad(`unsafe file name "${name}"`);
    if (files.has(name)) throw bad(`"${name}" appears twice`);
    if (size > MAX_ENTRY_BYTES) throw new store.HttpError(413, `"${name}" is larger than ${MAX_ENTRY_BYTES / 1024 / 1024} MB`);
    total += size;
    if (total > MAX_TOTAL_BYTES) throw new store.HttpError(413, `bundle unpacks to more than ${MAX_TOTAL_BYTES / 1024 / 1024} MB`);

    if (localOffset + 30 > bytes.length || view.getUint32(localOffset, true) !== 0x04034b50) throw bad(`"${name}" has no local header`);
    const dataStart = localOffset + 30 + view.getUint16(localOffset + 26, true) + view.getUint16(localOffset + 28, true);
    if (dataStart + compSize > bytes.length) throw bad(`"${name}" is truncated`);
    const raw = bytes.subarray(dataStart, dataStart + compSize);
    let data: Uint8Array;
    if (method === 0) data = raw;
    else {
      try { data = inflateRawSync(raw, { maxOutputLength: Math.max(1, size) }); } catch { throw bad(`"${name}" could not be decompressed`); }
    }
    if (data.length !== size || crc32(data) !== crc) throw bad(`"${name}" is damaged (size or checksum mismatch)`);
    files.set(name, data);
  }
  return files;
}

/** Relative, forward-slash paths without "." / ".." segments, drive letters or control characters. */
function safeEntryName(name: string): boolean {
  if (!name || name.length > 512 || name.startsWith("/") || name.includes("\\") || /[\u0000-\u001f]/.test(name)) return false;
  if (/^[a-z]:/i.test(name)) return false;
  return name.split("/").every((seg) => seg !== "" && seg !== "." && seg !== "..");
}

// ---- bundles -----------------------------------------------------------------------
const fileId = (id: string) => id.replace(/[^a-z0-9._-]+/gi, "-").replace(/^-+|-+$/g, "") || "canvas";

/**
 * Pack canvases into a bundle: the given canvases plus everything that belongs with them (drill-down and
 * child canvases, and with `links` related canvases too). The first id is the bundle's root.
 */
export function exportBundle(canvasIds: string[], opts: { links?: boolean } = {}): { bytes: Uint8Array; manifest: Manifest } {
  if (!canvasIds.length) throw new store.HttpError(400, "no canvas to export");
  const list = store.connectedCanvases(canvasIds, { links: opts.links ?? true });
  const files: Array<{ name: string; data: Uint8Array }> = [];
  const entries: ManifestCanvas[] = [];
  const usedNames = new Set<string>();
  for (const c of list) {
    let base = fileId(c.id);
    for (let i = 2; usedNames.has(base); i++) base = `${fileId(c.id)}-${i}`;
    usedNames.add(base);
    const { shared, sharedRev: _rev, session: _session, ...rest } = c;
    // Resolved marks are history, not something the next person needs to act on.
    const annotations = (rest.annotations ?? []).filter((a) => a.status !== "resolved");
    const live = new Set(annotations.map((a) => a.id));
    const batches = (rest.annotationBatches ?? [])
      .map((b) => ({ ...b, annotationIds: b.annotationIds.filter((id) => live.has(id)) }))
      .filter((b) => b.annotationIds.length);
    const snapshot = {
      ...rest,
      ...(annotations.length ? { annotations } : { annotations: undefined }),
      ...(batches.length ? { annotationBatches: batches } : { annotationBatches: undefined }),
    };
    const entry: ManifestCanvas = { id: c.id, name: c.name, mode: c.mode ?? "board", file: `canvases/${base}.json` };
    files.push({ name: entry.file, data: enc.encode(JSON.stringify(snapshot, null, 2)) });
    if (shared && Object.keys(shared).length) {
      entry.sharedFile = `canvases/${base}.shared.json`;
      files.push({ name: entry.sharedFile, data: enc.encode(JSON.stringify(shared, null, 2)) });
    }
    entries.push(entry);
  }
  const manifest: Manifest = {
    format: BUNDLE_FORMAT,
    version: BUNDLE_VERSION,
    generator: "agent-canvas",
    exportedAt: new Date().toISOString(),
    root: list[0].id,
    canvases: entries,
    assets: [],
  };
  files.unshift({ name: "manifest.json", data: enc.encode(JSON.stringify(manifest, null, 2)) });
  return { bytes: zip(files), manifest };
}

function readJson(files: Map<string, Uint8Array>, name: string): any {
  const data = files.get(name);
  if (!data) throw bad(`"${name}" is missing`);
  try { return JSON.parse(dec.decode(data)); } catch { throw bad(`"${name}" is not valid JSON`); }
}

/** Unpack a bundle and import its canvases as new canvases (fresh ids; references between them kept). */
export function importBundle(
  bytes: Uint8Array,
  opts: { namePrefix?: string; session?: string } = {},
): { imported: store.ImportedCanvas[]; root: string; manifest: Manifest } {
  const files = unzip(bytes);
  const manifest = readJson(files, "manifest.json");
  if (!manifest || manifest.format !== BUNDLE_FORMAT) throw bad("manifest.json is not an Agent Canvas manifest");
  if (typeof manifest.version !== "number" || manifest.version > BUNDLE_VERSION) {
    throw new store.HttpError(400, `bundle format version ${manifest.version} is newer than this canvas understands (${BUNDLE_VERSION}); update Agent Canvas`);
  }
  if (!Array.isArray(manifest.canvases) || !manifest.canvases.length) throw bad("the manifest lists no canvases");

  const snapshots = manifest.canvases.map((entry: any, i: number) => {
    if (!entry || typeof entry.file !== "string") throw bad(`manifest entry ${i + 1} has no file`);
    const canvas = readJson(files, entry.file);
    if (!canvas || typeof canvas !== "object" || !Array.isArray(canvas.nodes) || !Array.isArray(canvas.edges)) {
      throw bad(`"${entry.file}" is not a canvas`);
    }
    if (typeof entry.id === "string" && entry.id) canvas.id = entry.id;
    if (typeof entry.sharedFile === "string") canvas.shared = readJson(files, entry.sharedFile);
    return canvas;
  });
  const imported = store.importCanvasSnapshots(snapshots, opts.namePrefix ?? "", opts.session);
  const root = imported.find((c) => c.originalId === manifest.root)?.id ?? imported[0].id;
  return { imported, root, manifest };
}
