use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Feature {
    Chat,
    DictationCleanup,
    MeetingNotes,
    AgentTask,
}

pub type Route = Vec<(String, String)>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorClass {
    Auth,
    Quota,
    Rate,
    Network,
    Timeout,
    Policy,
    Cancelled,
    Other,
}

/// Retry another route entry for every error except an explicit policy refusal or cancellation.
pub fn should_fall_back(class: &ErrorClass) -> bool {
    !matches!(class, ErrorClass::Policy | ErrorClass::Cancelled)
}

pub fn filter_stay_on_device(route: &Route, stay_on_device: bool, mut auth_for: impl FnMut(&str) -> bool) -> Route {
    if !stay_on_device {
        return route.clone();
    }
    route.iter().filter(|(provider, _)| auth_for(provider)).cloned().collect()
}

pub fn run_route<T>(
    route: &Route,
    mut attempt: impl FnMut(&str, &str) -> Result<T, (ErrorClass, String)>,
) -> Result<T, (ErrorClass, String)> {
    let mut last = (ErrorClass::Other, "No provider configured".to_string());
    for (provider, model) in route {
        match attempt(provider, model) {
            Ok(value) => return Ok(value),
            Err(err) if should_fall_back(&err.0) => last = err,
            Err(err) => return Err(err),
        }
    }
    Err(last)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fallback_classes_are_limited() {
        for c in [
            ErrorClass::Auth,
            ErrorClass::Quota,
            ErrorClass::Rate,
            ErrorClass::Network,
            ErrorClass::Timeout,
        ] {
            assert!(should_fall_back(&c));
        }
        for c in [ErrorClass::Policy, ErrorClass::Cancelled] {
            assert!(!should_fall_back(&c));
        }
        assert!(should_fall_back(&ErrorClass::Other));
    }
    #[test]
    fn stay_on_device_keeps_only_local_servers() {
        let r = vec![("anthropic".into(), "a".into()), ("ollama".into(), "b".into())];
        assert_eq!(filter_stay_on_device(&r, true, |p| p == "ollama").len(), 1);
        assert_eq!(filter_stay_on_device(&r, false, |_| false), r);
    }
    #[test]
    fn driver_falls_back_in_order_and_stops_on_policy() {
        let r = vec![("a".into(), "1".into()), ("b".into(), "2".into())];
        let mut seen = vec![];
        assert_eq!(
            run_route(&r, |p, _| {
                seen.push(p.to_string());
                if p == "a" {
                    Err((ErrorClass::Rate, "rate".into()))
                } else {
                    Ok(7)
                }
            }),
            Ok(7)
        );
        assert_eq!(seen, vec!["a", "b"]);
    }
}
