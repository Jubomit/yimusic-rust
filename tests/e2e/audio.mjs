// Deixa os E2E em silêncio pelo próprio app: `YIMUSIC_TEST_MUTE` (só em build
// debug) muta o WebView2 do player via `ICoreWebView2_8::SetIsMuted`, que vale
// só para aquele processo. NÃO mexa no mixer do Windows (ISimpleAudioVolume):
// o Windows persiste volume/mute por executável, e o msedgewebview2.exe é o
// mesmo do app instalado, que ficava mudo depois de rodar a suíte.
//
// Ligado por padrão. `YIMUSIC_E2E_MUTE=0` desliga.
//
// NÃO use em m4-play, m4-eq e m6-downloads: eles medem espectro/energia do Web
// Audio e uma sessão muda zera a medição.
export function silence(_dataDir) {
  if (process.env.YIMUSIC_E2E_MUTE === "0") return () => {};
  // Os specs montam o env do app a partir de `process.env`.
  process.env.YIMUSIC_TEST_MUTE = "1";
  return () => {
    delete process.env.YIMUSIC_TEST_MUTE;
  };
}
