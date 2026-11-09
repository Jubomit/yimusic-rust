// Estatísticas de escuta (#58/#60): funções puras sobre o histórico local
// (itens com playedAt em ms, salvo pelo player em ytm_play_history).

// Chave numérica do dia local (AAAAMMDD): única por calendário, compara e agrupa sem lib
const dayKeyOf = (date) => date.getFullYear() * 10000 + (date.getMonth() + 1) * 100 + date.getDate();

const isValidTs = (ts) => typeof ts === "number" && Number.isFinite(ts) && ts > 0;

export const VALID_RANGES = [7, 30];

// Faixas ouvidas por dia nos últimos `days` dias (7 ou 30), do mais antigo ao hoje.
// Dias sem faixa entram com count 0 (o gráfico precisa da coluna vazia).
export const listeningByDay = (items, days, now = Date.now()) => {
  const range = VALID_RANGES.includes(days) ? days : 7;
  const counts = new Map();
  for (const item of items || []) {
    const ts = item?.playedAt;
    if (!isValidTs(ts)) continue;
    const key = dayKeyOf(new Date(ts));
    counts.set(key, (counts.get(key) || 0) + 1);
  }
  const today = new Date(now);
  today.setHours(0, 0, 0, 0);
  const series = [];
  for (let i = range - 1; i >= 0; i--) {
    const day = new Date(today);
    day.setDate(day.getDate() - i);
    const dd = String(day.getDate()).padStart(2, "0");
    const mm = String(day.getMonth() + 1).padStart(2, "0");
    series.push({
      key: `d-${i}`,
      day: dayKeyOf(day),
      label: `${dd}/${mm}`,
      count: counts.get(dayKeyOf(day)) || 0
    });
  }
  return series;
};

// Total de faixas no período do gráfico (legenda do header)
export const totalInRange = (series) => (series || []).reduce((acc, d) => acc + d.count, 0);

// Streak: dias consecutivos com ≥1 faixa, terminando hoje ou ontem.
// Hoje sem faixa não quebra o streak (o dia só acabou à meia-noite).
export const listeningStreak = (items, now = Date.now()) => {
  const days = new Set();
  for (const item of items || []) {
    const ts = item?.playedAt;
    if (!isValidTs(ts)) continue;
    days.add(dayKeyOf(new Date(ts)));
  }
  if (days.size === 0) return 0;
  const cursor = new Date(now);
  cursor.setHours(0, 0, 0, 0);
  if (!days.has(dayKeyOf(cursor))) cursor.setDate(cursor.getDate() - 1); // termina ontem
  if (!days.has(dayKeyOf(cursor))) return 0;
  let streak = 0;
  while (days.has(dayKeyOf(cursor))) {
    streak++;
    cursor.setDate(cursor.getDate() - 1);
  }
  return streak;
};

// Data relativa do toque: "hoje às 14:32", "ontem às 09:05", "07/11 às 08:00"
// (com o ano quando não é o ano atual). Timestamp inválido vira "".
export const formatPlayedAt = (ts, now = Date.now()) => {
  if (!isValidTs(ts)) return "";
  const date = new Date(ts);
  const hh = String(date.getHours()).padStart(2, "0");
  const mm = String(date.getMinutes()).padStart(2, "0");
  const hhmm = `${hh}:${mm}`;
  const today = new Date(now);
  today.setHours(0, 0, 0, 0);
  const day = new Date(ts);
  day.setHours(0, 0, 0, 0);
  // Diferença em dias de calendário (Math.round absorve o horário de verão de 23/25 h)
  const diffDays = Math.round((today.getTime() - day.getTime()) / 86400000);
  if (diffDays === 0) return `hoje às ${hhmm}`;
  if (diffDays === 1) return `ontem às ${hhmm}`;
  const dd = String(date.getDate()).padStart(2, "0");
  const month = String(date.getMonth() + 1).padStart(2, "0");
  if (date.getFullYear() === today.getFullYear()) return `${dd}/${month} às ${hhmm}`;
  return `${dd}/${month}/${date.getFullYear()} às ${hhmm}`;
};
