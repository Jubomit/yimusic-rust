// Cor de destaque a partir da capa da faixa (tema dinâmico).
// `dominantColors` é pura (testável); `coverColors` baixa a capa e decodifica com nativeImage no main,
// assim o renderer não precisa de canvas (CORS/CSP) nem recebe bytes da imagem.

const { isCoverUrl } = require("./security-utils.cjs");

const HUE_BUCKETS = 24; // 15° cada
const MAX_BYTES = 2 * 1024 * 1024;
const CACHE_MAX = 200;
const MAX_SIDE = 4096;
const MAX_PIXELS = 16 * 1024 * 1024;

// Largura/altura lidas do cabeçalho (PNG, JPEG, GIF e WebP), sem decodificar; null se não reconhecer o formato
function imageSize(buf) {
  if (buf.length > 10 && buf.toString("latin1", 0, 4) === "GIF8") {
    return { width: buf.readUInt16LE(6), height: buf.readUInt16LE(8) };
  }
  if (buf.length > 30 && buf.toString("latin1", 0, 4) === "RIFF" && buf.toString("latin1", 8, 12) === "WEBP") {
    const kind = buf.toString("latin1", 12, 16);
    if (kind === "VP8X") return { width: 1 + buf.readUIntLE(24, 3), height: 1 + buf.readUIntLE(27, 3) };
    if (kind === "VP8 " && buf[23] === 0x9d && buf[24] === 0x01 && buf[25] === 0x2a) {
      return { width: buf.readUInt16LE(26) & 0x3fff, height: buf.readUInt16LE(28) & 0x3fff };
    }
    if (kind === "VP8L" && buf[20] === 0x2f) {
      const bits = buf.readUInt32LE(21);
      return { width: 1 + (bits & 0x3fff), height: 1 + ((bits >>> 14) & 0x3fff) };
    }
    return null;
  }
  if (buf.length > 24 && buf.readUInt32BE(0) === 0x89504e47) {
    return { width: buf.readUInt32BE(16), height: buf.readUInt32BE(20) };
  }
  if (buf.length > 4 && buf[0] === 0xff && buf[1] === 0xd8) {
    let i = 2;
    while (i + 9 < buf.length) {
      if (buf[i] !== 0xff) {
        i += 1;
        continue;
      }
      const marker = buf[i + 1];
      if (marker === 0xff) {
        i += 1;
        continue;
      }
      // SOF0..SOF15 (menos DHT/JPG/DAC): [marker][len:2][precisão:1][altura:2][largura:2]
      if (marker >= 0xc0 && marker <= 0xcf && marker !== 0xc4 && marker !== 0xc8 && marker !== 0xcc) {
        return { width: buf.readUInt16BE(i + 7), height: buf.readUInt16BE(i + 5) };
      }
      if (marker === 0xd8 || marker === 0x01 || (marker >= 0xd0 && marker <= 0xd7)) {
        i += 2;
        continue;
      }
      i += 2 + buf.readUInt16BE(i + 2);
    }
  }
  return null;
}
const NEUTRAL = Object.freeze({ color: "#a0a0a0", secondaryColor: "#707070" });

function rgbToHsl(r, g, b) {
  r /= 255;
  g /= 255;
  b /= 255;
  const max = Math.max(r, g, b);
  const min = Math.min(r, g, b);
  const l = (max + min) / 2;
  const d = max - min;
  if (d === 0) return [0, 0, l];
  const s = d / (1 - Math.abs(2 * l - 1));
  let h;
  if (max === r) h = ((g - b) / d) % 6;
  else if (max === g) h = (b - r) / d + 2;
  else h = (r - g) / d + 4;
  return [(h * 60 + 360) % 360, s, l];
}

function hslToHex(h, s, l) {
  const c = (1 - Math.abs(2 * l - 1)) * s;
  const x = c * (1 - Math.abs(((h / 60) % 2) - 1));
  const m = l - c / 2;
  const [r, g, b] =
    h < 60 ? [c, x, 0] : h < 120 ? [x, c, 0] : h < 180 ? [0, c, x] : h < 240 ? [0, x, c] : h < 300 ? [x, 0, c] : [c, 0, x];
  const hex = (v) => Math.round((v + m) * 255).toString(16).padStart(2, "0");
  return `#${hex(r)}${hex(g)}${hex(b)}`;
}

const hueDistance = (a, b) => {
  const d = Math.abs(a - b) % 360;
  return d > 180 ? 360 - d : d;
};

