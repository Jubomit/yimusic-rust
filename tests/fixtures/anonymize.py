"""Troca nomes, títulos, IDs, miniaturas e descrições das fixtures por valores fictícios (mesma estrutura).
Uso: python -I tests/fixtures/anonymize.py [pasta]   (padrão: a pasta deste script)
Rode depois de sanitize.py, uma vez por conjunto de respostas novas. Determinístico: mesma entrada, mesma saída.
"""
import base64
import hashlib
import json
import re
import sys
from pathlib import Path

HOST = "https://img.example.invalid/"
REAL_HOSTS = re.compile(r"ytimg\.com|googleusercontent\.com|ggpht\.com|wikipedia\.org|creativecommons\.org")
SYNTHETIC = re.compile(r"^(Artista|Álbum|Faixa|Playlist|Título|Consulta) \d+$")
UI_WORDS = {"song", "video", "songs", "videos", "album", "albums", "artist", "artists", "playlist", "playlists",
            "single", "ep", "play", "shuffle", "radio", "home", "explore", "library", "start radio"}
OPAQUE_KEYS = {"params", "playerParams", "multiSelectParams", "feedbackToken", "queueContextParams", "continuation",
               "commandEntityKey", "uniqueId", "setVideoId", "playlistSetVideoId", "token"}
ID_KEYS = {"videoId", "removedVideoId", "browseId", "playlistId", "channelId"}
COUNT = re.compile(
    r"\d[\d.,]*[\s ]*(?:mil|mi|bi|[KMB])?(?=[\s ]+(?:de[\s ]+)?"
    r"(?:visualizações|inscritos|ouvintes|vezes|views|subscribers|plays|listeners))"
)
PREFIXES = ["MPREb_", "MPLAu_", "MPLA", "MPLYt_", "OLAK5uy_", "RDCLAK5uy_", "RDTMAK5uy_", "RDEM", "RDAO", "PL"]


def h(seed, n):
    raw = hashlib.sha256(seed.encode()).digest() * 4
    return base64.urlsafe_b64encode(raw).decode().rstrip("=")[:n]


def is_video_id(s):
    return len(s) == 11 and re.fullmatch(r"[A-Za-z0-9_-]{11}", s) is not None


def map_id(s):
    if s.startswith("VL") and len(s) > 2:
        inner = map_id(s[2:])
        return "VL" + inner if inner else None
    if s.startswith("RDAMVM"):
        inner = map_id(s[6:])
        return "RDAMVM" + inner if inner else None
    if len(s) == 24 and s.startswith("UC"):
        return "UC" + h(s, 22)
    for p in PREFIXES:
        if s.startswith(p) and len(s) > len(p) + 4:
            return p + h(s, len(s) - len(p))
    if is_video_id(s):
        return h(s, 11)
    return None


def walk(o, fn, key=None):
    if isinstance(o, dict):
        for k, v in o.items():
            o[k] = walk(v, fn, k)
    elif isinstance(o, list):
        for i, v in enumerate(o):
            o[i] = walk(v, fn, key)
    else:
        return fn(o, key)
    return o


def visit(o, cb):
    if isinstance(o, dict):
        cb(o)
        for v in o.values():
            visit(v, cb)
    elif isinstance(o, list):
        for v in o:
            visit(v, cb)


def classify(run):
    ep = run.get("navigationEndpoint") or {}
    if "watchEndpoint" in ep:
        return "Faixa"
    be = ep.get("browseEndpoint") or {}
    pt = (be.get("browseEndpointContextSupportedConfigs", {}).get("browseEndpointContextMusicConfig", {})
          .get("pageType", ""))
    if pt in ("MUSIC_PAGE_TYPE_ARTIST", "MUSIC_PAGE_TYPE_USER_CHANNEL"):
        return "Artista"
    if pt in ("MUSIC_PAGE_TYPE_ALBUM", "MUSIC_PAGE_TYPE_AUDIOBOOK"):
        return "Álbum"
    if pt == "MUSIC_PAGE_TYPE_PLAYLIST":
        return "Playlist"
    return None


