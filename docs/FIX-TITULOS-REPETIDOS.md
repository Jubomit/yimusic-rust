# Títulos repetidos em faixas diferentes (YiMusic-RUST)

Data: 2026-12-21 · Escopo: `crates/yimusic-core` (resolução, serviço, cache), com integrações em `crates/yimusic-ui` e `src-tauri` quando indicadas · Status: proposta revisada com adendo obrigatório; nada alterado no código.

## 1. Sintoma

Em seções da Início (ex.: **"Favoritos antigos"**), várias faixas diferentes, com capas, ids e áudio distintos, aparecem com o mesmo título. Exemplo do MHRAP: Tobirama, Danzou, Shikamaru, Light e outras aparecem todas como **"Tipo Mhzin"**.

## 2. Causa raiz (confirmada)

**O app não gera o problema: ele só repete o que o YouTube Music devolve.** O backend do YT Music (cliente `WEB_REMIX`) troca o título de alguns vídeos OMV (`MUSIC_VIDEO_TYPE_OMV`) pelo nome do *asset* de música ligado a eles, por Content ID ou pelo cadastro da distribuidora. Quando o artista liga vários clipes ao mesmo asset, todos herdam o mesmo nome.

Teste feito em 2026-12-21, sem login:

| videoId | Título no YouTube (oEmbed / `next` WEB) | Título no YT Music (`next`/`player` WEB_REMIX) | `musicVideoType` |
|---|---|---|---|
| `fHDOh3mch_g` | Tipo Tobirama 🌊 (Naruto) \| Style Trap \| MHRAP | **Tipo Mhzin** | `MUSIC_VIDEO_TYPE_OMV` |
| `5uDN5KRjitg` | Tipo Danzou 🤕 (Naruto) Style Trap \| Sidney Scaccio \| MHRAP | **Tipo Mhzin** | `MUSIC_VIDEO_TYPE_OMV` |

A busca do YT Music devolve as duas como `Tipo Mhzin || Vídeo • MHRAP • …`. Itens OMV sem asset ligado, como "NINJA DESCOLADO 💥 (Naruto) | Style Trap | Pr…" no print, mantêm o título real do vídeo. Isso confirma que a troca vem do servidor.

### O que foi auditado e está correto

- `innertube/parse.rs`
  - `two_row_track` (l. 338) lê `title`.
  - `responsive_track_fb` (l. 291) lê `flexColumns[0]`.
  - `panel_track` (l. 367) lê `title`.
  - Nenhum deles mistura título com álbum ou artista.
- `innertube/pages.rs::shelf_section` (l. 110) e `dedupe_tracks` deduplicam por `id`, não por título.
- `views/home.rs` usa a chave `"{t.id}"` no `TrackCard` (l. 237). Não há reciclagem de nó com texto velho.
- `components/shared.rs::TrackCard` (l. 269) renderiza `track.title` direto das props.
- O player (`src-tauri/src/player.rs`) não sobrescreve o título com `videoDetails`.

Conclusão: **não há bug de parse nem de render.** Falta uma camada de correção de metadados.

## 3. Impacto além da Início

O título errado entra em todo lugar que guarda ou usa `Track.title`:

- **Busca, playlists, curtidas, "A seguir" e Relacionadas**: mesma origem `WEB_REMIX`.
- **Letras (`lyrics.rs::clean_title` / `*_record_matches`)**: a busca no LRCLIB usa "Tipo Mhzin". Pode trazer letra de outra faixa ou nenhuma.
- **Persistência (`userdata.json`, `history.json`, sync)**: grava o título errado. Ele continua errado mesmo depois de corrigir a origem.
- **Downloads**: usam `id` como chave, então não há colisão de arquivo. Mas o rótulo mostrado e o HTML offline (`downloads.rs` l. 1182) recebem o título errado.

## 4. Solução proposta

### 4.1 Estratégia

