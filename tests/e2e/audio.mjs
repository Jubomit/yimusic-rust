export function silence(_dataDir) {
  if (process.env.YIMUSIC_E2E_MUTE === "0") return () => {};
  process.env.YIMUSIC_TEST_MUTE = "1";
  return () => {
    delete process.env.YIMUSIC_TEST_MUTE;
  };
}
