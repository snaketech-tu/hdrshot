// Converts images in the background with the WebAssembly build of
// hdrshot-core (crates/hdrshot-web). The page sends the compiled module
// once, then one job at a time: { id, file, settings, convert, thumb }.

import init, { Settings, process, version } from "./pkg/hdrshot_web.js";

const THUMB_WIDTH = 200;
const THUMB_HEIGHT = 112;

let ready;

self.onmessage = async ({ data }) => {
  if (data.module) {
    ready = init({ module_or_path: data.module }).then(
      () => self.postMessage({ ready: true, version: version() }),
      (e) => self.postMessage({ initError: e instanceof Error ? e.message : String(e) }),
    );
    return;
  }
  const { id, file, settings: values, convert, thumb = true } = data;
  let settings;
  let result;
  try {
    await ready;
    const bytes = new Uint8Array(await file.arrayBuffer());
    settings = new Settings();
    for (const [key, value] of Object.entries(values)) settings[key] = value;
    // 0 × 0 skips the thumbnail the page already has.
    result = process(bytes, settings, thumb ? THUMB_WIDTH : 0, thumb ? THUMB_HEIGHT : 0, convert);
    const rgba = result.take_thumb();
    const reply = {
      id,
      width: result.width,
      height: result.height,
      format: result.format,
      hdrInput: result.hdr_input,
      black: result.black,
      thumb: rgba.length ? { width: result.thumb_width, height: result.thumb_height, rgba } : null,
      hdr: result.take_hdr(),
      sdr: result.take_sdr(),
    };
    const transfer = [reply.thumb?.rgba.buffer, reply.hdr?.buffer, reply.sdr?.buffer].filter(Boolean);
    self.postMessage(reply, transfer);
  } catch (e) {
    // A RuntimeError is a trap, usually running out of memory; the module
    // can't be trusted after one, so the page replaces this worker.
    self.postMessage({ id, error: e instanceof Error ? e.message : String(e), trapped: e instanceof WebAssembly.RuntimeError });
  } finally {
    try { result?.free(); } catch { /* freed with a trapped module */ }
    try { settings?.free(); } catch { /* freed with a trapped module */ }
  }
};
