//! E2E real do cliente Rust contra o servidor de sincronização.
//!
//! Usa uma conta descartável criada na hora e apagada ao final. Não roda na
//! suíte normal: é `#[ignore]` e só deve ser executado de propósito:
//!
//! ```text
//! cargo test -p yimusic-core --test prod_e2e -- --ignored --nocapture
//! ```
//!
//! `YIMUSIC_E2E_URL` sobrescreve a URL (padrão: produção). Nenhum segredo é
//! gravado: e-mail e senha são gerados neste processo e vivem só no diretório
//! temporário do teste, apagado ao final.

#![cfg(windows)]

use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use yimusic_core::storage::Store;
use yimusic_core::sync::{now_ms, SyncClient};
use yimusic_types::{store_keys, PlaylistData, Track};

const DEFAULT_URL: &str = "https://yimusic.vertraweb.app";

fn unique(tag: &str) -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0)
        ^ (tag.len() as u128)
}

async fn body_json(res: reqwest::Response) -> Result<Value, String> {
    let status = res.status();
    let text = res.text().await.map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(format!("HTTP {status}: {text}"));
    }
    serde_json::from_str(&text).map_err(|e| format!("JSON inválido ({status}): {e}: {text}"))
}

async fn app_token(
    http: &reqwest::Client,
    base: &str,
    email: &str,
    password: &str,
) -> Result<String, String> {
    let res = http
        .post(format!("{base}/v1/auth/login"))
        .json(&json!({ "email": email, "password": password }))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let body = body_json(res).await?;
    body.get("token")
        .and_then(Value::as_str)
        .filter(|t| !t.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| "login sem token".to_owned())
}

async fn export(http: &reqwest::Client, base: &str, token: &str) -> Result<Value, String> {
    let res = http
        .get(format!("{base}/v2/account/export"))
        .bearer_auth(token)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    body_json(res).await
}

async fn session_cookie(
    http: &reqwest::Client,
    base: &str,
    email: &str,
    password: &str,
) -> Result<Option<String>, String> {
    let res = http
        .post(format!("{base}/api/auth/login"))
        .json(&json!({ "email": email, "password": password }))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if res.status() == reqwest::StatusCode::UNAUTHORIZED {
        // Conta já apagada (limpeza repetida) não é erro.
        return Ok(None);
    }
    if !res.status().is_success() {
        return Err(format!("login web falhou: HTTP {}", res.status()));
    }
    res.headers()
        .get_all(reqwest::header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find_map(|raw| {
            let first = raw.split(';').next().unwrap_or("").trim();
            first
                .starts_with("yimusic_session=")
                .then(|| first.to_owned())
        })
        .map(Some)
        .ok_or_else(|| "login web sem cookie de sessão".to_owned())
}

async fn delete_account(
    http: &reqwest::Client,
    base: &str,
    email: &str,
    password: &str,
) -> Result<(), String> {
    let Some(cookie) = session_cookie(http, base, email, password).await? else {
        return Ok(());
    };
    let res = http
        .post(format!("{base}/api/auth/delete-account"))
        .header(reqwest::header::COOKIE, cookie)
        .json(&json!({ "password": password }))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let status = res.status();
    let text = res.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(format!("exclusão da conta falhou: HTTP {status}: {text}"));
    }
    Ok(())
}

struct Scenario {
    base: String,
    email: String,
    password: String,
}