1. **Detectar**: numa lista, procurar faixas `kind == "video"` com o mesmo `(normalize(title), normalize(artist))` e **ids diferentes**. Esse é o sinal do asset compartilhado. ATV (`kind == "song"`) fica de fora, porque títulos iguais entre músicas de áudio podem ser legítimos ("Intro", "Interlude").
2. **Resolver**: buscar o título real do vídeo no **oEmbed** do YouTube, sem cookie:
   `GET https://www.youtube.com/oembed?format=json&url=https://www.youtube.com/watch?v={id}` devolve `{ "title", "author_name" }`.
   - É leve (~400 B), dispensa `visitorData` e PoToken e funciona sem login.
   - `player` WEB sem PoToken devolve `videoDetails` vazio (testado). Não serve.
   - `next` WEB funciona (`videoPrimaryInfoRenderer.title`), mas `Client::post_web` manda cookie e SAPISIDHASH. Para metadado público, não vale expor a sessão. Fica só como fallback, com um cliente anônimo.
3. **Limpar**: tirar do título do YouTube o ruído de canal, sem perder o nome da faixa (§4.4).
4. **Guardar em cache**: cache persistente por `videoId`, para não repetir requisições a cada Início.

### 4.2 Novo módulo `crates/yimusic-core/src/innertube/video_titles.rs`

```rust
use std::collections::HashMap;
use serde::{Deserialize, Serialize};
use yimusic_types::Track;
use crate::tracklist_norm::normalize; // ou mover `normalize` da UI para yimusic-core/util.rs

const OEMBED: &str = "https://www.youtube.com/oembed";
const MAX_BODY: usize = 16 * 1024;
const CONCURRENCY: usize = 4;
const TTL_OK: u64 = 30 * 86_400;   // 30 dias
const TTL_FAIL: u64 = 86_400;      // 1 dia (vídeo privado/embed off → 401/404)
const CAP: usize = 5_000;

#[derive(Clone, Serialize, Deserialize)]
pub struct Entry { pub title: Option<String>, pub fetched_at: u64 }

/// ids de vídeo cujo título colide com outro id diferente do mesmo artista.
pub fn colliding_ids<'a>(tracks: impl IntoIterator<Item = &'a Track>) -> Vec<String> {
    let mut groups: HashMap<(String, String), Vec<&str>> = HashMap::new();
    for t in tracks.into_iter().filter(|t| t.kind == "video") {
        let k = (normalize(&t.title), normalize(&t.artist));
        let v = groups.entry(k).or_default();
        if !v.contains(&t.id.as_str()) { v.push(&t.id); }
    }
    groups.into_values().filter(|v| v.len() > 1).flatten().map(str::to_owned).collect()
}

/// Reescreve `title` in-place nas faixas cujos ids foram resolvidos.
pub fn apply(tracks: &mut [Track], resolved: &HashMap<String, String>) {
    for t in tracks { if let Some(n) = resolved.get(&t.id) { t.title = n.clone(); } }
}
```

Busca do oEmbed:

- **Um `reqwest::Client` dedicado**: sem `cookie_store`, sem o header `Cookie`, `timeout(5s)`, User-Agent igual ao `FALLBACK_USER_AGENT`.
- Concorrência limitada: `futures::stream::iter(ids).map(fetch).buffer_unordered(CONCURRENCY)`. Usar o rate limiter existente (`rate.rs`) se ele cobrir `www.youtube.com`.
- **Validação**: antes de montar a URL, `is_video_id(id)` (já existe em `parse.rs`). A URL vai em `url::Url::query_pairs_mut()`, nunca em `format!` com input cru.
- **Corpo**: ler no máximo `MAX_BODY`, com a mesma técnica de `MAX_JSON_BYTES` em `client.rs`. Desserializar só `title: String`.
- **Respostas**: `200` grava `Entry { title: Some(tidy(..)) }`. `401`/`403`/`404` gravam `Entry { title: None }` com TTL curto. Erro de rede não grava nada e mantém o título original.

