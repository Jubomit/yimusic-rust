import { useState, useEffect } from "react";
import { EQUALIZER_PRESETS } from "../../data/mockData";
import { player, isPlayerAvailable } from "../../services/player";

// Equalizador (5 bandas: 60Hz, 250Hz, 1kHz, 4kHz, 14kHz + Pré-amp ±12dB) e presets customizados do usuário
export const useEqualizer = (initialPrefs) => {
  const [eqPreset, setEqPreset] = useState(initialPrefs.eqPreset);
  const [eqGains, setEqGains] = useState(initialPrefs.eqGains);
  const [eqPreamp, setEqPreamp] = useState(initialPrefs.eqPreamp ?? 0);
  const [customEqPresets, setCustomEqPresets] = useState(initialPrefs.customEqPresets ?? []);

  useEffect(() => {
    if (isPlayerAvailable()) player.setEq(eqGains);
  }, [eqGains]);

  useEffect(() => {
    if (isPlayerAvailable()) player.setPreamp(eqPreamp);
  }, [eqPreamp]);

  const applyEqualizerPreset = (presetKey) => {
    if (typeof presetKey === "string" && presetKey.startsWith("user:")) {
      const id = presetKey.slice(5);
      const custom = customEqPresets.find((p) => p.id === id);
      if (custom) {
        setEqPreset(presetKey);
        setEqGains([...custom.gains]);
        setEqPreamp(custom.preamp ?? 0);
      }
      return;
    }
    const preset = EQUALIZER_PRESETS[presetKey];
    if (preset) {
      setEqPreset(presetKey);
      setEqGains([...preset.gains]);
      // Preset embutido não carrega pré-amp próprio: zera o que sobrou de outro preset ou ajuste manual
      setEqPreamp(preset.preamp ?? 0);
    }
  };

  const setSpecificGain = (bandIndex, gainVal) => {
    setEqPreset("custom");
    setEqGains((prev) => {
      const next = [...prev];
      next[bandIndex] = gainVal;
      return next;
    });
  };

  const setPreampGain = (db) => {
    const val = Math.max(-12, Math.min(12, Number(db) || 0));
    setEqPreamp(val);
  };

  const saveCustomPreset = (rawName) => {
    const name = String(rawName || "").trim().slice(0, 32);
    if (!name) return null;
    const existing = customEqPresets.find((p) => p.name.toLowerCase() === name.toLowerCase());
    const id = existing ? existing.id : `${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 6)}`;
    const entry = { id, name, gains: [...eqGains], preamp: eqPreamp };
    setCustomEqPresets((prev) => {
      const filtered = prev.filter((p) => p.id !== id);
      return [...filtered, entry].slice(-20);
    });
    setEqPreset(`user:${id}`);
    return entry;
  };

  const deleteCustomPreset = (id) => {
    setCustomEqPresets((prev) => prev.filter((p) => p.id !== id));
    setEqPreset((prev) => (prev === `user:${id}` ? "custom" : prev));
  };

  return {
    eqPreset,
    eqGains,
    eqPreamp,
    customEqPresets,
    applyEqualizerPreset,
    setSpecificGain,
    setPreampGain,
    saveCustomPreset,
    deleteCustomPreset
  };
};
