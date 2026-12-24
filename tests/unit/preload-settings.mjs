import { readFileSync } from "node:fs";
import assert from "node:assert/strict";

for (const file of ["preload.js", "preload-android.js"]) {
  const src = readFileSync(new URL(`../../crates/yimusic-player/src/${file}`, import.meta.url), "utf8");
  const grab = (name) => {
    const start = src.indexOf(`function ${name}(`);
    assert.ok(start >= 0, `${name} não encontrada`);
    let depth = 0;
    for (let i = src.indexOf("{", start); i < src.length; i++) {
      if (src[i] === "{") depth++;
      else if (src[i] === "}" && --depth === 0) return src.slice(start, i + 1);
    }
    throw new Error(`${name} sem fim`);
  };
  const bands = src.match(/const FREQS = (\[[^\]]+\]);/)[1];
  const count = JSON.parse(bands).length;
  const fill = (head) => [...head, ...Array(count - head.length).fill(0)];
  const { finite, sanitizeSettings } = new Function(
    `const FREQS = ${bands};\n${grab("finite")}\n${grab("sanitizeSettings")}\nreturn { finite, sanitizeSettings };`,
  )();

  const prev = { eq: fill([1, 2, 3, 4, 5]), preamp: -3, volume: 0.6, rate: 1, normalize: true };
  assert.equal(finite(NaN, 0.6, 0, 1), 0.6);
  assert.equal(finite("abc", 2, -12, 12), 2);
  assert.equal(finite(Infinity, 1, 0.5, 2), 1);
  assert.equal(finite("0.4", 0, 0, 1), 0.4);
  assert.equal(finite(99, 0, -12, 12), 12);

  const out = sanitizeSettings(prev, { volume: NaN, preamp: "abc", rate: Infinity, eq: [NaN, "6", 30, null, -20], normalize: false });
  const { at = 0, ...kept } = out;
  assert.equal(at, 0);
  assert.deepEqual(kept, { eq: fill([1, 6, 12, 0, -12]), preamp: -3, volume: 0.6, rate: 1, normalize: false });
  assert.deepEqual(sanitizeSettings(prev, { eq: "x" }).eq, fill([1, 2, 3, 4, 5]));
}
console.log("preload-settings: ok");
