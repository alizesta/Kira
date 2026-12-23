// Island reply: while another app (a game) has focus, Kira's finished answer drops down
// from the top centre of the screen as a small click-through island, then disappears.
const WIDTH = 380;
const HEIGHT = 112;
const LEAVE_MS = 260;

export function toastText(text) {
  const clean = String(text || "").replace(/```[\s\S]*?```/g, " … ").replace(/[*_#`>]+/g, "").replace(/\s+/g, " ").trim();
  return clean.length > 200 ? clean.slice(0, 199) + "…" : clean;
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
    const text = toastText(type === "request_failed" ? event.payload?.message : buffers.get(id));
    buffers.delete(id);
    if (text && type !== "request_cancelled") onReply(text);
  };
}

export function createIslandReply(tauri, render) {
  let timer = 0;
  let active = false;
  let queue = Promise.resolve();
  const win = () => tauri.window.getCurrentWindow();

  const close = async () => {
    const current = win();
    await current.hide();
    render(null);
    active = false;
    await current.setIgnoreCursorEvents(false);
    await current.setFocusable(true);
    await current.setShadow(true);
    await current.setSize(new tauri.dpi.LogicalSize(300, 420));
    await current.setMinSize(new tauri.dpi.LogicalSize(260, 340));
    await current.center();
  };

  const open = async text => {
    const current = win();
    const main = await tauri.window.Window.getByLabel("main");
    // Nothing to do if the user is already looking at Kira.
    if (main && await main.isFocused()) return;
    if (!active && await current.isVisible()) return;
    clearTimeout(timer);
    active = true;
    render({ text, leaving: false });
    await current.setShadow(false);
    await current.setFocusable(false);
    await current.setIgnoreCursorEvents(true);
    await current.setMinSize(null);
    await current.setSize(new tauri.dpi.LogicalSize(WIDTH, HEIGHT));
    const screen = await tauri.window.primaryMonitor();
    if (screen) {
      const scale = screen.scaleFactor;
      await current.setPosition(new tauri.dpi.PhysicalPosition(
        Math.round(screen.position.x + (screen.size.width - WIDTH * scale) / 2),
        screen.position.y));
    }
    await current.show();
    timer = setTimeout(() => {
      render({ text, leaving: true });
      timer = setTimeout(() => { queue = queue.then(close).catch(() => {}); }, LEAVE_MS);
    }, toastDuration(text));
  };

  return text => { queue = queue.then(() => open(text)).catch(() => {}); return queue; };
}
