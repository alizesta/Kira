import { useEffect, useRef } from "react";

const INTENSE = new Set(["angry", "frustrated", "annoyed", "excited", "jealous", "laughing", "surprised", "tsundere", "disgusted", "arrogant"]);
const ANXIOUS = new Set(["fearful", "shy", "embarrassed", "confused", "guilty", "lonely", "protective", "thinking"]);
const SLOW = new Set(["sad", "bored", "disappointed", "nostalgic", "calm", "content", "relieved", "neutral", "grateful"]);

function waveShape(emotion: string, intensity: number): [number, number, number] {
  const strength = Math.max(0, Math.min(1, intensity / 100));
  const emo = (emotion || "neutral").toLowerCase();
  if (INTENSE.has(emo)) return [0.55 + 0.45 * strength, 3.0 + 2.0 * strength, 0.22 + 0.2 * strength];
  if (ANXIOUS.has(emo)) return [0.18 + 0.2 * strength, 7.0 + 5.0 * strength, 0.2 + 0.15 * strength];
  if (SLOW.has(emo)) return [0.2 + 0.2 * strength, 1.4 + 0.6 * strength, 0.05 + 0.04 * strength];
  return [0.35 + 0.25 * strength, 2.2 + 1.2 * strength, 0.1 + 0.08 * strength];
}

interface Props {
  emotion: string;
  intensity: number;
  accentColor: string;
}

export function MoodSparkline({ emotion, intensity, accentColor }: Props) {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const shapeRef = useRef<[number, number, number]>(waveShape(emotion, intensity));

  useEffect(() => {
    shapeRef.current = waveShape(emotion, intensity);
  }, [emotion, intensity]);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;

    let animId = 0;
    let amp = shapeRef.current[0];
    let freq = shapeRef.current[1];
    let phase = 0;

    const draw = () => {
      const dpr = window.devicePixelRatio || 1;
      const rect = canvas.getBoundingClientRect();
      const width = Math.max(120, Math.round(rect.width));
      const height = Math.max(36, Math.round(rect.height));

      if (canvas.width !== width * dpr || canvas.height !== height * dpr) {
        canvas.width = width * dpr;
        canvas.height = height * dpr;
      }

      ctx.save();
      ctx.scale(dpr, dpr);
      ctx.clearRect(0, 0, width, height);

      const [tAmp, tFreq, speed] = shapeRef.current;
      amp += (tAmp - amp) * 0.08;
      freq += (tFreq - freq) * 0.08;
      phase += speed * 0.65;

      const inset = 8;
      const w = width - 2 * inset;
      const effectiveAmp = Math.max(amp, 0.55);

      const buildPath = () => {
        ctx.beginPath();
        for (let x = 0; x <= w; x += 2) {
          const t = x / Math.max(1, w);
          const env = Math.pow(Math.sin(Math.PI * t), 0.5);
          let y = height / 2 + Math.sin(t * freq * 2 * Math.PI + phase) * effectiveAmp * (height / 2 - 8) * env;
          y += Math.sin(t * freq * 3.1 * Math.PI - phase * 1.3) * effectiveAmp * 3 * env;
          if (x === 0) ctx.moveTo(x + inset, y);
          else ctx.lineTo(x + inset, y);
        }
      };

      const passes: [number, number][] = [
        [10, 0.14],
        [6, 0.28],
        [3.6, 0.55],
      ];
      for (const [lw, alpha] of passes) {
        buildPath();
        ctx.strokeStyle = accentColor;
        ctx.globalAlpha = alpha;
        ctx.lineWidth = lw;
        ctx.lineCap = "round";
        ctx.lineJoin = "round";
        ctx.stroke();
      }

      buildPath();
      ctx.globalAlpha = 1;
      ctx.strokeStyle = "#ffffff";
      ctx.lineWidth = 1.8;
      ctx.shadowColor = accentColor;
      ctx.shadowBlur = 12;
      ctx.stroke();

      ctx.restore();
      animId = requestAnimationFrame(draw);
    };

    animId = requestAnimationFrame(draw);
    return () => cancelAnimationFrame(animId);
  }, [accentColor]);

  return <canvas ref={canvasRef} className="h-10 w-full block" />;
}
