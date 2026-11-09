import { useEffect, useState } from "react";
import { ytm, isYtmAvailable } from "../services/ytm";

// Cor de destaque do hero extraída da capa (#43), no padrão de useCoverTheme:
// consulta o main (ytm.coverColor) e devolve o hex; enquanto carrega ou sem
// capa, "" = CSS usa o gradiente padrão. Capas locais (yimusic-media:) já
// têm as cores salvas e não passam pelo canal.
export const useHeroAccent = (cover) => {
  const [accent, setAccent] = useState("");

  useEffect(() => {
    if (!cover || cover.startsWith("yimusic-media:") || !isYtmAvailable()) return undefined;
    let cancelled = false;
    ytm
      .coverColor(cover)
      .then((res) => {
        if (!cancelled && res?.color) setAccent(res.color);
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [cover]);

  return accent;
};
