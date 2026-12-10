export function call(command, payload = {}, characterId = payload?.character_id) {
  const bridge = window.kiraBridge;
  if (!bridge?.dispatch) return Promise.reject(new Error("Kira Core is not connected."));
  const request = JSON.stringify({ protocol_version: 1, request_id: "p-" + Date.now() + "-" + Math.random().toString(16).slice(2), command, payload, character_id: characterId });
  return new Promise((resolve, reject) => {
    let done = false;
    const finish = raw => {
      if (done || raw === undefined) return;
      done = true;
      try {
        const r = typeof raw === "string" ? JSON.parse(raw) : raw;
        if (r.ok === false) reject(new Error(r.error?.message || r.error?.code || "failed"));
        else resolve(r.payload && Object.prototype.hasOwnProperty.call(r.payload, "result") ? r.payload.result : r.payload);
      } catch (e) { reject(e); }
    };
    const out = bridge.dispatch(request, finish);
    out?.then?.(finish, reject);
  });
}
