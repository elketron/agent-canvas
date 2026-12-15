// WASI Preview 1 imports used by Lua's libc. No preopened files or process environment.
let memory;
export function bind(heap) { memory = heap; }
const view = () => new DataView(memory.buffer);
export function environ_sizes_get(count, size) {
  view().setUint32(count, 0, true);
  view().setUint32(size, 0, true);
  return 0;
}
export function environ_get() { return 0; }
export function clock_time_get(id, precision, out) {
  const ms = id === 0 ? Date.now() : performance.now();
  view().setBigUint64(out, BigInt(Math.floor(ms * 1e6)), true);
  return 0;
}
export function random_get(ptr, size) {
  for (let i = 0; i < size; i += 65536) {
    crypto.getRandomValues(new Uint8Array(memory.buffer, ptr + i, Math.min(65536, size - i)));
  }
  return 0;
}
export function proc_exit(status) { throw new Error(`Lua exited with status ${status}`); }
const badFd = () => 8; // WASI errno BADF
export {
  badFd as fd_close, badFd as fd_fdstat_get, badFd as fd_fdstat_set_flags,
  badFd as fd_prestat_get, badFd as fd_prestat_dir_name, badFd as fd_read,
  badFd as fd_renumber, badFd as fd_seek, badFd as fd_write, badFd as path_open,
  badFd as path_remove_directory, badFd as path_rename, badFd as path_unlink_file,
};