### 4.3 Cache persistente

- Arquivo: `paths::cache_dir()/video-titles.json`, ao lado do cache de imagens. Escrita atômica (tmp + rename), como já se faz em `storage.rs`.
- Estrutura em memória: `Mutex<HashMap<String, Entry>>` dentro de `Service`. Carga preguiçosa na primeira chamada.
- Despejo: acima de `CAP`, ordenar por `fetched_at` e descartar os mais antigos.
- `reset()`/logout: **não precisa limpar**. É metadado público, sem nada da sessão. Mas entra na rotina de "limpar cache" das Configurações.

### 4.4 Limpeza do título (`tidy_video_title`)

Títulos de clipe vêm com sufixos de canal: `Tipo Tobirama 🌊 (Naruto) | Style Trap | MHRAP`. Regra conservadora:

1. Separar por `" | "` e por `" // "`.
2. Manter **sempre** o 1º segmento.
3. Descartar os outros segmentos quando:
   - normalizado, o segmento é igual a um dos `artists[].name`, ou
   - casa com `(?i)^(style\s*trap|prod\.?\b.*|official.*|clipe.*|videoclipe.*|lyric.*|letra.*|visualizer)$`.
4. Tirar `\s*\((prod|feat)\.?[^)]*\)$` só se o título continuar com pelo menos 3 caracteres.
5. Limitar a 200 chars, como em `flex_artist_name`.

Resultado: `Tipo Tobirama 🌊 (Naruto)` e `Tipo Danzou 🤕 (Naruto) Style Trap`. Teste unitário com as duas strings reais acima.

### 4.5 Pontos de integração (`service_data.rs`)

Função única no serviço:

```rust
async fn fix_titles(&self, tracks: &mut [Track]) {
    let ids = video_titles::colliding_ids(tracks.iter());
    if ids.is_empty() { return; }
    let resolved = self.video_titles.resolve(&ids).await; // cache + oEmbed
    video_titles::apply(tracks, &resolved);
}
```

Chamar antes de devolver os dados à UI:

| Entrada | Onde | Observação |
|---|---|---|
| `home()` (l. 229) | sobre **todas as seções juntas** | colisões atravessam seções, e "Favoritos antigos" sozinha já basta |
| `cached_home` | aplicar **antes** de gravar no `PageSlot` | o cache em memória já guarda o título corrigido |
| `liked()` (l. 254), `playlist()` (l. 265), `album()` (l. 274) | lista completa | playlists longas: só faixas `video` com colisão |
| `artist()` (l. 282), `related()` (l. 290) | tracks das seções | |
| busca (`search.rs`) | `SearchResult.tracks` + `videos` | |
| `next.rs` ("A seguir") | fila montada por `panel_track` | `PlaylistPanelVideoWrapper.counterpart` também traz a versão ATV. Se a ATV tiver título diferente do OMV, dá para usar sem rede |

**Caso sem colisão.** Um OMV sozinho com título de asset, por exemplo o único "Tipo Mhzin" da fila, não é detectado pela regra de colisão. Fase 2: ao tocar uma faixa `kind == "video"`, resolver o título dela, que vem do cache na maioria das vezes, e atualizar `Player.current` e o histórico. Custo: no máximo 1 requisição por faixa nova tocada.

### 4.6 Migração dos dados já salvos

`userdata.json`, `history.json` e o payload de sync guardam "Tipo Mhzin":

- Ao carregar `UserData`, rodar `colliding_ids` sobre curtidas e histórico e agendar `fix_titles` em segundo plano (sem bloquear o boot).
- Gravar de volta só se algum título mudou. O sync propaga a correção normalmente: o título é campo de exibição e não entra na chave de merge, que é o `id`. Conferir isso em `sync.rs`.

### 4.7 Letras

Em `lyrics()` (l. 610), chamar `fix_titles` (ou consultar o cache) antes de `clean_title`. Com o título real ("Tipo Tobirama (Naruto)"), o match do LRCLIB volta a funcionar.

