use dioxus::core::spawn_forever;
use dioxus::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::state::Player;
use crate::toast::Kind;

pub const PRESETS: [(&str, &str, [f64; 5]); 6] = [
    ("flat", "Plano (Padrão)", [0.0, 0.0, 0.0, 0.0, 0.0]),
    (
        "bassBoost",
        "Bass Boost Intenso",
        [8.0, 6.0, 2.0, 0.0, -1.0],
    ),
    ("electronic", "Eletrônica / EDM", [6.0, 4.0, -1.0, 3.0, 5.0]),
    ("vocal", "Realce Vocal", [-2.0, 1.0, 5.0, 4.0, 1.0]),
    ("rock", "Rock & Guitarras", [5.0, 3.0, -2.0, 4.0, 6.0]),
    ("acoustic", "Acústico & Suave", [3.0, 2.0, 1.0, 3.0, 3.0]),
];

const MAX_CUSTOM: usize = 20;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CustomPreset {
    pub id: String,
    pub name: String,
    pub gains: [f64; 5],
    pub preamp: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EqState {
    pub preset: String,
    pub gains: [f64; 5],
    pub preamp: f64,
    pub custom: Vec<CustomPreset>,
}

impl Default for EqState {
    fn default() -> Self {
        Self {
            preset: "flat".into(),
            gains: [0.0; 5],
            preamp: 0.0,
            custom: Vec::new(),
        }
    }
}

fn valid_gains(v: &Value) -> Option<[f64; 5]> {
    let a = v.as_array().filter(|a| a.len() == 5)?;
    let mut out = [0.0; 5];
    for (i, g) in a.iter().enumerate() {
        out[i] = g.as_f64().filter(|g| g.is_finite() && g.abs() <= 24.0)?;
    }
    Some(out)
}

fn sanitize_custom(raw: Option<&Value>) -> Vec<CustomPreset> {
    let mut out: Vec<CustomPreset> = Vec::new();
    for item in raw.and_then(Value::as_array).into_iter().flatten() {
        let s = |k: &str, n: usize| {
            item.get(k)
                .and_then(Value::as_str)
                .map(|s| s.trim().chars().take(n).collect::<String>())
                .unwrap_or_default()
        };
        let (id, name) = (s("id", 48), s("name", 32));
        if id.is_empty() || name.is_empty() || out.iter().any(|p| p.id == id) {
            continue;
        }
        let Some(gains) = item.get("gains").and_then(valid_gains) else {
            continue;
        };
        let preamp = item
            .get("preamp")
            .and_then(Value::as_f64)
            .filter(|v| v.is_finite())
            .unwrap_or(0.0)
            .clamp(-12.0, 12.0);
        out.push(CustomPreset {
            id,
            name,
            gains,
            preamp,
        });
        if out.len() >= MAX_CUSTOM {
            break;
        }
    }
    out
}

impl EqState {
    pub fn from_prefs(p: &Map<String, Value>) -> Self {
        let mut s = Self::default();
        if let Some(v) = p
            .get("eqPreamp")
            .and_then(Value::as_f64)
            .filter(|v| v.is_finite() && v.abs() <= 12.0)
        {
            s.preamp = v;
        }
        s.custom = sanitize_custom(p.get("customEqPresets"));
        if let Some(g) = p.get("eqGains").and_then(valid_gains) {
            s.gains = g;
            let saved = p.get("eqPreset").and_then(Value::as_str).unwrap_or("");
            let known = saved == "custom"
                || PRESETS.iter().any(|(k, _, _)| *k == saved)
                || saved
                    .strip_prefix("user:")
                    .is_some_and(|id| s.custom.iter().any(|c| c.id == id));
            s.preset = if known {
                saved.to_owned()
            } else {
                "custom".into()
            };
        }
        s
    }

    pub fn write_prefs(&self, p: &mut Map<String, Value>) {
        p.insert("eqPreset".into(), json!(self.preset));
        p.insert("eqGains".into(), json!(self.gains));
        p.insert("eqPreamp".into(), json!(self.preamp));
        p.insert("customEqPresets".into(), json!(self.custom));
    }

    pub fn apply(&mut self, key: &str) -> bool {
        if let Some(id) = key.strip_prefix("user:") {
            let Some(c) = self.custom.iter().find(|c| c.id == id).cloned() else {
                return false;
            };
            self.preset = key.into();
            self.gains = c.gains;
            self.preamp = c.preamp;
            return true;
        }
        let Some((_, _, gains)) = PRESETS.iter().find(|(k, _, _)| *k == key) else {
            return false;
        };
        self.preset = key.into();
        self.gains = *gains;
        self.preamp = 0.0;
        true
    }

    pub fn set_gain(&mut self, band: usize, db: f64) {
        if band < 5 && db.is_finite() {
            self.preset = "custom".into();
            self.gains[band] = db.clamp(-12.0, 12.0);
        }
    }

    pub fn save_custom(&mut self, raw: &str, new_id: String) -> Option<String> {
        let name: String = raw.trim().chars().take(32).collect();
        if name.is_empty() {
            return None;
        }
        let lower = name.to_lowercase();
        let id = self
            .custom
            .iter()
            .find(|p| p.name.to_lowercase() == lower)
            .map_or(new_id, |p| p.id.clone());
        self.custom.retain(|p| p.id != id);
        self.custom.push(CustomPreset {
            id: id.clone(),
            name: name.clone(),
            gains: self.gains,
            preamp: self.preamp,
        });
        let excess = self.custom.len().saturating_sub(MAX_CUSTOM);
        self.custom.drain(..excess);
        self.preset = format!("user:{id}");
        Some(name)
    }

    pub fn delete_custom(&mut self, id: &str) {
        self.custom.retain(|p| p.id != id);
        if self.preset == format!("user:{id}") {
            self.preset = "custom".into();
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SleepTimer {
    At(f64),
    EndOfTrack,
}

impl Player {
    pub fn send_eq(&self) {
        let (gains, preamp) = {
            let eq = self.eq.peek();
            (eq.gains, eq.preamp)
        };
        let (send_gains, send_preamp) = {
            let r = self.refs.peek();
            (
                !r.eq_sent || r.last_eq_gains != gains,
                !r.eq_sent || r.last_eq_preamp != preamp,
            )
        };
        if send_gains {
            crate::engine::cmd("eq", json!(gains));
        }
        if send_preamp {
            crate::engine::cmd("preamp", json!(preamp));
        }
        let mut r = self.refs();
        r.last_eq_gains = gains;
        r.last_eq_preamp = preamp;
        r.last_eq_send = js_sys::Date::now();
        r.eq_sent = true;
        r.eq_pending = false;
    }

    pub fn update_eq(&self, f: impl FnOnce(&mut EqState)) {
        let mut eq = self.eq;
        f(&mut eq.write());
        self.send_eq_throttled();
    }

    /// Chamado no `onchange` dos sliders e em ações discretas: aplica e persiste.
    pub fn commit_eq(&self) {
        self.send_eq();
        self.save_prefs();
    }

    fn send_eq_throttled(&self) {
        let (gains, preamp) = {
            let eq = self.eq.peek();
            (eq.gains, eq.preamp)
        };
        {
            let r = self.refs.peek();
            if r.eq_sent && r.last_eq_gains == gains && r.last_eq_preamp == preamp {
                return;
            }
        }
        if js_sys::Date::now() - self.refs.peek().last_eq_send >= 100.0 {
            self.send_eq();
            return;
        }
        {
            let mut r = self.refs();
            r.eq_pending = true;
            if r.eq_timer {
                return;
            }
            r.eq_timer = true;
        }
        let this = *self;
        spawn_forever(async move {
            crate::dom::sleep_ms(100).await;
            let pending = {
                let mut r = this.refs();
                r.eq_timer = false;
                std::mem::take(&mut r.eq_pending)
            };
            if pending {
                this.send_eq();
            }
        });
    }

    pub fn set_sleep_timer(&self, timer: Option<SleepTimer>) {
        let mut sig = self.sleep_timer;
        sig.set(timer);
        let Some(SleepTimer::At(ends_at)) = timer else {
            return;
        };
        let mut this = *self;
        spawn_forever(async move {
            let wait = (ends_at - js_sys::Date::now()).max(0.0);
            crate::dom::sleep_ms(wait.min(i32::MAX as f64) as i32).await;
            if *this.sleep_timer.peek() != Some(SleepTimer::At(ends_at)) {
                return;
            }
            this.sleep_timer.set(None);
            if *this.playing.peek() {
                this.pause_now();
            }
            this.toasts.show("Timer: reprodução pausada", Kind::Info);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefs_round_trip_and_validation() {
        let p: Map<String, Value> = serde_json::from_value(json!({
            "eqPreset": "user:a", "eqGains": [1, 2, 3, 4, 5], "eqPreamp": 3,
            "customEqPresets": [
                {"id": "a", "name": " Fone ", "gains": [1, 2, 3, 4, 5], "preamp": 30},
                {"id": "a", "name": "dup", "gains": [0, 0, 0, 0, 0]},
                {"id": "b", "name": "ruim", "gains": [0, 0, 99, 0, 0]}
            ]
        }))
        .unwrap();
        let s = EqState::from_prefs(&p);
        assert_eq!(s.preset, "user:a");
        assert_eq!(s.custom.len(), 1);
        assert_eq!(s.custom[0].name, "Fone");
        assert_eq!(s.custom[0].preamp, 12.0);
        let mut out = Map::new();
        s.write_prefs(&mut out);
        assert_eq!(EqState::from_prefs(&out), s);
        let unknown: Map<String, Value> =
            serde_json::from_value(json!({"eqPreset": "x", "eqGains": [0, 0, 0, 0, 1]})).unwrap();
        assert_eq!(EqState::from_prefs(&unknown).preset, "custom");
        let bad: Map<String, Value> =
            serde_json::from_value(json!({"eqGains": [0, 0], "eqPreamp": 50})).unwrap();
        assert_eq!(EqState::from_prefs(&bad), EqState::default());
    }

    #[test]
    fn presets_gains_and_custom() {
        let mut s = EqState {
            preamp: 4.0,
            ..EqState::default()
        };
        assert!(s.apply("rock"));
        assert_eq!((s.gains, s.preamp), ([5.0, 3.0, -2.0, 4.0, 6.0], 0.0));
        assert!(!s.apply("nao-existe"));
        s.set_gain(2, 30.0);
        assert_eq!((s.preset.as_str(), s.gains[2]), ("custom", 12.0));
        s.preamp = -3.0;
        assert_eq!(
            s.save_custom("  Meu  ", "id1".into()).as_deref(),
            Some("Meu")
        );
        assert_eq!(s.preset, "user:id1");
        s.set_gain(0, 1.0);
        s.save_custom("meu", "id2".into());
        assert_eq!(s.custom.len(), 1, "mesmo nome substitui");
        assert_eq!(s.custom[0].gains[0], 1.0);
        assert!(s.apply("flat"));
        assert!(s.apply("user:id1"));
        assert_eq!(s.preamp, -3.0);
        s.delete_custom("id1");
        assert_eq!((s.custom.len(), s.preset.as_str()), (0, "custom"));
        assert_eq!(s.save_custom("   ", "x".into()), None);
        for i in 0..25 {
            s.save_custom(&format!("p{i}"), format!("i{i}"));
        }
        assert_eq!(s.custom.len(), 20);
        assert_eq!(s.custom[0].name, "p5");
    }
}
