export function createWaystoneTestWorker(): Worker {
  return new Worker(new URL("./waystoneTestWorker.ts", import.meta.url), {
    type: "module",
  });
}
