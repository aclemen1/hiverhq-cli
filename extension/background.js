// hiver-cli bridge — background service worker.
//
// Maintains a WebSocket to the local `hiver bridge` daemon. When the daemon
// forwards a `call` (from the CLI), the worker asks a Hiver Gmail tab's
// content script to perform it via grexit.HiverAxios — Hiver's own helper,
// which assembles the base URL, session cookies and CSRF token. The call
// therefore runs in a first-party web context (the only place the session
// cookies flow); a background fetch cannot do this (Chrome blocks cross-site
// cookies for extension service workers).
//
// The WebSocket both carries traffic and keeps the MV3 worker alive.

const DAEMON_URL = "ws://127.0.0.1:8765";
let ws = null;
let reconnectTimer = null;

function log(...a) {
  console.log("[hiver-bridge]", ...a);
}

function connect() {
  if (ws && (ws.readyState === WebSocket.OPEN || ws.readyState === WebSocket.CONNECTING)) return;
  try {
    ws = new WebSocket(DAEMON_URL);
  } catch (e) {
    scheduleReconnect();
    return;
  }
  ws.onopen = () => {
    log("connected to daemon");
    ws.send(JSON.stringify({ type: "hello", role: "extension", version: "0.3.0" }));
  };
  ws.onmessage = async (event) => {
    let msg;
    try {
      msg = JSON.parse(event.data);
    } catch (e) {
      return;
    }
    if (msg.type !== "call") return;
    const reply = await handleCall(msg);
    reply.type = "result";
    reply.id = msg.id;
    try {
      ws.send(JSON.stringify(reply));
    } catch (e) {}
  };
  ws.onclose = () => {
    ws = null;
    scheduleReconnect();
  };
  ws.onerror = () => {
    try { ws.close(); } catch (e) {}
  };
}

function scheduleReconnect() {
  if (reconnectTimer) return;
  reconnectTimer = setTimeout(() => {
    reconnectTimer = null;
    connect();
  }, 2000);
}

// Forward a call to a Hiver Gmail tab's content script and await its result.
async function handleCall(msg) {
  const tabs = await chrome.tabs.query({ url: "https://mail.google.com/*" });
  if (!tabs.length) {
    return {
      ok: false,
      error: "no Hiver Gmail tab open (mail.google.com). Open Gmail with the Hiver extension loaded.",
    };
  }
  let lastErr = "no responsive Gmail tab";
  for (const tab of tabs) {
    try {
      const res = await chrome.tabs.sendMessage(tab.id, {
        hiverBridge: true,
        method: msg.method || "GET",
        path: msg.path,
        params: msg.params || {},
      });
      if (res && res.ok !== undefined) return res;
      lastErr = (res && res.error) || lastErr;
    } catch (e) {
      lastErr = String(e && e.message ? e.message : e);
    }
  }
  return { ok: false, error: lastErr + " (reload the Gmail tab so the bridge content script injects)" };
}

chrome.alarms.create("hiver-bridge-keepalive", { periodInMinutes: 0.5 });
chrome.alarms.onAlarm.addListener((a) => {
  if (a.name === "hiver-bridge-keepalive" && (!ws || ws.readyState !== WebSocket.OPEN)) connect();
});

connect();
