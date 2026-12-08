use jicho_core::{
    routing::{ErrorClass, Feature, Route},
    spend::SpendLedger,
};
use std::{
    fs,
    future::Future,
    path::PathBuf,
    pin::Pin,
    sync::{Mutex, OnceLock},
};
use tauri::State;

fn key(feature: Feature) -> &'static str {
    match feature {
        Feature::Chat => "chat",
        Feature::DictationCleanup => "dictation_cleanup",
        Feature::MeetingNotes => "meeting_notes",
        Feature::AgentTask => "agent_task",
    }
}
pub fn defaults(feature: Feature) -> Route {
    match feature {
        Feature::DictationCleanup => vec![("anthropic".into(), crate::flow::cleanup::MODEL.into())],
        Feature::MeetingNotes => vec![
            ("anthropic".into(), {
                let model = crate::settings::load().model;
                if model.trim().is_empty() {
                    crate::claude::DEFAULT_MODEL.into()
                } else {
                    model
                }
            }),
            ("anthropic".into(), crate::flow::cleanup::MODEL.into()),
        ],
        Feature::Chat => {
            let s = crate::settings::load();
            vec![(s.chat_provider.clone(), crate::chat::model_for(&s, &s.chat_provider))]
        }
        Feature::AgentTask => vec![("anthropic".into(), crate::claude::DEFAULT_MODEL.into())],
    }
}
pub fn route(feature: Feature) -> Route {
    crate::settings::load()
        .feature_routes
        .get(key(feature))
        .filter(|r| !r.is_empty())
        .cloned()
        .unwrap_or_else(|| defaults(feature))
}

fn ledger_path() -> PathBuf {
    crate::settings::config_dir().join("spend.json")
}
static LEDGER: OnceLock<Mutex<SpendLedger>> = OnceLock::new();
fn ledger() -> &'static Mutex<SpendLedger> {
    LEDGER.get_or_init(|| {
        Mutex::new(
            fs::read(ledger_path())
                .ok()
                .and_then(|b| serde_json::from_slice(&b).ok())
                .unwrap_or_default(),
        )
    })
}
fn save_ledger(l: &SpendLedger) {
    if let Ok(bytes) = serde_json::to_vec(l) {
        let path = ledger_path();
        if let Some(p) = path.parent() {
            let _ = crate::platform::ensure_private_dir(p);
        }
        let _ = fs::write(path, bytes);
    }
}
#[tauri::command]
pub fn routes_get(shared: State<crate::Shared>) -> std::collections::BTreeMap<String, Route> {
    let s = shared.settings.lock().unwrap();
    [Feature::Chat, Feature::DictationCleanup, Feature::MeetingNotes, Feature::AgentTask]
        .into_iter()
        .map(|f| {
            (
                key(f).into(),
                s.feature_routes
                    .get(key(f))
                    .filter(|r| !r.is_empty())
                    .cloned()
                    .unwrap_or_else(|| defaults(f)),
            )
        })
        .collect()
}
#[tauri::command]
pub fn routes_set(shared: State<crate::Shared>, routes: std::collections::BTreeMap<String, Route>) -> Result<(), String> {
    for (feature, route) in &routes {
        if !["chat", "dictation_cleanup", "meeting_notes", "agent_task"].contains(&feature.as_str()) {
            return Err(format!("Unknown feature: {feature}"));
        }
        for (provider, model) in route {
            if jicho_core::providers::lookup(provider).is_none() {
                return Err(format!("Unknown provider: {provider}"));
            }
            if model.trim().is_empty() {
                return Err("Model cannot be empty".into());
            }
        }
    }
    let mut s = shared.settings.lock().unwrap();
    s.feature_routes = routes;
    crate::settings::save(&s).map_err(|e| e.to_string())
}
#[tauri::command]
pub fn spend_get() -> SpendLedger {
    ledger().lock().unwrap().clone()
}
#[tauri::command]
pub fn spend_set_cap(cap_usd: Option<f64>) -> Result<SpendLedger, String> {
    if cap_usd.is_some_and(|v| !v.is_finite() || v < 0.0) {
        return Err("Cap must be a non-negative number".into());
    }
    let mut l = ledger().lock().unwrap();
    l.cap_usd = cap_usd;
    save_ledger(&l);
    Ok(l.clone())
}

/// Chat does not send max_tokens; this stands in for the worst-case answer when checking the cap.
const CHAT_MAX_TOKENS_ESTIMATE: u64 = 4096;

type DispatchFuture = Pin<Box<dyn Future<Output = Result<(String, Option<(u64, u64)>), String>> + Send>>;
type Dispatcher = dyn Fn(&str, &str) -> DispatchFuture + Send + Sync;
type PriceLookup<'a> = &'a (dyn Fn(&str) -> Option<jicho_core::providers::PricePerMtok> + Send + Sync);

