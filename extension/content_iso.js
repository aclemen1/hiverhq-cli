// hiver-cli bridge — isolated-world content script.
//
// Relays between the background service worker (chrome.runtime) and the
// page's MAIN world (window.postMessage), because grexit lives in the MAIN
// world and only isolated-world scripts can use chrome.* APIs.

let seq = 0;
const pending = new Map();

window.addEventListener("message", (event) => {
  if (event.source !== window) return;
  const d = event.data;
  if (!d || d.__hiverBridge !== "res") return;
  const cb = pending.get(d.rid);
  if (cb) {
    pending.delete(d.rid);
    cb(d.payload);
  }
});

chrome.runtime.onMessage.addListener((msg, _sender, sendResponse) => {
  if (!msg || !msg.hiverBridge) return false;
  const rid = ++seq;
  pending.set(rid, sendResponse);
  setTimeout(() => {
    if (pending.has(rid)) {
      pending.delete(rid);
      sendResponse({ ok: false, error: "bridge: MAIN-world call timed out" });
    }
  }, 30000);
  window.postMessage(
    { __hiverBridge: "req", rid, method: msg.method, path: msg.path, params: msg.params },
    "*"
  );
  return true; // keep sendResponse alive for the async reply
});