## 5. Testes

1. **Unitário `colliding_ids`**:
   - 3 `Track` `kind: "video"` com `"Tipo Mhzin"`/`"MHRAP"` e ids diferentes devolvem os 3 ids.
   - 2 `kind: "song"` iguais devolvem `[]`.
   - O mesmo id repetido devolve `[]`.
2. **Unitário `tidy_video_title`**: as duas strings reais da tabela do §2.
3. **Fixture**: `tests/fixtures/home-forgotten-favorites.json`, com `musicResponsiveListItemRenderer` OMV repetidos, e servidor oEmbed mock (`wiremock`) cobrindo 200, 404 e timeout.
4. **E2E (`tests/prod_e2e.rs`, opcional, rede real)**: `fHDOh3mch_g` resolve para um título com "Tobirama".
5. **Regressão**: a Início sem colisões não faz nenhuma requisição ao oEmbed (contar chamadas no mock).

## 6. Riscos e decisões

- **Privacidade**: o oEmbed recebe só o `videoId`, sem cookie nem `visitorData`. Não usar `post_web`, que envia SAPISIDHASH.
- **Divergência de intenção**: o título "oficial" do YT Music é o do asset. A troca só acontece com colisão, que é exatamente quando o metadado oficial é inútil.
- **Rate limit / 429**: concorrência 4, cache de 30 dias e só ids colidentes. A Início típica gera de 0 a 20 requisições na primeira carga e 0 nas seguintes.
- **oEmbed indisponível**: o título original continua. Não piora nada em relação a hoje.

## 7. Adendo de revisão — obrigatório antes da implementação

Este adendo prevalece sobre os pontos conflituosos das seções 3 a 6. A revisão validou os dois oEmbed sem cookie, mas não reproduziu novamente a resposta WEB_REMIX. Também confirmou que o plano original precisa das correções e dos detalhes abaixo.

### 7.1 Fatos do código que corrigem o plano

- **Persistência**: o app usa `state.json` e `session.json` (`crates/yimusic-core/src/storage.rs`), não `userdata.json` e `history.json`. `UserData` fica em `crates/yimusic-ui/src/userdata.rs`; portanto, a migração não pode ser feita somente em `yimusic-core`.
- **Curtidas**: `store_keys::LIKED` persistente guarda somente ids. `liked_tracks` é um índice em memória na UI. Não existe título de curtida para migrar nesse arquivo.
- **Histórico e sessão**: `store_keys::HISTORY` guarda `Track` completo. `store_keys::SESSION` também guarda `title` na fila salva (`crates/yimusic-ui/src/engine.rs::session_snapshot`). Os dois precisam entrar no escopo da migração.
- **Downloads**: `Entry` e o `index.json` guardam `title` (`crates/yimusic-core/src/downloads.rs`). Corrigir novas respostas não altera downloads já indexados nem o HTML offline gerado a partir desses metadados.
- **Sync**: o payload atual de histórico envia somente `id`, `playedAt`, `position` e `updatedAt`; o merge atualiza `playedAt`/`position`, não `title` (`crates/yimusic-core/src/sync.rs::build_push_payload` e `apply_bundle_to_store`). A correção, portanto, é local por aparelho. Propagar títulos por sync exige mudança separada de protocolo e testes de conflito; não presumir que isso já funciona.
- **Infraestrutura**: `paths::cache_dir()` não existe; existem `paths::data_dir()` e `paths::local_dir()`. `rate.rs` limita comandos Tauri, não requisições para `www.youtube.com`. `futures`, `url` e `wiremock` não são dependências diretas de `yimusic-core`.

### 7.2 Decisões de produto que precisam ficar explícitas

