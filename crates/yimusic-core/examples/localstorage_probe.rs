fn main() {
    let dir = std::env::args().nth(1).expect("pasta do app antigo");
    let map = yimusic_core::migration::read_local_storage(std::path::Path::new(&dir));
    for (k, v) in &map {
        let size = v.to_string().len();
        let items = v
            .as_array()
            .map(|a| format!(" ({} itens)", a.len()))
            .unwrap_or_default();
        println!("{k}: {size} bytes{items}");
    }
    if let Some(out) = std::env::args().nth(2) {
        std::fs::write(out, serde_json::Value::Object(map.clone()).to_string()).expect("gravar");
    }
    println!("{} chaves", map.len());
}
