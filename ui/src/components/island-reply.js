// Island reply: while another app (a game) has focus, Kira's finished answer drops down
// from the top centre of the screen as a small click-through island, then disappears.
const WIDTH = 380;
const HEIGHT = 112;
const LEAVE_MS = 260;
const BAR_WIDTH = 96;
const BAR_HEIGHT = 24;
const ALERT_MS = 6000;
const LINGER_MS = 2500;
const REPEAT_MS = 30000;

export function toastText(text) {
  const clean = String(text || "").replace(/```[\s\S]*?```/g, " … ").replace(/[*_#`>]+/g, "").replace(/\s+/g, " ").trim();
  return clean.length > 200 ? clean.slice(0, 199) + "…" : clean;
}

// The point is given in thousandths of the screen, from its left and top edge.
export function screenPoint(text) {
  const match = /\[\[at:\s*(\d+)\s*,\s*(\d+)\s*\]\]/.exec(String(text || ""));
  if (!match) return null;
  const [x, y] = [Number(match[1]), Number(match[2])];
  return x <= 1000 && y <= 1000 ? { x, y } : null;
}

// Top centre by default; otherwise just under the point, or above it near the bottom edge.
export function islandPosition(screen, point) {
  const { position, size, scaleFactor: scale } = screen;
  const [width, height, gap] = [WIDTH * scale, HEIGHT * scale, 24 * scale];
  let left = position.x + (size.width - width) / 2;
  let top = position.y;
  if (point) {
    const x = position.x + size.width * point.x / 1000;
    const y = position.y + size.height * point.y / 1000;
    left = Math.min(Math.max(x - width / 2, position.x), position.x + size.width - width);
    top = y + gap + height <= position.y + size.height ? y + gap : Math.max(y - gap - height, position.y);
  }
  return { x: Math.round(left), y: Math.round(top) };
}

export const toastDuration = text => Math.min(14000, 4000 + text.length * 50);

// Feed bridge events in; calls onReply(text) once per completed request.
export function createReplyCollector(onReply) {
  const buffers = new Map();
  return raw => {
    let data;
    try { data = JSON.parse(raw); } catch { return; }
    if (data?.kind === "stream") {
      const { request_id: id, chunk } = data.stream;
      buffers.set(id, (buffers.get(id) || "") + chunk);
      return;
    }
    const event = data?.kind === "event" ? data.event : data;
    const type = event?.event_type;
    if (type !== "request_completed" && type !== "request_failed" && type !== "request_cancelled") return;
    const id = event.request_id || event.payload?.request_id;
    const raw_text = type === "request_failed" ? event.payload?.message : buffers.get(id);
    const point = screenPoint(raw_text);
    const text = toastText(String(raw_text || "").replace(/\[\[at:[^\]]*\]\]/g, ""));
    buffers.delete(id);
    if (text && type !== "request_cancelled") onReply(text, point);
  };
}

export function createIslandReply(tauri, render) {
  let timer = 0;
  let replying = false;
  let vision = null;
  let alert = "";
  let alertTimer = 0;
  let linger = false;
  let lingerTimer = 0;
  let shown = false;
  const alerted = new Map();
  let reply = null;
  let queue = Promise.resolve();
  const win = () => tauri.window.getCurrentWindow();

  // Click-through, unfocusable and shadowless, at the top of the screen or next to a point.
  const place = async (width, height, point) => {
    const current = win();
    await current.setShadow(false);
    await current.setFocusable(false);
    await current.setIgnoreCursorEvents(true);
    await current.setMinSize(null);
    await current.setSize(new tauri.dpi.LogicalSize(width, height));
    const screen = await tauri.window.primaryMonitor();
    if (screen) {
      const at = islandPosition(screen, point);
      if (width !== WIDTH) at.x += Math.round((WIDTH - width) * screen.scaleFactor / 2);
      await current.setPosition(new tauri.dpi.PhysicalPosition(at.x, at.y));
    }
    await current.show();
    shown = true;
  };

  // What the window holds when no reply is up: an error, the cat bar, or nothing.
  const sync = async () => {
    if (replying) return;
    if (alert) {
      render({ bar: true, eyes: "error", error: alert });
      return place(WIDTH, HEIGHT);
    }
    if (vision?.on || linger) {
      render({ bar: true, eyes: vision.eyes });
      return place(BAR_WIDTH, BAR_HEIGHT);
    }
    if (!shown) return;
    shown = false;
    const current = win();
    await current.hide();
    render(null);
    await current.setIgnoreCursorEvents(false);
    await current.setFocusable(true);
    await current.setShadow(true);
    await current.setSize(new tauri.dpi.LogicalSize(300, 420));
    await current.setMinSize(new tauri.dpi.LogicalSize(260, 340));
    await current.center();
  };

  const close = async () => {
    replying = false;
    reply = null;
    await sync();
  };

  const open = async (text, point) => {
    const main = await tauri.window.Window.getByLabel("main");
    // Nothing to do if the user is already looking at Kira, unless the reply points somewhere.
    if (!point && main && await main.isFocused()) return;
    clearTimeout(timer);
    replying = true;
    reply = { text, leaving: false };
    render({ ...reply, eyes: vision?.eyes });
    await place(WIDTH, HEIGHT, point);
    timer = setTimeout(() => {
      reply = { text, leaving: true };
      render({ ...reply, eyes: vision?.eyes });
      timer = setTimeout(() => { queue = queue.then(close).catch(() => {}); }, LEAVE_MS);
    }, toastDuration(text));
  };

  const run = task => { queue = queue.then(task).catch(() => {}); return queue; };
  const show = (text, point) => run(() => open(text, point));
  const stay = () => {
    clearTimeout(lingerTimer);
    linger = true;
    lingerTimer = setTimeout(() => run(() => { linger = false; return sync(); }), LINGER_MS);
  };
  show.setVision = next => run(async () => {
    const before = vision;
    if (before && before.on === next.on && before.eyes === next.eyes && before.error === next.error) return;
    vision = next;
    // An error left over from before the app opened is not news.
    if (!before && !next.on) { if (next.error) alerted.set(next.error, Date.now()); return; }
    if (next.error && Date.now() - (alerted.get(next.error) ?? -REPEAT_MS) >= REPEAT_MS) {
      alerted.set(next.error, Date.now());
      alert = next.error;
      clearTimeout(alertTimer);
      alertTimer = setTimeout(() => run(() => { alert = ""; if (!vision.on) stay(); return sync(); }), ALERT_MS);
    }
    if (before?.on && !next.on) stay();
    if (replying) render({ ...reply, eyes: next.eyes });
    else await sync();
  });
  show.idle = () => queue;
  return show;
}
