// PLAYER-A12: testa `finite` e `sanitizeSettings` do preload do player sem
// WebView2. As duas funções são puras; o teste as extrai do arquivo-fonte.
//   node tests/unit/preload-settings.mjs
import { readFileSync } from "node:fs";
import assert from "node:assert/strict";

const src = readFileSync(new URL("../../crates/yimusic-player/src/preload.js", import.meta.url), "utf8");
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
const { finite, sanitizeSettings } = new Function(
  `${grab("finite")}\n${grab("sanitizeSettings")}\nreturn { finite, sanitizeSettings };`,
)();

const prev = { eq: [1, 2, 3, 4, 5], preamp: -3, volume: 0.6, rate: 1, normalize: true };
assert.equal(finite(NaN, 0.6, 0, 1), 0.6);
assert.equal(finite("abc", 2, -12, 12), 2);
assert.equal(finite(Infinity, 1, 0.5, 2), 1);
assert.equal(finite("0.4", 0, 0, 1), 0.4);
assert.equal(finite(99, 0, -12, 12), 12);

const out = sanitizeSettings(prev, { volume: NaN, preamp: "abc", rate: Infinity, eq: [NaN, "6", 30, null, -20], normalize: false });
assert.deepEqual(out, { eq: [1, 6, 12, 0, -12], preamp: -3, volume: 0.6, rate: 1, normalize: false });
assert.deepEqual(sanitizeSettings(prev, { eq: "x" }).eq, [1, 2, 3, 4, 5]);
console.log("preload-settings: ok");