async fn run(scenario: &Scenario) -> Result<(), String> {
    let Scenario {
        base,
        email,
        password,
    } = scenario;
    let http = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .map_err(|e| e.to_string())?;

    let dir1 = tempfile::tempdir().map_err(|e| e.to_string())?;
    let store1 = Store::open(dir1.path());
    let client1 = SyncClient::open(dir1.path());
    client1
        .set_server_url(base)
        .map_err(|e| format!("set_server_url: {e:?}"))?;

    // Cadastro + sessão do app.
    let status = client1
        .register(email, password, "E2E Descartável")
        .await
        .map_err(|e| format!("register: {e:?}"))?;
    if !status.connected {
        return Err("cadastro não conectou a sessão".into());
    }

    // Escrita de estado local: tema, curtida e histórico.
    client1.mark_local_key_updated(store_keys::THEME, now_ms());
    store1
        .set(store_keys::THEME, json!("oled"))
        .map_err(|e| format!("theme: {e:?}"))?;

    let old_liked = store1.get(store_keys::LIKED);
    let liked_a = "dQw4w9WgXcQ";
    let liked_b = "9bZkp7q19f0";
    store1
        .set(store_keys::LIKED, json!([liked_a]))
        .map_err(|e| format!("liked: {e:?}"))?;
    client1.record_local_change(
        store_keys::LIKED,
        old_liked.as_ref(),
        store1.get(store_keys::LIKED).as_ref(),
    );

    let played_at = (now_ms() - 60_000) as f64;
    store1
        .set(
            store_keys::HISTORY,
            json!([{
                "id": liked_a,
                "title": "E2E",
                "artist": "YiMusic",
                "playedAt": played_at,
                "position": 3.0
            }]),
        )
        .map_err(|e| format!("history: {e:?}"))?;
    client1.record_local_change(
        store_keys::HISTORY,
        None,
        store1.get(store_keys::HISTORY).as_ref(),
    );

    // Playlist completa (a v2 só envia snapshot completo).
    let playlist_id = format!("PLe2e{}", unique("pl"));
    let playlist = PlaylistData {
        id: playlist_id.clone(),
        name: "E2E descartável".into(),
        tracks: vec![Track {
            id: liked_a.into(),
            title: "E2E".into(),
            ..Track::default()
        }],
        complete: true,
        ..PlaylistData::default()
    };
    client1.record_playlist_snapshot(&playlist, "saved");

    // Primeiro push: servidor vazio recebe o estado inteiro (bootstrap).
    let outcome = client1
        .sync_now(&store1)
        .await
        .map_err(|e| format!("sync inicial: {e:?}"))?;
    if !outcome.synced {
        return Err("sync inicial não sincronizou".into());
    }

    // Segundo aparelho: login por senha e pull.
    let dir2 = tempfile::tempdir().map_err(|e| e.to_string())?;
    let store2 = Store::open(dir2.path());
    let client2 = SyncClient::open(dir2.path());
    client2
        .set_server_url(base)
        .map_err(|e| format!("set_server_url 2: {e:?}"))?;
    client2
        .login_password(email, password)
        .await
        .map_err(|e| format!("login_password: {e:?}"))?;
    client2
        .sync_now(&store2)
        .await
        .map_err(|e| format!("pull inicial: {e:?}"))?;
    if store2.get(store_keys::THEME) != Some(json!("oled")) {
        return Err(format!(
            "pull não trouxe o tema: {:?}",
            store2.get(store_keys::THEME)
        ));
    }
    let pulled_liked = store2
        .get(store_keys::LIKED)
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default();
    if !pulled_liked.iter().any(|v| v == liked_a) {
        return Err(format!("pull não trouxe a curtida A: {pulled_liked:?}"));
    }
    let pulled_history = store2
        .get(store_keys::HISTORY)
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default();
    if !pulled_history
        .iter()
        .any(|v| v.get("id").and_then(Value::as_str) == Some(liked_a))
    {
        return Err(format!("pull não trouxe o histórico: {pulled_history:?}"));
    }

    // Aparelho 2 adiciona uma curtida (push só da diferença).
    let before_add = store2.get(store_keys::LIKED);
    store2
        .set(store_keys::LIKED, json!([liked_a, liked_b]))
        .map_err(|e| format!("liked 2: {e:?}"))?;
    client2.record_local_change(
        store_keys::LIKED,
        before_add.as_ref(),
        store2.get(store_keys::LIKED).as_ref(),
    );
    client2
        .sync_now(&store2)
        .await
        .map_err(|e| format!("push curtida B: {e:?}"))?;

    client1
        .sync_now(&store1)
        .await
        .map_err(|e| format!("pull curtida B: {e:?}"))?;
    let liked1 = store1
        .get(store_keys::LIKED)
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default();
    if !liked1.iter().any(|v| v == liked_b) {
        return Err(format!("aparelho 1 não recebeu a curtida B: {liked1:?}"));
    }

    // Aparelho 1 remove A: tombstone com data própria precisa vencer no servidor.
    let before_remove = store1.get(store_keys::LIKED);
    store1
        .set(store_keys::LIKED, json!([liked_b]))
        .map_err(|e| format!("liked remove: {e:?}"))?;
    client1.record_local_change(
        store_keys::LIKED,
        before_remove.as_ref(),
        store1.get(store_keys::LIKED).as_ref(),
    );
    client1
        .sync_now(&store1)
        .await
        .map_err(|e| format!("push tombstone: {e:?}"))?;

    client2
        .sync_now(&store2)
        .await
        .map_err(|e| format!("pull tombstone: {e:?}"))?;
    let liked2 = store2
        .get(store_keys::LIKED)
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default();
    if liked2.iter().any(|v| v == liked_a) {
        return Err(format!("tombstone não removeu A no aparelho 2: {liked2:?}"));
    }
    if !liked2.iter().any(|v| v == liked_b) {
        return Err(format!("aparelho 2 perdeu a curtida B: {liked2:?}"));
    }

    // Exportação: prova que o servidor guardou tema, curtidas (com tombstone),
    // histórico e playlist.
    let token = app_token(&http, base, email, password).await?;
    let exported = export(&http, base, &token).await?;
    if exported.get("theme").and_then(Value::as_str) != Some("oled") {
        return Err(format!("export sem tema: {:?}", exported.get("theme")));
    }
    let exported_liked = exported
        .get("liked")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let active = |id: &str| {
        exported_liked
            .iter()
            .find(|x| x.get("id").and_then(Value::as_str) == Some(id))
            .cloned()
    };
    match active(liked_a) {
        Some(item) if item.get("deleted").and_then(Value::as_bool) == Some(true) => {}
        other => return Err(format!("export sem tombstone de A: {other:?}")),
    }
    match active(liked_b) {
        Some(item) if item.get("deleted").and_then(Value::as_bool) != Some(true) => {}
        other => return Err(format!("export sem curtida B ativa: {other:?}")),
    }
    let exported_history = exported
        .get("history")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if !exported_history
        .iter()
        .any(|x| x.get("id").and_then(Value::as_str) == Some(liked_a))
    {
        return Err(format!("export sem histórico: {exported_history:?}"));
    }
    let exported_playlists = exported
        .get("playlists")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let playlist = exported_playlists
        .iter()
        .find(|x| x.get("id").and_then(Value::as_str) == Some(playlist_id.as_str()))
        .ok_or_else(|| format!("export sem playlist {playlist_id}: {exported_playlists:?}"))?;
    if playlist.get("trackIds") != Some(&json!([liked_a])) {
        return Err(format!(
            "playlist no export com faixas erradas: {playlist:?}"
        ));
    }

    // Limpar histórico pela rota dedicada e conferir no export.
    let res = http
        .delete(format!("{base}/v2/history"))
        .bearer_auth(&token)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !res.status().is_success() {
        return Err(format!("DELETE /v2/history: HTTP {}", res.status()));
    }
    let exported = export(&http, base, &token).await?;
    let active_history = exported
        .get("history")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|x| x.get("deleted").and_then(Value::as_bool) != Some(true))
        .count();
    if active_history != 0 {
        return Err(format!("histórico ativo após limpar: {active_history}"));
    }

    // logout-all: o token usado até aqui precisa ser revogado.
    client1
        .logout_all()
        .await
        .map_err(|e| format!("logout_all: {e:?}"))?;
    let res = http
        .get(format!("{base}/v2/sync"))
        .bearer_auth(&token)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if res.status() != reqwest::StatusCode::UNAUTHORIZED {
        return Err(format!(
            "token antigo ainda vale após logout-all: HTTP {}",
            res.status()
        ));
    }

    // Login de novo (cliente) e exclusão da conta pela API web (senha).
    client1
        .login_password(email, password)
        .await
        .map_err(|e| format!("login final: {e:?}"))?;
    delete_account(&http, base, email, password).await?;

    let res = http
        .post(format!("{base}/v1/auth/login"))
        .json(&json!({ "email": email, "password": password }))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if res.status() != reqwest::StatusCode::UNAUTHORIZED {
        return Err(format!(
            "conta ainda entra após exclusão: HTTP {}",
            res.status()
        ));
    }

    println!(
        "E2E OK: cadastro, login, push/pull, curtidas com tombstone, histórico, playlist, export, logout-all e exclusão"
    );
    Ok(())
}

#[tokio::test]
#[ignore = "E2E real contra produção; use uma conta descartável"]
async fn production_sync_e2e() {
    let base = std::env::var("YIMUSIC_E2E_URL").unwrap_or_else(|_| DEFAULT_URL.to_owned());
    let stamp = unique("e2e");
    let email = format!("yimusic-e2e-{stamp}@example.com");
    let password = format!("E2e!{stamp}Xq7");
    let scenario = Scenario {
        base,
        email: email.clone(),
        password: password.clone(),
    };

    let outcome = run(&scenario).await;
    // A conta é descartável: apaga mesmo se o cenário falhar.
    let cleanup = delete_account(
        &reqwest::Client::new(),
        &scenario.base,
        &scenario.email,
        &scenario.password,
    )
    .await;

    match (outcome, cleanup) {
        (Ok(()), Ok(())) => {}
        (Err(err), Ok(())) => panic!("E2E falhou (conta {email} apagada): {err}"),
        (Ok(()), Err(err)) => panic!("E2E passou, mas a limpeza falhou: {err}"),
        (Err(err), Err(cleanup_err)) => panic!(
            "E2E falhou e a conta descartável {email} pode ter sobrado: {err}; limpeza: {cleanup_err}"
        ),
    }
}
