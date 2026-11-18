use yimusic_core::innertube::{account, Client};
use yimusic_core::vault::read_electron_vault;

#[tokio::main]
async fn main() {
    let dir = std::env::args().nth(1).expect("pasta do app Electron");
    let cookie =
        read_electron_vault(std::path::Path::new(&dir)).and_then(|s| s.cookie().map(str::to_owned));
    let client = Client::new(cookie, None).expect("cliente");
    match account::fetch(&client).await {
        Ok(Some(a)) => println!(
            "nome={} foto={} premium={:?}",
            !a.name.is_empty(),
            !a.avatar.is_empty(),
            a.is_premium
        ),
        Ok(None) => println!("visitante (sem nome no menu)"),
        Err(e) => println!("erro {e} ({})", e.kind()),
    }
}
