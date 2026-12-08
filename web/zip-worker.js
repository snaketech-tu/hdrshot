// Makes the .zip of "Download all" off the page's thread, as reading every
// file and computing their CRCs can take seconds for a large batch.
// Gets { files: [{ name, blob, modified }] } and answers { blob } or { error }.

import { zip } from "./zip.js";

self.onmessage = async ({ data }) => {
  try {
    const entries = [];
    for (const f of data.files) {
      entries.push({ name: f.name, bytes: new Uint8Array(await f.blob.arrayBuffer()), modified: f.modified });
    }
    self.postMessage({ blob: zip(entries) });
  } catch (e) {
    self.postMessage({ error: e instanceof Error ? e.message : String(e) });
  }
};
