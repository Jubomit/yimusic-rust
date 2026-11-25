// Cópia local do tema (só conveniência visual): o state.json no Rust é a fonte de verdade e a UI
// atualiza esta cópia a cada troca. Sem ela o app abriria um quadro no tema do sistema.
(function () {
  var valid = ["dark", "light", "auto", "oled", "sunset"];
  var theme = "auto";
  try {
    var saved = localStorage.getItem("yimusic_theme");
    if (valid.indexOf(saved) >= 0) theme = saved;
  } catch (e) {
  }
  document.documentElement.dataset.theme = theme;
})();
