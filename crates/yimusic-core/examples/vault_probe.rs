use yimusic_core::vault::{read_electron_vault, Session};

fn main() {
    let dir = std::env::args()
        .nth(1)
        .expect("informe a pasta do app Electron");
    match read_electron_vault(std::path::Path::new(&dir)) {
        Some(Session::Cookie(c)) => {
            let names: Vec<&str> = c
                .split(';')
                .filter_map(|p| p.trim().split_once('=').map(|(k, _)| k))
                .collect();
            println!("OK cookie com {} pares: {}", names.len(), names.join(", "));
        }
        None => println!("FALHOU: não decifrou"),
    }
}
