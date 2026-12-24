use std::collections::HashSet;
use std::path::PathBuf;

fn capability_permissions(file: &str) -> HashSet<String> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("capabilities")
        .join(file);
    let text = std::fs::read_to_string(&path).expect("capability legível");
    let json: serde_json::Value = serde_json::from_str(&text).expect("capability é JSON");
    json["permissions"]
        .as_array()
        .expect("permissions é array")
        .iter()
        .filter_map(|v| v.as_str().map(str::to_owned))
        .collect()
}

const FROM_PLAYER: [&str; 3] = ["player_ready", "player_state", "player_spectrum"];

#[test]
fn player_window_only_reports() {
    let granted = capability_permissions("player.json");
    let expected: HashSet<String> = FROM_PLAYER
        .iter()
        .map(|c| format!("allow-{}", c.replace('_', "-")))
        .collect();
    assert_eq!(granted, expected);
}

#[test]
fn every_command_has_a_capability() {
    let granted = capability_permissions("main.json");
    let missing: Vec<&str> = yimusic_lib::manifest::COMMANDS
        .iter()
        .copied()
        .filter(|command| !FROM_PLAYER.contains(command))
        .filter(|command| {
            let permission = format!("allow-{}", command.replace('_', "-"));
            !granted.contains(&permission)
        })
        .collect();
    assert!(
        missing.is_empty(),
        "comandos sem permissão em capabilities/: {missing:?}"
    );
}

#[test]
fn main_window_never_grants_remote_content() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("capabilities")
        .join("main.json");
    let json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert!(json.get("remote").is_none());
}
