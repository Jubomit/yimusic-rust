import { useState, useEffect } from "react";
import { EQUALIZER_PRESETS } from "../../data/mockData";
import { player, isPlayerAvailable } from "../../services/player";

// Equalizador (5 bandas: 60Hz, 250Hz, 1kHz, 4kHz, 14kHz); aplicado na cadeia Web Audio da janela oculta
export const useEqualizer = (initialPrefs) => {
  const [eqPreset, setEqPreset] = useState(initialPrefs.eqPreset);
  const [eqGains, setEqGains] = useState(initialPrefs.eqGains);

  useEffect(() => {
    if (isPlayerAvailable()) player.setEq(eqGains);
  }, [eqGains]);

  const applyEqualizerPreset = (presetKey) => {
    const preset = EQUALIZER_PRESETS[presetKey];
    if (preset) {
      setEqPreset(presetKey);
      setEqGains([...preset.gains]);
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

  return { eqPreset, eqGains, applyEqualizerPreset, setSpecificGain };
};
