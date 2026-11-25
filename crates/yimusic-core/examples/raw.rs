use serde_json::Value;
use yimusic_core::innertube::Client;
use yimusic_core::vault::read_electron_vault;

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [dir, endpoint, body, out] = args.as_slice() else {
        eprintln!("uso: raw <pasta-electron|-> <endpoint> <json> <saida>");
        std::process::exit(2);
    };
    let cookie = if dir == "-" {
        None
    } else {
        read_electron_vault(std::path::Path::new(dir)).and_then(|s| s.cookie().map(str::to_owned))
    };
    let client = Client::new(cookie, None).expect("cliente");
    let cfg = client.ytcfg().await.expect("ytcfg");
    eprintln!(
        "ytcfg: versão {} logado={}",
        cfg.client_version, cfg.logged_in
    );
    let body: Value = serde_json::from_str(body).expect("json");
    match client.post(endpoint, body).await {
        Ok(v) => {
            std::fs::write(out, serde_json::to_vec_pretty(&v).unwrap()).unwrap();
            eprintln!("ok -> {out}");
        }
        Err(e) => eprintln!("erro: {e} ({})", e.kind()),
    }
}
