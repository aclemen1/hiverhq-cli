// hiver-cli bridge — MAIN-world content script.
//
// Runs in the page's main world (same as Hiver), so it can call
// window.grexit.HiverAxios — Hiver's own HTTP helper, which assembles the
// base URL, session cookies, CSRF token and Bearer for internal endpoints.
// The bridge needs no secret extraction: Hiver signs the call.

window.addEventListener("message", async (event) => {
  if (event.source !== window) return;
  const d = event.data;
  if (!d || d.__hiverBridge !== "req") return;

  const reply = (payload) =>
    window.postMessage({ __hiverBridge: "res", rid: d.rid, payload }, "*");

  const g = window.grexit;
  if (!g || typeof g.HiverAxios !== "function") {
    reply({
      ok: false,
      error: "Hiver (grexit.HiverAxios) not found in this tab — is the Hiver extension loaded and initialised?",
    });
    return;
  }

  // Default the source-user email when the caller left it empty.
  const params = Object.assign({}, d.params || {});
  if ("email" in params && !params.email && g.USEREMAIL) params.email = g.USEREMAIL;

  try {
    const resp = await g.HiverAxios({ url: d.path, type: (d.method || "GET").toUpperCase(), params });
    const data = resp && (resp.data !== undefined ? resp.data : resp);
    reply({ ok: true, data });
  } catch (e) {
    reply({ ok: false, error: String(e && e.message ? e.message : e), status: e && e.status });
  }
});
