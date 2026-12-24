document.addEventListener("contextmenu", function (e) {
  var t = e.target;
  if (t && t.closest && t.closest("input, textarea, [contenteditable]:not([contenteditable='false'])")) return;
  e.preventDefault();
});
