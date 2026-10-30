import { useEffect, useRef } from "react";

const FOCUSABLE =
  'a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])';

// Modais abertos, do mais antigo ao mais novo: só o do topo responde a Esc/Tab
const openModals = [];

// Acessibilidade de modal: Esc fecha, foco preso dentro, foco volta ao elemento anterior.
// Use: const ref = useModalA11y(open, onClose); <div ref={ref} role="dialog" aria-modal="true" aria-label="...">
// Foco inicial: o 1º elemento com data-autofocus, senão o 1º focável.
export function useModalA11y(open, onClose) {
  const ref = useRef(null);
  const closeRef = useRef(onClose);
  closeRef.current = onClose;

  useEffect(() => {
    if (!open) return undefined;
    const previous = document.activeElement;
    const node = ref.current;
    const self = {};
    openModals.push(self);
    if (node) {
      // data-autofocus escolhe o campo inicial (o autoFocus do React roda antes e seria desfeito aqui)
      const first = node.querySelector("[data-autofocus]") || node.querySelector(FOCUSABLE);
      if (first) first.focus();
      else {
        node.setAttribute("tabindex", "-1");
        node.focus();
      }
    }

    const onKeyDown = (e) => {
      if (openModals[openModals.length - 1] !== self) return;
      // App bloqueado (#root inerte): a tela de PIN vive fora do root e precisa de Tab/Esc livres
      if (document.getElementById("root")?.inert) return;
      if (e.key === "Escape") {
        e.stopPropagation();
        closeRef.current?.();
        return;
      }
      if (e.key !== "Tab" || !ref.current) return;
      const items = Array.from(ref.current.querySelectorAll(FOCUSABLE)).filter(
        (el) => el.offsetParent !== null
      );
      if (items.length === 0) {
        e.preventDefault();
        return;
      }
      const first = items[0];
      const last = items[items.length - 1];
      const active = document.activeElement;
      if (e.shiftKey && (active === first || !ref.current.contains(active))) {
        e.preventDefault();
        last.focus();
      } else if (!e.shiftKey && (active === last || !ref.current.contains(active))) {
        e.preventDefault();
        first.focus();
      }
    };
    document.addEventListener("keydown", onKeyDown, true);
    return () => {
      document.removeEventListener("keydown", onKeyDown, true);
      const at = openModals.indexOf(self);
      if (at !== -1) openModals.splice(at, 1);
      if (previous && typeof previous.focus === "function") previous.focus();
    };
  }, [open]);

  return ref;
}
