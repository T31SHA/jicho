use serde::Deserialize;
use std::sync::LazyLock;

#[derive(Debug, Deserialize)]
pub struct Registry(pub Vec<Provider>);

#[derive(Debug, Deserialize)]
pub struct Provider {
    pub id: String,
    pub name: String,
    pub accent: String,
    pub terms_url: String,
    pub terms_checked: String,
    pub auth: Vec<String>,
    pub base_url: Option<String>,
    pub protocol: String,
    pub credential_name: Option<String>,
    pub notes: Option<String>,
    pub capabilities: Capabilities,
    pub models: Models,
    pub quirks: Option<Quirks>,
    pub cli: Option<Cli>,
    pub status: String,
    pub blocked_reason: Option<String>,
    #[serde(default)]
    pub price_per_mtok: Option<PricePerMtok>,
}
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct PricePerMtok {
    pub input: f64,
    pub output: f64,
}
#[derive(Debug, Deserialize)]
pub struct Capabilities {
    pub chat: bool,
    pub streaming: bool,
    pub tools: bool,
    pub vision: bool,
    pub audio_in: bool,
    pub embeddings: bool,
    pub context_tokens: u64,
}
#[derive(Debug, Deserialize)]
pub struct Models {
    pub discovery: String,
    pub default: String,
    pub prefer: Option<String>,
    pub not_chat: Vec<String>,
}
#[derive(Debug, Deserialize)]
pub struct Quirks {
    pub max_tokens_field: Option<String>,
    pub models_path: Option<String>,
    pub url_field: Option<String>,
    pub provider_name: Option<String>,
}
#[derive(Debug, Deserialize)]
pub struct Cli {
    pub binaries: Vec<String>,
    pub sign_in_command: String,
    pub output_format: String,
    pub stdin: bool,
}

static REGISTRY: LazyLock<Registry> =
    LazyLock::new(|| serde_json::from_str(include_str!("../providers/registry.json")).expect("valid embedded provider registry"));
pub fn registry() -> &'static Registry {
    &REGISTRY
}
pub fn lookup(id: &str) -> Option<&'static Provider> {
    registry().0.iter().find(|p| p.id == id)
}
pub fn credential_names() -> Vec<&'static str> {
    registry().0.iter().filter_map(|p| p.credential_name.as_deref()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    #[test]
    fn manifest_is_valid() {
        let entries = &registry().0;
        let ids: HashSet<_> = entries.iter().map(|p| &p.id).collect();
        assert_eq!(ids.len(), entries.len(), "provider ids must be unique");
        for p in entries {
            assert!(p.status == "supported" || p.status == "blocked");
            if p.auth.iter().any(|a| a == "api_key") {
                assert!(p.credential_name.is_some(), "{}", p.id);
            }
            if p.protocol == "openai_compat" {
                assert!(p.base_url.is_some(), "{}", p.id);
                assert!(p.quirks.as_ref().and_then(|q| q.models_path.as_ref()).is_some(), "{}", p.id);
            }
        }
    }
}
