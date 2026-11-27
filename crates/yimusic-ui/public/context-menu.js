// Bloqueia o menu de contexto padrão do WebView2 (Voltar/Atualizar/Imprimir...) fora de campos de
// texto. Os menus próprios do app chamam preventDefault no oncontextmenu deles e seguem funcionando.
document.addEventListener("contextmenu", function (e) {
  var t = e.target;
  if (t && t.closest && t.closest("input, textarea, [contenteditable]:not([contenteditable='false'])")) return;
  e.preventDefault();
});