// bitmap: Buffer/Uint8Array de pixels 4 bytes. Ordem de canais: BGRA (nativeImage.toBitmap no Windows) ou RGBA.
function dominantColors(bitmap, { bgra = true } = {}) {
  if (!bitmap || bitmap.length < 4) return { ...NEUTRAL };
  const buckets = Array.from({ length: HUE_BUCKETS }, () => ({ w: 0, x: 0, y: 0, s: 0 }));
  let total = 0;
  for (let i = 0; i + 3 < bitmap.length; i += 4) {
    if (bitmap[i + 3] < 128) continue;
    const r = bgra ? bitmap[i + 2] : bitmap[i];
    const b = bgra ? bitmap[i] : bitmap[i + 2];
    const [h, s, l] = rgbToHsl(r, bitmap[i + 1], b);
    if (s < 0.2 || l < 0.12 || l > 0.92) continue; // cinza, quase preto ou quase branco não definem a cor
    const w = s * (1 - Math.abs(2 * l - 1));
    const bk = buckets[Math.floor(h / (360 / HUE_BUCKETS)) % HUE_BUCKETS];
    const rad = (h * Math.PI) / 180;
    bk.w += w;
    bk.x += Math.cos(rad) * w;
    bk.y += Math.sin(rad) * w;
    bk.s += s * w;
    total += w;
  }
  if (total < 0.5) return { ...NEUTRAL }; // capa praticamente P&B

  const hueOf = (bk) => ((Math.atan2(bk.y, bk.x) * 180) / Math.PI + 360) % 360;
  const ranked = buckets.filter((bk) => bk.w > 0).sort((a, b) => b.w - a.w);
  const first = ranked[0];
  const h1 = hueOf(first);
  const s1 = Math.min(0.9, Math.max(0.55, first.s / first.w));
  const second = ranked.find((bk) => bk !== first && hueDistance(hueOf(bk), h1) >= 45 && bk.w >= first.w * 0.25);
  const h2 = second ? hueOf(second) : (h1 + 35) % 360;
  const s2 = second ? Math.min(0.85, Math.max(0.5, second.s / second.w)) : s1 * 0.9;
  return { color: hslToHex(h1, s1, 0.55), secondaryColor: hslToHex(h2, s2, 0.45) };
}

const cache = new Map(); // url → cores
const inflight = new Map();

async function fetchAndExtract(url) {
  const { net, nativeImage } = require("electron");
  const res = await net.fetch(url, { signal: AbortSignal.timeout(5000), redirect: "error" });
  if (!res.ok) throw new Error(`Capa HTTP ${res.status}`);
  const len = Number(res.headers.get("content-length") || 0);
  if (len > MAX_BYTES) throw new Error("Capa grande demais.");
  // Sem content-length o corpo podia ser ilimitado (só o timeout de 5 s segurava): lê com teto de bytes
  const reader = res.body.getReader();
  const chunks = [];
  let total = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    total += value.byteLength;
    if (total > MAX_BYTES) {
      reader.cancel().catch(() => {});
      throw new Error("Capa grande demais.");
    }
    chunks.push(value);
  }
  const buf = Buffer.concat(chunks);
  // Imagem pequena em bytes pode ter bilhões de pixels (bomba de descompressão): confere antes de decodificar
  const size = imageSize(buf);
  if (!size) throw new Error("Formato de capa não reconhecido.");
  if (size.width > MAX_SIDE || size.height > MAX_SIDE || size.width * size.height > MAX_PIXELS) {
    throw new Error("Capa com dimensões grandes demais.");
  }
  const img = nativeImage.createFromBuffer(buf);
  if (img.isEmpty()) throw new Error("Imagem da capa inválida.");
  const small = img.resize({ width: 32, height: 32, quality: "good" });
  // toBitmap é BGRA em little-endian (Windows/Linux x64); macOS usa a mesma ordem no Electron
  return dominantColors(small.toBitmap(), { bgra: true });
}

async function coverColors(url) {
  if (!isCoverUrl(url)) throw new Error("Capa inválida.");
  const hit = cache.get(url);
  if (hit) return hit;
  if (inflight.has(url)) return inflight.get(url);
  const p = fetchAndExtract(url)
    .then((colors) => {
      if (cache.size >= CACHE_MAX) cache.delete(cache.keys().next().value);
      cache.set(url, colors);
      return colors;
    })
    .finally(() => inflight.delete(url));
  inflight.set(url, p);
  return p;
}

module.exports = { coverColors, dominantColors, imageSize };