async fn complete_with(
    route: &Route,
    ledger: &Mutex<SpendLedger>,
    price_for_id: PriceLookup<'_>,
    dispatch: &Dispatcher,
    system: &str,
    user: &str,
    max_tokens: u32,
) -> Result<String, String> {
    let mut last = String::from("No provider configured");
    for (provider, model) in route {
        let price = price_for_id(provider);
        let estimate = ((system.len() + user.len()) / 4) as u64;
        if price.is_some() {
            let mut l = ledger.lock().unwrap();
            let month = jicho_core::spend::SpendLedger::default().month;
            l.rollover(&month);
            if l.check_before_dispatch(price, estimate, max_tokens as u64).is_err() {
                last = crate::i18n::t("Monthly AI spend cap reached. Raise it in Settings or use another provider.");
                continue;
            }
        }
        let result = dispatch(provider, model).await;
        match result {
            Ok((v, usage)) => {
                if price.is_some() {
                    let mut l = ledger.lock().unwrap();
                    let (input, output) = usage.unwrap_or((estimate, (v.len() / 4) as u64));
                    l.record(input, output, price);
                    save_ledger(&l);
                }
                return Ok(v);
            }
            Err(e) => {
                let c = classify(&e);
                last = e;
                if !jicho_core::routing::should_fall_back(&c) {
                    return Err(last);
                }
            }
        }
    }
    Err(last)
}

pub async fn complete(feature: Feature, system: &str, user: &str, max_tokens: u32, timeout: std::time::Duration) -> Result<String, String> {
    let r = route(feature);
    let dispatch_system = system.to_string();
    let dispatch_user = user.to_string();
    let real = move |provider: &str, model: &str| -> DispatchFuture {
        let provider = provider.to_string();
        let model = model.to_string();
        let system = dispatch_system.clone();
        let user = dispatch_user.clone();
        Box::pin(async move {
            if provider == "anthropic" {
                return crate::claude::complete(&model, &system, &user, max_tokens, timeout)
                    .await
                    .map(|s| (s, None));
            }
            if let Some(p) = crate::openai_compat::provider(&provider) {
                let key = crate::secrets::get(p.key).ok_or_else(|| "API key missing".to_string())?;
                return crate::openai_compat::complete(p, &key, &model, &system, &user, max_tokens, timeout).await;
            }
            let settings = crate::settings::load();
            if let Some(server) = crate::local_chat::server(&settings, &provider) {
                return crate::local_chat::complete(&server, &model, &system, &user, max_tokens, timeout)
                    .await
                    .map(|s| (s, None));
            }
            Err("not available for this feature".into())
        })
    };
    complete_with(&r, ledger(), &price_for, &real, system, user, max_tokens).await
}
fn classify(e: &str) -> ErrorClass {
    let x = e.to_lowercase();
    if x.contains("401") || x.contains("403") || x.contains("api key") {
        ErrorClass::Auth
    } else if x.contains("402") || x.contains("quota") || x.contains("credit") {
        ErrorClass::Quota
    } else if x.contains("429") || x.contains("rate limit") {
        ErrorClass::Rate
    } else if x.contains("timeout") || x.contains("timed out") {
        ErrorClass::Timeout
    } else if x.contains("connect") || x.contains("dns") || x.contains("network") {
        ErrorClass::Network
    } else if x.contains("refus") || x.contains("policy") {
        ErrorClass::Policy
    } else {
        ErrorClass::Other
    }
}

/// Price of a provider from the shared manifest; None for unpriced providers and local servers.
fn price_for(provider: &str) -> Option<jicho_core::providers::PricePerMtok> {
    if matches!(provider, "ollama" | "lmstudio" | "custom") {
        return None;
    }
    jicho_core::providers::lookup(provider).and_then(|p| p.price_per_mtok)
}

/// Chat: refuse a priced API-key call before it is sent when the monthly cap is reached.
pub fn check_chat_cap(provider: &str, est_input_tokens: usize) -> Result<(), String> {
    let price = price_for(provider);
    if price.is_none() {
        return Ok(());
    }
    let mut l = ledger().lock().unwrap();
    let month = SpendLedger::default().month;
    l.rollover(&month);
    if l.check_before_dispatch(price, est_input_tokens as u64, CHAT_MAX_TOKENS_ESTIMATE)
        .is_err()
    {
        return Err(crate::i18n::t("Monthly AI spend cap reached. Raise it in Settings or use another provider."));
    }
    Ok(())
}

/// Chat: record what a priced call cost, using the response's usage or a chars/4 estimate.
pub fn record_chat_usage(provider: &str, usage: Option<(u64, u64)>, est_input: usize, est_output: usize) {
    let price = price_for(provider);
    if price.is_none() {
        return;
    }
    let (input, output) = usage.unwrap_or((est_input as u64, est_output as u64));
    let mut l = ledger().lock().unwrap();
    l.record(input, output, price);
    save_ledger(&l);
}

#[cfg(test)]
mod tests {
    use super::*;
    use jicho_core::providers::PricePerMtok;
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    fn r(items: &[(&str, &str)]) -> Route {
        items.iter().map(|(p, m)| (p.to_string(), m.to_string())).collect()
    }