def main():
    folder = Path(sys.argv[1]) if len(sys.argv) > 1 else Path(__file__).parent
    files = sorted(folder.glob("*.json"))
    docs = {f: json.loads(f.read_text(encoding="utf-8")) for f in files}
    if any(HOST in f.read_text(encoding="utf-8") for f in files):
        sys.exit("já anonimizado: use respostas novas (sanitize.py) antes de rodar de novo")

    names = {}
    descriptions = set()

    def collect(d):
        if "text" in d and isinstance(d["text"], str) and "navigationEndpoint" in d:
            cat = classify(d)
            t = d["text"].strip()
            if cat and len(t) > 1 and t.lower() not in UI_WORDS and not SYNTHETIC.match(t):
                names.setdefault(t, cat)
        for hk in ("musicDetailHeaderRenderer", "musicImmersiveHeaderRenderer", "musicVisualHeaderRenderer",
                   "musicResponsiveHeaderRenderer", "musicEditablePlaylistDetailHeaderRenderer"):
            if hk in d:
                for r in d[hk].get("title", {}).get("runs", []):
                    t = r.get("text", "").strip()
                    if len(t) > 1 and t.lower() not in UI_WORDS:
                        names.setdefault(t, "Título")
        for rk in ("playlistPanelVideoRenderer", "musicTwoRowItemRenderer", "musicMultiRowListItemRenderer"):
            if rk in d:
                for r in d[rk].get("title", {}).get("runs", []):
                    t = r.get("text", "").strip()
                    if len(t) > 1 and t.lower() not in UI_WORDS and not SYNTHETIC.match(t):
                        names.setdefault(t, "Faixa")
        for qk in ("correctedQuery", "originalQuery", "straplineTextOne"):
            if qk in d and isinstance(d[qk], dict):
                for r in d[qk].get("runs", []):
                    t = r.get("text", "").strip()
                    if len(t) > 1 and t.lower() not in UI_WORDS and not SYNTHETIC.match(t):
                        names.setdefault(t, "Consulta" if qk != "straplineTextOne" else "Artista")
        if "description" in d and isinstance(d["description"], dict):
            for r in d["description"].get("runs", []):
                if r.get("text", "").strip():
                    descriptions.add(r["text"])
        if "flexColumns" in d and d["flexColumns"]:
            first = d["flexColumns"][0].get("musicResponsiveListItemFlexColumnRenderer", {}).get("text", {})
            for r in first.get("runs", []):
                t = r.get("text", "").strip()
                if len(t) > 1 and t.lower() not in UI_WORDS and not SYNTHETIC.match(t):
                    names.setdefault(t, "Faixa")

    for d in docs.values():
        visit(d, collect)

    prio = {"Artista": 0, "Álbum": 1, "Playlist": 2, "Título": 3, "Consulta": 4, "Faixa": 5}
    best = {}
    for text, cat in names.items():
        k = text.lower()
        if k not in best or prio[cat] < prio[best[k][1]] or (prio[cat] == prio[best[k][1]] and text < best[k][0]):
            best[k] = (text, cat)
    names = dict(best.values())
    counters = {}
    mapping = {}
    for text, cat in sorted(names.items(), key=lambda kv: (kv[1], kv[0])):
        counters[cat] = counters.get(cat, 0) + 1
        mapping[text] = f"{cat} {counters[cat]}"
    ordered = sorted(mapping, key=len, reverse=True)
    pattern = re.compile("|".join(re.escape(t) for t in ordered), re.IGNORECASE)
    lower = {t.lower(): v for t, v in mapping.items()}

    ids = {}

    def collect_ids(d):
        for k, v in d.items():
            vals = v if isinstance(v, list) else [v]
            if k in ID_KEYS or k == "channelIds":
                for x in vals:
                    if isinstance(x, str):
                        m = map_id(x)
                        if m:
                            ids[x] = m

    for d in docs.values():
        visit(d, collect_ids)
    id_pattern = re.compile("|".join(re.escape(i) for i in sorted(ids, key=len, reverse=True))) if ids else None

    def rewrite(s, key):
        if not isinstance(s, str):
            return s
        if key == "url" and ("ytimg" in s or "googleusercontent" in s or "ggpht" in s):
            m = re.search(r"=w\d+[^/]*$", s)
            return HOST + h(s, 12) + (m.group(0) if m else ".jpg")
        if key == "url" and REAL_HOSTS.search(s):
            return "https://example.invalid/"
        if key in OPAQUE_KEYS and len(s) > 8:
            return h(s, len(s))
        if s in descriptions:
            return "Descrição fictícia."
        if key == "text" or key in ("title", "query", "label", "content"):
            s = pattern.sub(lambda m: lower[m.group(0).lower()], s) if ordered else s
            s = COUNT.sub("1 mi", s)
        if id_pattern:
            s = id_pattern.sub(lambda m: ids[m.group(0)], s)
        return s

    for f, d in docs.items():
        walk(d, rewrite)
        out = json.dumps(d, ensure_ascii=False, separators=(",", ":"))
        left = REAL_HOSTS.search(out)
        assert not left, f"{f.name}: host real restou: ...{out[max(0, left.start() - 160):left.end() + 40]}"
        f.write_text(out, encoding="utf-8")
    print(f"{len(files)} arquivos, {len(mapping)} nomes, {len(ids)} ids")
    for t, v in sorted(mapping.items(), key=lambda kv: kv[1])[:5]:
        print(f"  {v} <- {t!r}")


if __name__ == "__main__":
    main()
