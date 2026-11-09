// Poda do cache de respostas do useYtm: remove entradas expiradas e, se passar do teto,
// expulsa as mais antigas primeiro (LRU). Pura, para poder testar sem React.

export const pruneLruCache = (cache, now, ttlMs, maxEntries) => {
  for (const [key, entry] of cache) {
    if (!entry || typeof entry.at !== "number" || now - entry.at >= ttlMs) cache.delete(key);
  }
  while (cache.size > maxEntries) {
    let oldestKey = null;
    let oldestAt = Infinity;
    for (const [key, entry] of cache) {
      if (entry.at < oldestAt) {
        oldestAt = entry.at;
        oldestKey = key;
      }
    }
    if (oldestKey === null) break;
    cache.delete(oldestKey);
  }
  return cache;
};
