import React, { useEffect, useRef } from "react";
import { blendProfile, stringStrandY, targetProfile } from "./mood-wave.js";

const FALLBACK_COLOR = "#e9d5ff";

function drawString(ctx, width, height, params, time, color) {
  ctx.clearRect(0, 0, width, height);
  const middle = height / 2;
  const reach = height * 0.42;
  const count = Math.ceil(params.strands);
  const steps = Math.max(48, Math.round(width / 3));
  ctx.lineJoin = "round";
  ctx.lineCap = "round";
  ctx.strokeStyle = color;
  for (let k = count - 1; k >= 0; k -= 1) {
    const weight = Math.min(1, params.strands - k);
    if (weight <= 0) continue;
    const main = k === 0;
    ctx.globalAlpha = main ? 0.92 : weight * 0.5 * (1 - k / (count + 1));
    ctx.lineWidth = main ? 1.5 : 1;
    ctx.shadowColor = color;
    ctx.shadowBlur = main ? 4 : 0;
    ctx.beginPath();
    for (let i = 0; i <= steps; i += 1) {
      const x = i / steps;
      const y = middle - stringStrandY(params, x, time, k) * reach;
      if (i === 0) ctx.moveTo(x * width, y); else ctx.lineTo(x * width, y);
    }
    ctx.stroke();
  }
  ctx.globalAlpha = 1;
  ctx.shadowBlur = 0;
}

/**
 * A string pinned at both ends. Each emotion has its own way of vibrating (see mood-wave.js) and a
 * change of emotion morphs from one to the other. `emotion` is the canonical emotion id,
 * `level` is the intensity 0..1.
 */
export function MoodString({ emotion, level = 0.5 }) {
  const canvasRef = useRef(null);
  const targetRef = useRef(targetProfile(emotion, level));
  targetRef.current = targetProfile(emotion, level);

  useEffect(() => {
    const canvas = canvasRef.current;
    const ctx = canvas?.getContext("2d");
    if (!canvas || !ctx) return undefined;
    const reduceMotion = typeof window.matchMedia === "function"
      && window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    let current = { ...targetRef.current };
    let width = 0;
    let height = 0;
    let color = FALLBACK_COLOR;
    let frame = 0;
    let last = performance.now();
    let clock = 0;
    let raf = 0;

    const readColor = () => {
      const value = getComputedStyle(canvas).getPropertyValue("--kira-character-accent-soft").trim();
      color = value || FALLBACK_COLOR;
    };
    const resize = () => {
      const box = canvas.getBoundingClientRect();
      const ratio = window.devicePixelRatio || 1;
      width = Math.max(1, Math.round(box.width));
      height = Math.max(1, Math.round(box.height));
      canvas.width = Math.round(width * ratio);
      canvas.height = Math.round(height * ratio);
      ctx.setTransform(ratio, 0, 0, ratio, 0, 0);
      readColor();
    };
    const observer = typeof ResizeObserver === "function" ? new ResizeObserver(resize) : null;
    observer?.observe(canvas);
    resize();

    const tick = now => {
      const dt = Math.min(0.05, (now - last) / 1000);
      last = now;
      if (!reduceMotion) clock += dt;
      current = blendProfile(current, targetRef.current, dt);
      frame += 1;
      if (frame % 90 === 0) readColor();
      drawString(ctx, width, height, current, reduceMotion ? 0.4 : clock, color);
      raf = window.requestAnimationFrame(tick);
    };
    raf = window.requestAnimationFrame(tick);
    return () => {
      window.cancelAnimationFrame(raf);
      observer?.disconnect();
    };
  }, []);

  return <canvas ref={canvasRef} className="kira-mood-string" aria-hidden="true" />;
}