    fn priced(input: f64, output: f64) -> Option<PricePerMtok> {
        Some(PricePerMtok { input, output })
    }

    async fn run(route: &Route, ledger: &Mutex<SpendLedger>, dispatch: &Dispatcher) -> Result<String, String> {
        complete_with(route, ledger, &price_for, dispatch, "system", "user text", 100).await
    }

    fn ledger_with_cap(cap: Option<f64>) -> Mutex<SpendLedger> {
        let mut l = SpendLedger::default();
        l.cap_usd = cap;
        Mutex::new(l)
    }

    #[tokio::test]
    async fn falls_back_in_order_on_rate_auth_and_other_but_stops_on_policy() {
        let route = r(&[("a", "1"), ("b", "2"), ("c", "3")]);
        for err in ["429 rate limit", "401 unauthorized", "something odd"] {
            let seen = Arc::new(Mutex::new(Vec::new()));
            let seen2 = seen.clone();
            let d = move |p: &str, _: &str| -> DispatchFuture {
                seen2.lock().unwrap().push(p.to_string());
                let (p, err) = (p.to_string(), err.to_string());
                Box::pin(async move {
                    if p == "c" {
                        Ok(("done".into(), None))
                    } else {
                        Err(err)
                    }
                })
            };
            assert_eq!(run(&route, &ledger_with_cap(None), &d).await.unwrap(), "done", "{err}");
            assert_eq!(*seen.lock().unwrap(), ["a", "b", "c"], "{err}");
        }
        let seen = Arc::new(Mutex::new(Vec::new()));
        let seen2 = seen.clone();
        let d = move |p: &str, _: &str| -> DispatchFuture {
            seen2.lock().unwrap().push(p.to_string());
            Box::pin(async move { Err::<(String, Option<(u64, u64)>), _>("model refused".to_string()) })
        };
        assert!(run(&route, &ledger_with_cap(None), &d).await.is_err());
        assert_eq!(*seen.lock().unwrap(), ["a"], "policy must not fall back");
    }

    #[tokio::test]
    async fn cap_reached_skips_the_priced_provider_and_uses_the_next() {
        let route = r(&[("openai", "m"), ("ollama", "local")]);
        let ledger = ledger_with_cap(Some(1.0));
        ledger.lock().unwrap().spent_usd = 1.0;
        let calls = Arc::new(AtomicUsize::new(0));
        let calls2 = calls.clone();
        let d = move |p: &str, _: &str| -> DispatchFuture {
            if p == "openai" {
                calls2.fetch_add(1, Ordering::SeqCst);
            }
            let p = p.to_string();
            Box::pin(async move { Ok((format!("from {p}"), None)) })
        };
        let out = complete_with(
            &route,
            &ledger,
            &|id| if id == "openai" { priced(1.0, 1.0) } else { None },
            &d,
            "system",
            "user",
            100,
        )
        .await;
        assert_eq!(out.unwrap(), "from ollama");
        assert_eq!(calls.load(Ordering::SeqCst), 0, "priced provider must not be called");
    }

    #[tokio::test]
    async fn cap_reached_with_nothing_left_returns_the_cap_message() {
        let route = r(&[("openai", "m")]);
        let ledger = ledger_with_cap(Some(0.0));
        let calls = Arc::new(AtomicUsize::new(0));
        let calls2 = calls.clone();
        let d = move |_: &str, _: &str| -> DispatchFuture {
            calls2.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move { Ok(("x".into(), None)) })
        };
        let out = complete_with(&route, &ledger, &|_| priced(1.0, 1.0), &d, "system", "user", 100).await;
        assert_eq!(out.unwrap_err(), crate::i18n::t("Monthly AI spend cap reached. Raise it in Settings or use another provider."));
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn usage_is_recorded_after_a_priced_success() {
        let route = r(&[("openai", "m")]);
        let ledger = ledger_with_cap(Some(10.0));
        let d = |_: &str, _: &str| -> DispatchFuture { Box::pin(async move { Ok(("answer".into(), Some((500_000, 500_000)))) }) };
        let out = complete_with(&route, &ledger, &|_| priced(1.0, 1.0), &d, "system", "user", 100).await;
        assert_eq!(out.unwrap(), "answer");
        assert!((ledger.lock().unwrap().spent_usd - 1.0).abs() < 1e-9);
    }

    #[test]
    fn default_routes_match_todays_behaviour() {
        let s = crate::settings::load();
        assert_eq!(
            defaults(Feature::DictationCleanup),
            r(&[("anthropic", crate::flow::cleanup::MODEL)])
        );
        let notes_model = if s.model.trim().is_empty() {
            crate::claude::DEFAULT_MODEL.to_string()
        } else {
            s.model.clone()
        };
        assert_eq!(
            defaults(Feature::MeetingNotes),
            vec![
                ("anthropic".to_string(), notes_model),
                ("anthropic".to_string(), crate::flow::cleanup::MODEL.to_string())
            ]
        );
    }
}
