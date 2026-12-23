#!/system/bin/sh
# Mede o app no próprio aparelho (roda pelo adb shell). Use scripts/medir-celular.ps1.
P=com.yimusic.mobile
XML=/data/local/tmp/yi-medida.xml
FASE=$1
now() { date +%s%3N; }
frames() { dumpsys gfxinfo $P | sed -n 's/^Total frames rendered: //p' | head -1; }
stats() { dumpsys gfxinfo $P | grep -E '^(Total frames|Janky frames:|50th|90th|95th|99th|Number Missed Vsync|Number Slow UI)' | tr '\n' ';'; echo; }
# Estado da sessão de mídia do app: 2 pausado, 3 tocando, 6 carregando.
estado() { dumpsys media_session | grep -A12 "package=$P" | sed -n 's/.*state=PlaybackState {state=\([A-Z]*(*\)\{0,1\}\([0-9]\).*/\2/p' | head -1; }
item() { dumpsys media_session | grep -A12 "package=$P" | sed -n 's/.*active item id=\([0-9-]*\).*/\1/p' | head -1; }
# Tempo de CPU em ticks de 10 ms.
ticks() { sed 's/.*) //' "$1" 2>/dev/null | awk '{print $12+$13}'; }
toca() {
  uiautomator dump $XML >/dev/null 2>&1
  b=$(grep -oE "(text|content-desc)=\"$1\"[^>]*bounds=\"[^\"]*\"" $XML | tail -1 | grep -oE '\[[0-9,]*\]\[[0-9,]*\]' | tr -c '0-9\n' ' ')
  rm -f $XML
  [ -z "$b" ] && return 1
  set -- $b
  s=$(now) # hora do toque, para quem cronometra
  input tap $((($1 + $3) / 2)) $((($2 + $4) / 2))
}
frente() { dumpsys window | grep mCurrentFocus | grep -q $P; }
web() { ps -A -o PID,NAME | grep webview:sandboxed | awk '{print $1}' | sort; }
espera() { i=0; while [ $i -lt $2 ]; do [ "$(estado)" = "$1" ] && return 0; sleep 0.1; i=$((i + 1)); done; return 1; }
# cpu <nome> <segundos>: CPU do app, da thread principal e da WebView, e quadros desenhados.
cpu() {
  A=$(pidof $P); f0=$(frames); t0=$(now)
  a0=$(ticks /proc/$A/stat); m0=$(ticks /proc/$A/task/$A/stat); w0=$(ticks /proc/$W/stat)
  sleep $2
  a1=$(ticks /proc/$A/stat); m1=$(ticks /proc/$A/task/$A/stat); w1=$(ticks /proc/$W/stat)
  t1=$(now); f1=$(frames)
  echo "$1|$((t1 - t0))|$((a1 - a0))|$((m1 - m0))|$((${w1:-0} - ${w0:-0}))|$((f1 - f0))" |
    awk -F"|" '{printf "%-22s app %.1f%%  thread principal %.1f%%  WebView %.1f%%  quadros/s %.1f  (100%% = 1 núcleo)\n",$1,$3*1000/$2,$4*1000/$2,$5*1000/$2,$6*1000/$2}'
}

# troca <nome>: do toque em Próxima até a faixa nova tocar.
troca() {
  a=$(item); toca Próxima || return
  i=0
  while [ $i -lt 300 ]; do
    [ "$(item)" != "$a" ] && [ "$(estado)" = 3 ] && { e=$(now); echo "$1: $((e - s)) ms"; return; }
    i=$((i + 1))
  done
  echo "$1: não tocou"
}
trocas() {
  for n in 1 2 3; do sleep 13; troca "troca depois de 13 s"; done
  troca "troca logo em seguida"
}

if [ "$(estado)" = 3 ]; then echo "O app está tocando: pause antes de medir."; exit 1; fi

