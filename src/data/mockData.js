/**
 * ============================================================================
 * Constantes estáticas da interface (não são dados de músicas).
 *
 * - MOOD_CATEGORIES: chips de filtros temáticos da Home ("Treino", "Foco", etc.).
 * - EQUALIZER_PRESETS: presets do equalizador do motor Web Audio API.
 *
 * Faixas, playlists e letras vêm do YouTube Music (electron/ytmusic.cjs).
 * ============================================================================
 */

export const MOOD_CATEGORIES = [
  { id: "all", label: "Tudo", icon: "Sparkles" },
  { id: "workout", label: "Treino pesado", icon: "Dumbbell" },
  { id: "focus", label: "Foco e Estudo", icon: "Brain" },
  { id: "chill", label: "Relaxar", icon: "Coffee" },
  { id: "commute", label: "Na Estrada", icon: "Car" },
  { id: "party", label: "Festa & Energia", icon: "Zap" }
];

export const EQUALIZER_PRESETS = {
  flat: { name: "Plano (Padrão)", gains: [0, 0, 0, 0, 0] },
  bassBoost: { name: "Bass Boost Intenso", gains: [8, 6, 2, 0, -1] },
  electronic: { name: "Eletrônica / EDM", gains: [6, 4, -1, 3, 5] },
  vocal: { name: "Realce Vocal", gains: [-2, 1, 5, 4, 1] },
  rock: { name: "Rock & Guitarras", gains: [5, 3, -2, 4, 6] },
  acoustic: { name: "Acústico & Suave", gains: [3, 2, 1, 3, 3] }
};
