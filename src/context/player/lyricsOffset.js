import { useSyncExternalStore } from "react";
import { LYRICS_OFFSETS_KEY, readJson, writeJson, removeKeys } from "./storage";

// Ajuste manual da sincronia da letra, por faixa (segundos; positivo = letra adiantada).
// Guarda as últimas MAX faixas ajustadas. Letras e Tocando agora leem o mesmo valor.
const MAX = 300;
const LIMIT = 10;
const STEP = 0.25;

const load = () => {
  const raw = readJson(LYRICS_OFFSETS_KEY);
  const map = new Map();
  if (raw && typeof raw === "object" && !Array.isArray(raw)) {
    for (const [id, v] of Object.entries(raw)) {
      if (/^[\w-]{11}$/.test(id) && Number.isFinite(v) && Math.abs(v) <= LIMIT && v !== 0) map.set(id, v);
    }
  }
  // O teto vale também na leitura (arquivo editado com mais entradas): ficam as mais recentes
  while (map.size > MAX) map.delete(map.keys().next().value);
  return map;
};

let offsets = null;
const subs = new Set();
const get = () => (offsets ??= load());

const set = (id, value) => {
  if (!/^[\w-]{11}$/.test(id)) return;
  const map = get();
  const v = Math.round(Math.max(-LIMIT, Math.min(LIMIT, value)) * 100) / 100;
  map.delete(id); // reinsere no fim: as mais antigas saem primeiro
  if (v !== 0) map.set(id, v);
  while (map.size > MAX) map.delete(map.keys().next().value);
  writeJson(LYRICS_OFFSETS_KEY, Object.fromEntries(map));
  subs.forEach((fn) => fn());
};

const subscribe = (fn) => {
  subs.add(fn);
  return () => subs.delete(fn);
};

export const resetLyricsOffsets = () => {
  offsets = new Map();
  removeKeys(LYRICS_OFFSETS_KEY);
  subs.forEach((fn) => fn());
};

export const LYRICS_OFFSET_STEP = STEP;

// [offset, ajustar(delta), zerar]
export const useLyricsOffset = (id) => {
  const offset = useSyncExternalStore(subscribe, () => (id ? get().get(id) || 0 : 0));
  return [offset, (delta) => set(id, offset + delta), () => set(id, 0)];
};
