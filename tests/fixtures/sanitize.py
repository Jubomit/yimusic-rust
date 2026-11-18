"""Gera fixtures pequenas e sem rastreamento a partir de respostas cruas do Innertube.
Uso: python -I tests/fixtures/sanitize.py <entrada.json> <saida.json> [max_itens]
Só use respostas PÚBLICAS (busca, álbum, artista, "A seguir", playlist pública): nada da biblioteca/conta.
Remove campos de rastreamento/contexto e corta listas longas (mantém o último item se for continuação).
Depois rode anonymize.py na pasta: troca nomes, títulos, IDs e miniaturas por valores fictícios.
"""
import json
import sys

DROP = {
    "trackingParams", "clickTrackingParams", "loggingContext", "responseContext", "frameworkUpdates",
    "accessibility", "accessibilityData", "serializedShareEntity", "loggingDirectives", "maxAgeStoreSeconds",
    "background", "microformat", "playerOverlays", "videoReporting", "serializedContextData",
}


def clean(o, max_items):
    if isinstance(o, dict):
        return {k: clean(v, max_items) for k, v in o.items() if k not in DROP}
    if isinstance(o, list):
        if len(o) > max_items:
            last = o[-1]
            keep = o[:max_items]
            if isinstance(last, dict) and "continuationItemRenderer" in last:
                keep.append(last)
            o = keep
        return [clean(v, max_items) for v in o]
    return o


src, dst = sys.argv[1], sys.argv[2]
n = int(sys.argv[3]) if len(sys.argv) > 3 else 8
data = json.load(open(src, encoding="utf-8"))
out = clean(data, n)
text = json.dumps(out, ensure_ascii=False, separators=(",", ":"))
for marker in ("SAPISID", "__Secure-", "LOGIN_INFO", "SIDCC"):
    assert marker not in text, f"fixture com {marker}"
open(dst, "w", encoding="utf-8").write(text)
print(f"{dst}: {len(text)} bytes")
