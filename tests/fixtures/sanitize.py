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
