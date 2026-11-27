use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use dioxus::prelude::*;
use serde::de::DeserializeOwned;
use serde_json::Value;
use yimusic_types::AppError;

use crate::bridge;
use crate::dom::sleep_ms;

const TTL_MS: f64 = 5.0 * 60.0 * 1000.0;
const MAX_ENTRIES: usize = 50;

type Entries = HashMap<String, (f64, Rc<dyn Any>)>;

thread_local! {
    static CACHE: RefCell<Entries> = RefCell::new(HashMap::new());
    static INFLIGHT: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
    static EPOCH: Cell<u64> = const { Cell::new(0) };
}

static INVALIDATIONS: GlobalSignal<u64> = Signal::global(|| 0);

fn now() -> f64 {
    js_sys::Date::now()
}

fn cached<T: 'static>(key: &str) -> Option<Rc<T>> {
    CACHE.with_borrow(|c| {
        c.get(key)
            .filter(|(at, _)| now() - at < TTL_MS)
            .and_then(|(_, v)| v.clone().downcast::<T>().ok())
    })
}

fn store(key: &str, value: Rc<dyn Any>) {
    CACHE.with_borrow_mut(|c| {
        let t = now();
        c.insert(key.to_owned(), (t, value));
        c.retain(|_, (at, _)| t - *at < TTL_MS);
        while c.len() > MAX_ENTRIES {
            let oldest = c
                .iter()
                .min_by(|a, b| a.1 .0.total_cmp(&b.1 .0))
                .map(|(k, _)| k.clone());
            match oldest {
                Some(k) => c.remove(&k),
                None => break,
            };
        }
    });
}

/// Apaga as entradas com o prefixo. Prefixo vazio é recusado: limpar tudo é
/// `clear_all`, explícito (UI-25-01).
///
/// Não mexe em `INFLIGHT`: a requisição em voo termina, mas o `EPOCH` novo
/// impede que o resultado antigo entre no cache. Remover a chave em voo fazia
/// todos os que esperavam por ela dispararem a mesma requisição de uma vez.
pub fn drop_cache(prefix: &str) {
    if prefix.is_empty() {
        debug_assert!(false, "drop_cache(\"\"): use clear_all()");
        return;
    }
    EPOCH.set(EPOCH.get() + 1);
    CACHE.with_borrow_mut(|c| c.retain(|k, _| !k.starts_with(prefix)));
}

/// Esvazia o cache inteiro (troca de conta, bloqueio, sync da biblioteca).
pub fn clear_all() {
    EPOCH.set(EPOCH.get() + 1);
    CACHE.with_borrow_mut(|c| c.clear());
}

pub fn invalidate(prefix: &str) {
    if prefix.is_empty() {
        debug_assert!(false, "invalidate(\"\"): use invalidate_all()");
        return;
    }
    drop_cache(prefix);
    *INVALIDATIONS.write() += 1;
}

/// `clear_all` + recarrega as telas que usam `use_ytm`.
pub fn invalidate_all() {
    clear_all();
    *INVALIDATIONS.write() += 1;
}

struct InflightGuard(String);

impl Drop for InflightGuard {
    fn drop(&mut self) {
        INFLIGHT.with_borrow_mut(|s| s.remove(&self.0));
    }
}

async fn fetch<T: DeserializeOwned + 'static>(
    key: &str,
    cmd: &str,
    args: &Value,
) -> Result<Rc<T>, AppError> {
    while INFLIGHT.with_borrow(|s| s.contains(key)) {
        sleep_ms(50).await;
    }
    if let Some(v) = cached::<T>(key) {
        return Ok(v);
    }
    INFLIGHT.with_borrow_mut(|s| s.insert(key.to_owned()));
    let _guard = InflightGuard(key.to_owned());
    let started = EPOCH.get();
    let value = Rc::new(bridge::invoke::<Value, T>(cmd, args).await?);
    if EPOCH.get() == started {
        store(key, value.clone());
    }
    Ok(value)
}

pub struct Query<T: 'static> {
    pub data: Option<Rc<T>>,
    pub error: Option<AppError>,
    pub loading: bool,
    pub reload: Reload,
}

#[derive(Clone, Copy, PartialEq)]
pub struct Reload(Signal<u32>);

impl Reload {
    pub fn run(mut self) {
        self.0 += 1;
    }
}

type Loaded<T> = Option<(String, Result<Rc<T>, AppError>)>;

pub fn use_ytm<T: DeserializeOwned + 'static>(
    key: Option<String>,
    cmd: &'static str,
    args: Value,
) -> Query<T> {
    let nonce = use_signal(|| 0u32);
    let seen = use_hook(|| Rc::new(Cell::new(0u32)));
    let dep_key = key.clone();
    let res = use_resource(use_reactive!(|(dep_key, args)| {
        let n = nonce();
        let _ = INVALIDATIONS.read();
        let seen = seen.clone();
        async move {
            let key = dep_key?;
            if seen.replace(n) != n {
                CACHE.with_borrow_mut(|c| c.remove(&key));
            }
            let result = fetch::<T>(&key, cmd, &args).await;
            Some((key, result))
        }
    }));

    let reload = Reload(nonce);
    let Some(key) = key else {
        return Query {
            data: None,
            error: None,
            loading: false,
            reload,
        };
    };
    let current: Option<Loaded<T>> = res.read().clone();
    match current.flatten() {
        Some((k, result)) if k == key => match result {
            Ok(v) => Query {
                data: Some(v),
                error: None,
                loading: false,
                reload,
            },
            Err(e) => Query {
                data: None,
                error: Some(e),
                loading: false,
                reload,
            },
        },
        _ => match cached::<T>(&key) {
            Some(v) => Query {
                data: Some(v),
                error: None,
                loading: false,
                reload,
            },
            None => Query {
                data: None,
                error: None,
                loading: true,
                reload,
            },
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seed(keys: &[&str]) {
        CACHE.with_borrow_mut(|c| {
            c.clear();
            for k in keys {
                c.insert((*k).to_owned(), (0.0, Rc::new(()) as Rc<dyn Any>));
            }
        });
        INFLIGHT.with_borrow_mut(|s| {
            s.clear();
            s.insert("playlist:PL1".to_owned());
        });
    }

    fn keys() -> Vec<String> {
        let mut k: Vec<String> = CACHE.with_borrow(|c| c.keys().cloned().collect());
        k.sort();
        k
    }

    #[test]
    fn drop_cache_keeps_inflight_and_bumps_epoch() {
        seed(&["playlist:PL1", "playlist:PL2", "library"]);
        let before = EPOCH.get();
        drop_cache("playlist:");
        assert_eq!(keys(), vec!["library".to_owned()]);
        // UI-25-01: quem espera a requisição em voo continua esperando por ela.
        assert!(INFLIGHT.with_borrow(|s| s.contains("playlist:PL1")));
        assert_eq!(EPOCH.get(), before + 1);
    }

    #[test]
    fn clear_all_empties_cache_but_not_inflight() {
        seed(&["playlist:PL1", "library"]);
        clear_all();
        assert!(keys().is_empty());
        assert!(INFLIGHT.with_borrow(|s| s.contains("playlist:PL1")));
    }

    #[test]
    #[cfg(not(debug_assertions))]
    fn empty_prefix_is_a_no_op_in_release() {
        seed(&["library"]);
        drop_cache("");
        assert_eq!(keys(), vec!["library".to_owned()]);
    }

    #[test]
    #[cfg(debug_assertions)]
    #[should_panic(expected = "clear_all")]
    fn empty_prefix_is_rejected_in_debug() {
        drop_cache("");
    }
}