if [ "$FASE" = abertura ]; then
  for n in 1 2 3 4 5; do
    am force-stop $P; sleep 1
    s=$(now); t=$(am start -W -n $P/.MainActivity | sed -n 's/TotalTime: //p')
    # O esqueleto pulsa sem parar; quando os quadros cessam, o Início já entrou.
    last=-1; mark=$(now)
    while :; do
      f=$(frames); n2=$(now)
      if [ "$f" != "$last" ]; then last=$f; mark=$n2; fi
      [ $((n2 - mark)) -gt 700 ] && break
      [ $((n2 - s)) -gt 20000 ] && { mark=$n2; break; }
    done
    echo "abertura $n: primeiro quadro ${t} ms; Início pronto $((mark - s)) ms"
  done
  exit
fi

if ! frente; then am start -W -n $P/.MainActivity >/dev/null; sleep 6; fi
frente || { echo "O app não está na frente."; exit 1; }

rola() {
  dumpsys gfxinfo $P reset >/dev/null
  for i in 1 2 3 4; do input swipe 540 1700 540 700 180; sleep 0.5; done
  for i in 1 2 3 4; do input swipe 540 700 540 1700 180; sleep 0.5; done
  echo "$1: $(stats)"
}

if [ "$FASE" = rolagem ]; then
  rola "rolagem parado 1"; rola "rolagem parado 2"; W=0
  cpu "parado" 8
  exit
fi

# tocando: sem som, e o volume volta no fim.
V=$(cmd media_session volume --stream 3 --get 2>/dev/null | sed -n 's/.*volume is \([0-9]*\).*/\1/p')
[ -z "$V" ] && { echo "Não li o volume; nada foi tocado."; exit 1; }
fim() { [ "$(estado)" = 3 ] || [ "$(estado)" = 6 ] && { frente && toca Pausar; }; cmd media_session volume --stream 3 --set $V >/dev/null 2>&1; }
echo "volume antes: $V"
trap 'fim' EXIT
cmd media_session volume --stream 3 --set 0 >/dev/null 2>&1
toca Tocar || { echo "Botão Tocar não encontrado."; exit 1; }
espera 3 300 || { echo "Não começou a tocar em 30 s."; exit 1; }
echo "play até tocar: $(($(now) - s)) ms"
sleep 5
# A WebView do player é o processo isolado que mais trabalha enquanto toca.
um=$(web | while read p; do echo "$p $(ticks /proc/$p/stat)"; done); sleep 3
W=$(echo "$um" | while read p t; do d=$(ticks /proc/$p/stat); echo "$((${d:-0} - ${t:-0})) $p"; done | sort -rn | awk 'NR==1 && $1>0 {print $2}'); W=${W:-0}
[ "$W" = 0 ] && echo "aviso: processo da WebView não identificado"
# trocas: toque em Próxima com e sem a próxima já carregada.
if [ "$FASE" = trocas ]; then trocas; exit; fi
# consumo: só a faixa atual em segundo plano, sem trocar; serve para comparar duas versões.
if [ "$FASE" = consumo ]; then
  input keyevent HOME; sleep 3
  cpu "tocando, fundo 1" 12; cpu "tocando, fundo 2" 12
  echo "threads do app (% de 1 núcleo):"
  top -H -b -n 2 -d 5 -p $(pidof $P) -o %CPU,CMD -s 1 -m 8 | tail -8
  if [ "$W" != 0 ]; then
    echo "threads da WebView (% de 1 núcleo):"
    top -H -b -n 2 -d 5 -p $W -o %CPU,CMD -s 1 -m 8 | tail -8
  fi
  am start -W -n $P/.MainActivity >/dev/null; sleep 1
  exit
fi
cpu "tocando, Início" 10
rola "rolagem tocando"
input keyevent HOME; sleep 2
cpu "tocando, fundo" 10
echo "threads do app, em fundo (% de 1 núcleo):"
top -H -b -n 2 -d 5 -p $(pidof $P) -o %CPU,CMD -s 1 -m 8 | tail -8
am start -W -n $P/.MainActivity >/dev/null; sleep 1
trocas
dumpsys meminfo $P | grep -E 'TOTAL PSS'
[ "$W" != 0 ] && dumpsys meminfo $W | grep -E 'TOTAL PSS' | sed 's/^/WebView /'