1. **Alvo da correção**: somente `MUSIC_VIDEO_TYPE_OMV` ou todo `kind == "video"`? Hoje `item_kind` e `watch_kind` transformam qualquer tipo não-ATV em `"video"` e tipos ausentes em `"song"` (`crates/yimusic-core/src/innertube/parse.rs`). Se o alvo for somente OMV, preservar o `musicVideoType` em `Track` ou em metadado equivalente e representar ausência como desconhecida, sem presumir ATV.
2. **Colisão ou resolução individual**: a fase 2 e as letras exigem `resolve_id(videoId)` mesmo sem colisão; isso contradiz a afirmação de que a troca ocorre somente com colisão. Recomendação: manter colisões para limites de rede em listas e expor `resolve_id` para playback e letras, documentando que esses caminhos também podem substituir o título. Se a decisão for somente colisão, remover a fase 2 e não prometer correção de OMV isolado.
3. **Sync de títulos**: manter metadado corrigido somente localmente, resolvendo novamente em cada aparelho, ou alterar o protocolo de sync. Essa decisão deve ser registrada antes da migração.

### 7.3 Detecção e resolução

- Preservar os grupos de colisão até a aplicação, em vez de achatá-los imediatamente em `Vec<String>`. Deduplicar ids globalmente, inclusive quando o mesmo id aparecer com metadados diferentes.
- Tratar colisão como heurística, não prova. Faixas legítimas diferentes podem compartilhar título e artista. Critério conservador sugerido: só reescrever um grupo quando o oEmbed confirmar títulos limpos distintos para ids diferentes; se todos continuarem com o mesmo título, não aplicar mudança.
- Criar normalização própria no core, com trim e colapso de espaços. Não mover a `normalize` da UI sem testes de regressão de busca, filtro e ordenação.
- Definir um teto de ids por chamada (sugestão inicial: 20), single-flight por `videoId` e concorrência máxima 4. Concorrência sozinha não é rate limit.
- Tratar `429` com `Retry-After` e backoff. Não gravar cache negativo para timeout, erro de rede, `429` ou `5xx`. Revisar separadamente o significado de `403`; usar TTL negativo curto somente para respostas comprovadamente definitivas, como `401`/`404` quando aplicável.
- Usar `reqwest::Url::query_pairs_mut()`, padrão já presente no projeto, ou adicionar explicitamente o crate `url`. Se manter `buffer_unordered`, adicionar `futures` às dependências; para o mock, adicionar `wiremock` como dev-dependency ou usar o mock TCP manual já usado nos testes.
- Desserializar `title` e `author_name`, rejeitar título vazio e manter o título original em qualquer falha. O cliente dedicado continua sem cookie, sem `visitorData` e sem SAPISIDHASH.

### 7.4 Cache persistente

- Usar um caminho existente, por exemplo `paths::local_dir().join("video-titles.json")`, ou criar explicitamente `paths::cache_dir()`. Injetar o caminho no construtor do resolvedor para isolar testes.
- Versionar o formato do JSON. Arquivo corrompido ou incompatível deve ser ignorado/quarentenado e recriado, sem impedir o app de abrir.
- Reutilizar `util::write_atomic`; remover expirados antes de aplicar `CAP`; não manter `Mutex` bloqueado durante await.
- Serializar carga e gravação do cache e manter single-flight por id, evitando requisições e escritas duplicadas entre home, busca e playlists abertas ao mesmo tempo.
- Criar a rotina real de "limpar cache" no backend e expô-la nas Configurações, ou remover essa promessa do plano. Hoje `views/settings.rs` não possui essa rotina.

### 7.5 Limpeza do título

- Definir expressamente o que acontece com segmentos que não correspondem a artista nem ao regex: manter, descartar ou abortar a limpeza. A redação atual não determina isso.
- Usar `author_name` do oEmbed como sinal adicional de sufixo de canal. No exemplo `5uDN5KRjitg`, o segmento `Sidney Scaccio` só será removido pela regra atual se estiver em `artists[]`; o `author_name` é `MHRAP`. Fixar um fixture com o `Track` real antes de prometer o resultado esperado.
- Preservar títulos legítimos que contenham ` | `, validar separadores e maiúsculas/minúsculas e nunca aplicar um resultado vazio. A limpeza deve falhar de forma conservadora, mantendo o título original.

