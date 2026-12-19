import test from "node:test";
import assert from "node:assert/strict";
import { blendProfile, emotionKeyOf, profileForEmotion, stringStrandY, targetProfile } from "./mood-wave.js";

test("every emotion gets its own vibration: fear is sharp and shaky, joy is round, sadness hangs", () => {
  const fear = profileForEmotion("fearful");
  const joy = profileForEmotion("happy");
  const sad = profileForEmotion("sad");
  assert.ok(fear.sharp > 0.9 && joy.sharp === 0);
  assert.ok(fear.tremor > joy.tremor && joy.tremor > 0);
  assert.ok(fear.strands > joy.strands);
  assert.ok(sad.sag > 0 && sad.amp < joy.amp && sad.speed < joy.speed);
});

test("every English keyword fallback resolves to its canonical emotion", () => {
  const cases = [
    ["nervous", "fearful"],
    ["sorrowful", "sad"],
    ["furious", "angry"],
    ["delighted", "happy"],
    ["affectionate feeling", "affectionate"],
    ["shy-ish", "shy"],
    ["sleepy", "bored"],
    ["shocking", "surprised"],
    ["وحشت", "fearful"],
    ["غمگین", "sad"],
    ["عصبانیت", "angry"],
    ["خوشحال", "happy"],
    ["محبت", "affectionate"],
    ["خجالت", "shy"],
    ["خسته", "bored"],
    ["تعجب", "surprised"],
  ];
  for (const [input, expected] of cases) {
    assert.deepEqual(profileForEmotion(input), profileForEmotion(expected), input);
  }
});

test("unknown ids fall back to keywords, then to calm", () => {
  assert.deepEqual(profileForEmotion("scared of spiders"), profileForEmotion("fearful"));
  assert.deepEqual(profileForEmotion("ترس"), profileForEmotion("fearful"));
  assert.deepEqual(profileForEmotion("zzz-unknown"), profileForEmotion("neutral"));
  assert.deepEqual(profileForEmotion(""), profileForEmotion("neutral"));
  assert.deepEqual(profileForEmotion(undefined), profileForEmotion("neutral"));
});

test("a blended emotion averages its parts", () => {
  const a = profileForEmotion("shy");
  const b = profileForEmotion("affectionate");
  const mix = profileForEmotion("shy+affectionate");
  assert.ok(Math.abs(mix.amp - (a.amp + b.amp) / 2) < 1e-12);
  assert.ok(Math.abs(mix.tremor - (a.tremor + b.tremor) / 2) < 1e-12);
});

test("intensity makes the string taller and faster, and stays in range", () => {
  const weak = targetProfile("angry", 0);
  const strong = targetProfile("angry", 1);
  assert.ok(strong.amp > weak.amp && strong.speed > weak.speed);
  assert.ok(strong.amp <= 1);
  assert.deepEqual(targetProfile("angry", Number.NaN), targetProfile("angry", 0.5));
});

test("both ends of the string stay pinned for every emotion", () => {
  for (const id of ["neutral", "happy", "fearful", "sad", "angry", "surprised", "shy", "affectionate"]) {
    const params = targetProfile(id, 1);
    for (const time of [0, 0.37, 1.9, 12]) {
      for (let k = 0; k < 7; k += 1) {
        assert.ok(Math.abs(stringStrandY(params, 0, time, k)) < 1e-4, id + " left end");
        assert.ok(Math.abs(stringStrandY(params, 1, time, k)) < 1e-4, id + " right end");
      }
    }
  }
});

test("the string always stays inside -1..1", () => {
  const params = { ...profileForEmotion("surprised"), amp: 1, tremor: 0.5, pulse: 1 };
  for (let i = 0; i <= 100; i += 1) {
    const y = stringStrandY(params, i / 100, i * 0.1, 2);
    assert.ok(y >= -1 && y <= 1);
  }
});

test("a sad string hangs below the middle, a happy one does not", () => {
  const sad = profileForEmotion("sad");
  const mid = Array.from({ length: 200 }, (_, i) => stringStrandY(sad, 0.5, i * 0.05, 0));
  assert.ok(mid.reduce((sum, v) => sum + v, 0) / mid.length < -0.2);
  const joy = profileForEmotion("happy");
  const joyMid = Array.from({ length: 400 }, (_, i) => stringStrandY(joy, 0.5, i * 0.05, 0));
  assert.ok(Math.abs(joyMid.reduce((sum, v) => sum + v, 0) / joyMid.length) < 0.1);
});

test("sharp strings are more triangular than round ones", () => {
  const round = { ...profileForEmotion("happy"), n: 1, amp: 1, tremor: 0, sharp: 0, pulse: 0 };
  const sharp = { ...round, sharp: 1 };
  // At a quarter of the string a triangle is already at 0.5 of its peak on a sine's 0.707.
  const at = params => Math.abs(stringStrandY({ ...params, speed: 0 }, 0.25, 0, 0));
  const env = Math.pow(Math.sin(Math.PI * 0.25), 0.6);
  assert.ok(Math.abs(at(round) - Math.sin(Math.PI * 0.25) * env) < 1e-9);
  assert.ok(Math.abs(at(sharp) - 0.5 * env) < 1e-9);
});

test("a change of emotion morphs smoothly and never overshoots", () => {
  const from = targetProfile("sad", 0.5);
  const to = targetProfile("fearful", 0.5);
  let current = from;
  let previous = from.sharp;
  for (let i = 0; i < 200; i += 1) {
    current = blendProfile(current, to, 1 / 60);
    assert.ok(current.sharp >= previous - 1e-12 && current.sharp <= to.sharp + 1e-12);
    previous = current.sharp;
  }
  assert.ok(Math.abs(current.sharp - to.sharp) < 0.05);
  assert.deepEqual(blendProfile(from, to, 0), from);
});

test("emotionKeyOf reads the canonical mood payload and the older envelopes", () => {
  assert.equal(emotionKeyOf({ label: "Happy", intensity: 0.4 }), "happy");
  assert.equal(emotionKeyOf({ label: { en: "sad", fa: "غمگین" } }), "sad");
  assert.equal(emotionKeyOf({ state: { active_emotion: "fearful" } }), "fearful");
  assert.equal(emotionKeyOf(null), "");
  assert.equal(emotionKeyOf([]), "");
  assert.equal(emotionKeyOf({ label: 42 }), "");
});