### 7.6 Integrações obrigatórias

- Aplicar correções em **todos** os caminhos: rede, hit de `PageCache`, stale-while-revalidate, task em `tokio::spawn`, hit e miss de `search_cache`. Ou corrigir na leitura e na gravação, ou invalidar/atualizar os caches quando uma nova resolução chegar; corrigir somente antes de `set_home`/`set_playlist` é insuficiente.
- Tornar o resolvedor compartilhável por `Arc` para as tasks de refresh, que hoje capturam `PageCache` e `Client`, não `&Ytm`.
- Na busca, detectar colisões sobre a união de `SearchResult.tracks` e `SearchResult.videos` e aplicar o resultado aos dois, antes de gravar no cache e também nos hits.
- A fila "A seguir" de produção é `Player.queue` na UI, não uma fila separada montada por `next.rs::panel_tracks`. A fase 2 precisa integrar `play_track`/`go_to`/`start_track` e restauração de sessão em `crates/yimusic-ui/src/engine.rs`.
- Na resolução assíncrona do playback, verificar `videoId` e uma geração antes de aplicar o resultado. Uma resposta tardia não pode sobrescrever uma faixa já trocada. Atualizar `Player.current`, ocorrências correspondentes da fila, histórico e sessão; persistir somente se houve mudança. Hoje `player_load` recebe somente `videoId` e `autoplay`, então não recarregar o áudio só para trocar o título.
- Em `lyrics()`, chamar `resolve_id(id)` antes de `Lrclib.find`; `clean_title` fica dentro de `crates/yimusic-core/src/lyrics.rs`, não no início de `service_data.rs::lyrics`. Quando o título mudar, invalidar a entrada de letras do id ou incluir uma versão/hash do título na chave, pois o hit atual por `id|external` retorna antes de qualquer correção.

### 7.7 Migração revisada

- Migrar `store_keys::HISTORY`, `store_keys::SESSION` e o índice de downloads, com código na UI/Tauri quando necessário. Curtidas não precisam de migração de título: a persistência guarda ids e a hidratação vem do serviço.
- Não usar somente `colliding_ids` na migração: um item salvo isoladamente não forma colisão. Resolver por ids únicos, em segundo plano e dentro do mesmo teto de requisições, sem bloquear o boot.
- Gravar somente quando algum título mudar. Manter a migração local, salvo se a decisão de §7.2 aprovar uma mudança de protocolo de sync.

### 7.8 Testes adicionais obrigatórios

1. Parser: OMV explícito, outro tipo não-ATV e `musicVideoType` ausente.
2. Colisões: mesmo id em grupos diferentes, deduplicação global, duplicatas legítimas, grupo cujo oEmbed mantém o mesmo título e falhas parciais.
3. Rede: teto de ids, duas chamadas concomitantes para o mesmo id gerando uma requisição, `429` com `Retry-After`, `403`, `5xx`, timeout e erro de rede sem cache negativo indevido.
4. Cache: JSON corrompido, versão desconhecida, TTL de sucesso/falha, despejo por `CAP`, limpeza pelas Configurações e ausência de lock durante await.
5. Integrações: hit/miss/stale/background de home e playlists, hit/miss de busca, união de `tracks`+`videos` e nenhuma requisição quando não houver ids elegíveis.
6. Limpeza: os dois exemplos reais com seus `Track`s, `author_name`, `Sidney Scaccio`, segmentos não correspondentes, pipes legítimos, maiúsculas e resultado vazio.
7. Letras e playback: invalidação de letra cacheada com título errado; resposta tardia após troca de faixa; atualização de `Player.current`/fila/histórico/sessão sem recarregar áudio.
8. Migração: histórico, sessão e downloads, inclusive item isolado; nenhuma gravação quando nada mudar; teste documentando se o título é local ou sincronizado.
